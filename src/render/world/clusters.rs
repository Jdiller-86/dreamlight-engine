//! Factor the light lists into one mask per screen tile and one per
//! depth interval. Memory grows with tile count plus slice count. The
//! shader intersects them in order, with no fixed limit per cluster.
use super::*;

pub(in crate::render) const MAX_LIGHTS: usize = 1024;
const MAX_X: usize = 48;
const MAX_Y: usize = 32;
const SLICES: usize = 128;
const MASK: usize = u32::BITS as usize;
const STRIDE: usize = 1 + MAX_LIGHTS.div_ceil(MASK);
pub(in crate::render) const LAMP_BYTES: u64 = (size_of::<Lamp>() * MAX_LIGHTS) as u64;
pub(in crate::render) const TABLE_BYTES: u64 =
    LAMP_BYTES + ((MAX_X * MAX_Y + SLICES) * STRIDE * size_of::<u32>()) as u64;

// The first word tracks nonempty groups so a sparse stage with hundreds
// of small practicals can skip entire 32-lamp blocks.
#[derive(Default)]
pub(in crate::render) struct Clusters {
    pub masks: Vec<u32>,
    pub size: [u32; 3],
    forward: Vec4,
}

fn slice(distance: f32) -> usize {
    (((distance.max(0.) + 1.).log2() * 8.) as usize).min(SLICES - 1)
}
struct Axis<const N: usize> {
    splits: [Vec4; N],
    count: usize,
}
impl<const N: usize> Axis<N> {
    // Signed distance for each internal tile edge. Projection rows
    // retain lens shift, camera roll and temporal jitter. Sphere tests
    // remain well-defined when a lamp crosses the near plane.
    fn new(row: Vec4, forward: Vec4, count: usize) -> Self {
        let mut splits = [Vec4::ZERO; N];
        for (i, split) in splits[..count - 1].iter_mut().enumerate() {
            let ndc = 2. * (i + 1) as f32 / count as f32 - 1.;
            let plane = row - ndc * forward;
            *split = plane / plane.truncate().length();
        }
        Self { splits, count }
    }
    fn extent(&self, p: Vec4, radius: f32) -> Range<usize> {
        let mut start = 0;
        let mut end = self.count;
        for (i, v) in self.splits[..self.count - 1].iter().enumerate() {
            let d = v.dot(p);
            if d > radius {
                start = i + 1;
            }
            if d < -radius {
                end = i + 1;
                break;
            }
        }
        start..end
    }
}

impl Clusters {
    pub(in crate::render) fn clear(&mut self) {
        self.masks.clear();
        self.size = [0; 3];
    }
    pub(in crate::render) fn includes(&self, uv: glam::Vec2, pos: Vec3, i: usize) -> bool {
        if self.masks.is_empty() {
            return true;
        }
        let [cols, rows, slices] = self.size.map(|n| n as usize);
        let stride = self.masks.len() / (cols * rows + slices);
        let x = ((uv.x * cols as f32) as usize).min(cols - 1);
        let y = ((uv.y * rows as f32) as usize).min(rows - 1);
        let z = slice(pos.extend(1.).dot(self.forward));
        let group = i / MASK;
        let at = |cell| self.masks[cell * stride + 1 + group];
        at(x + y * cols) & at(cols * rows + z) & (1u32 << (i % MASK)) != 0
    }
    pub(in crate::render) fn build(&mut self, lights: &[Lamp], vp: Mat4, size: [u32; 2]) -> [u32; 4] {
        self.masks.clear();
        let stride = 1 + lights.len().div_ceil(MASK);
        let cols = (size[0] as usize).div_ceil(40).clamp(1, MAX_X);
        let rows = (size[1] as usize).div_ceil(40).clamp(1, MAX_Y);
        let tiles = cols * rows;
        self.masks.resize(stride * (tiles + SLICES), 0);
        let [x, y, _, forward] = vp.transpose().to_cols_array_2d().map(Vec4::from);
        self.size = [cols as u32, rows as u32, SLICES as u32];
        self.forward = forward;
        let horizontal = Axis::<MAX_X>::new(x, forward, cols);
        let vertical = Axis::<MAX_Y>::new(-y, forward, rows);
        for (i, lamp) in lights.iter().enumerate() {
            let pos = Vec3::from_slice(&lamp.position);
            let p = pos.extend(1.);
            let z = p.dot(forward);
            // Match the shader's minimum attenuation radius and allow for
            // floating-point reconstruction at either end of the frustum.
            let r = lamp.position[3].max(0.001_f32.sqrt())
                + 0.001
                + z.abs() * 0.0005
                + pos.abs().max_element() * 2.0e-6;
            if z < -r {
                continue;
            }
            let group = i / MASK;
            let bit = 1u32 << (i % MASK);
            let mut mark = |cell: usize| {
                let base = cell * stride;
                self.masks[base] |= 1 << group;
                self.masks[base + 1 + group] |= bit;
            };
            let range = horizontal.extent(p, r);
            for row in vertical.extent(p, r) {
                for col in range.clone() {
                    mark(row * cols + col);
                }
            }
            for depth in slice(z - r)..=slice(z + r) {
                mark(tiles + depth);
            }
        }
        [cols as u32, rows as u32, stride as u32, SLICES as u32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;
    #[test]
    fn projected_spheres_keep_their_interior_even_when_the_lens_is_shifted() {
        let mut rng = crate::terrain::Rng(235765);
        let mut grid = Clusters::default();
        for (fov, w, h) in [(145., 2100, 1431), (5., 393, 871), (68., 11, 17), (94., 1920, 1080)] {
            let camera = Camera { fov, pitch: 34.5, yaw: -41., roll: 25., ..Default::default() };
            let ratio = w as f32 / h as f32;
            let vp = Mat4::from_translation(Vec3::new(0.19, -0.34, 0.)) * camera.view_projection(ratio);
            let inverse = vp.inverse();
            let mut lamps = Vec::new();
            let mut samples = Vec::new();
            for _ in 0..MAX_LIGHTS {
                let uv = Vec2::new(rng.range(0., 1.), rng.range(0., 1.));
                let ndc = uv * Vec2::new(2., -2.) + Vec2::new(-1., 1.);
                let dir = inverse.project_point3(ndc.extend(0.55)) - camera.position;
                let p = camera.position + dir.normalize() * rng.range(-3., 9.).exp2();
                let r = rng.range(-5., 7.).exp2();
                let center = p + r * rng.sphere();
                lamps.push(Lamp { position: center.extend(r).to_array(), ..Default::default() });
                samples.push((p, uv));
            }
            grid.build(&lamps, vp, [w, h]);
            for (i, (p, uv)) in samples.iter().copied().enumerate() {
                assert!(grid.includes(uv, p, i), "lost {i} at {uv:?} in {w}x{h}");
            }
            assert!(LAMP_BYTES + grid.masks.len() as u64 * 4 <= TABLE_BYTES);
            grid.clear();
            assert!(grid.masks.is_empty());
        }
    }
}
