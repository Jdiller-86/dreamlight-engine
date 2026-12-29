//! Height-dependent deposition. Each grid carries area per square metre.
//! Moving a deposit to a coarser level widens its footprint without
//! multiplying the total amount of litter deposited.
use super::*;
use glam::{Mat3, Vec3Swizzles};

struct Level {
    cells: Vec<f32>,
    side: usize,
    scale: f32,
}
impl Level {
    fn new(size: usize, scale: usize) -> Self {
        let side = size / scale + 1;
        Self { cells: vec![0.; side * side], side, scale: scale as f32 }
    }
    fn splat(&mut self, coord: Vec2, amount: f32) {
        let grid = coord / self.scale;
        let corner = grid.floor();
        let f = grid - corner;
        let x = corner.x as i32;
        let z = corner.y as i32;
        let value = amount / (self.scale * self.scale);
        for (a, b, w) in [
            (x, z, (1. - f.x) * (1. - f.y)),
            (x + 1, z, f.x * (1. - f.y)),
            (x, z + 1, (1. - f.x) * f.y),
            (x + 1, z + 1, f.x * f.y),
        ] {
            if (a as usize) < self.side && (b as usize) < self.side {
                self.cells[b as usize * self.side + a as usize] += value * w;
            }
        }
    }
    fn blur(&mut self) {
        let n = self.side;
        let mut buffer = vec![0.; n * n];
        for horizontal in [true, false] {
            buffer.par_chunks_mut(n).enumerate().for_each(|(y, row)| {
                for (x, p) in row.iter_mut().enumerate() {
                    let mut q = 0.;
                    for (i, f) in [1., 4., 6., 4., 1.].iter().enumerate() {
                        let (xx, yy) = if horizontal { (x + i, y + 2) } else { (x + 2, y + i) };
                        if xx >= 2 && yy >= 2 && xx < n + 2 && yy < n + 2 {
                            q += self.cells[(yy - 2) * n + xx - 2] * f;
                        }
                    }
                    *p = q * 0.0625;
                }
            });
            std::mem::swap(&mut self.cells, &mut buffer);
        }
    }
    fn add_from(&mut self, coarse: &Level) {
        let n = coarse.side;
        if self.side == n {
            for (x, y) in self.cells.iter_mut().zip(&coarse.cells) {
                *x += *y;
            }
            return;
        }
        debug_assert_eq!(self.side, 2 * n - 1);
        let data = &coarse.cells;
        self.cells.par_chunks_mut(self.side).enumerate().for_each(|(y, row)| {
            for (x, target) in row.iter_mut().enumerate() {
                let i = y / 2 * n + x / 2;
                let j = i + (x & 1);
                let k = (y & 1) * n;
                *target += 0.25 * (data[i] + data[j] + data[i + k] + data[j + k]);
            }
        });
    }
}
pub(super) struct Deposit<'a> {
    grid: Vec<Level>,
    field: &'a Field,
    p: &'a Projection,
    area: f64,
}
impl<'a> Deposit<'a> {
    pub(super) fn new(field: &'a Field, p: &'a Projection) -> Self {
        let n = field.stride - 1;
        Self { field, p, grid: vec![Level::new(n, 1)], area: 0. }
    }
    fn place(&mut self, center: Vec3, area: f32) {
        let field = self.field;
        let xz = center.xz();
        let mut h = center.y - field.height(xz);
        if h < self.p.above {
            return;
        }
        let mut target = xz;
        if self.p.drift != Vec2::ZERO {
            // Refine the intersection against the real sloped receiver.
            for _ in 0..3 {
                target = xz + self.p.drift * h;
                h = (center.y - field.height(target)).max(0.);
            }
        }
        self.area += area as f64;
        let q = field.coord(target);
        let spread = (self.p.spread * h / field.step).min(self.field.stride as f32 * 0.5);
        if q.min_element() < -1. - spread || q.max_element() > field.stride as f32 + spread {
            return;
        }
        let amount = area / (field.step * field.step);
        if spread <= 0.001 {
            self.grid[0].splat(q, amount);
            return;
        }
        let hi = 1 + spread.log2().ceil().max(0.) as usize;
        while self.grid.len() <= hi {
            self.grid.push(Level::new(field.stride - 1, 1 << (self.grid.len() - 1)));
        }
        let a = if hi == 1 { 0. } else { self.grid[hi - 1].scale };
        let b = self.grid[hi].scale;
        let k = ((spread * spread - a * a) / (b * b - a * a)).clamp(0., 1.);
        self.grid[hi - 1].splat(q, (1. - k) * amount);
        self.grid[hi].splat(q, k * amount);
    }

    pub(super) fn add(&mut self, m: Mat4, data: &CoverageBatch) {
        let [x, y, z] = [m.x_axis, m.y_axis, m.z_axis].map(|v| v.truncate());
        let cofactor = Mat3::from_cols(y.cross(z), z.cross(x), x.cross(y));
        let slope = Vec3::new(self.p.drift.x, -1., self.p.drift.y);
        for patch in &data.patches {
            let area = cofactor * patch.area;
            let factor = match self.p.model {
                Fall::Litter => area.length(),
                Fall::Shade => area.dot(slope).abs(),
            };
            if factor < 1e-12 {
                continue;
            }
            let center = m.transform_point3(patch.center);
            let detail = factor / (self.field.step * self.field.step);
            if detail <= 0.42 {
                if patch.coverage > 0. {
                    self.place(center, factor * patch.coverage);
                }
                continue;
            }
            // Small leaves can deposit at their centroid. Larger surfaces
            // need stratified coverage to preserve the shape of the source.
            let count = ((detail * 8.).ceil() as usize).clamp(16, 16384);
            let amount = factor / count as f32;
            let a = m.transform_point3(patch.corner);
            let u = m.transform_vector3(patch.u);
            let v = m.transform_vector3(patch.v);
            for k in 0..count {
                let mut t = (k as f32 + 0.5) / count as f32;
                let mut s = (k as f32 * 0.618034 + 0.131).fract();
                if t + s > 1. {
                    t = 1. - t;
                    s = 1. - s;
                }
                if let Some(mask) = &data.mask
                    && !covered(mask, patch.uv, t, s, data.cutoff)
                {
                    continue;
                }
                self.place(a + u * t + v * s, amount);
            }
        }
    }

    pub(super) fn resolve(mut self) -> (Vec<f32>, f64) {
        // Only blur the original contribution at each radius. Blurring the
        // sum repeatedly would double-count the variance of tall sources.
        for level in self.grid.iter_mut().skip(1) {
            level.blur();
        }
        while self.grid.len() > 1 {
            let layer = self.grid.pop().unwrap();
            self.grid.last_mut().unwrap().add_from(&layer);
        }
        (self.grid.pop().unwrap().cells, self.area)
    }
}
