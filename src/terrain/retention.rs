//! Static rainfall on the same triangulation used for collision. Build a
//! depression hierarchy in elevation order. A drop fills its local bowl,
//! then spills across a saddle into the adjacent drainage, and only rises
//! above the saddle when both sides are full. The perimeter drains freely.
//! Background: Barnes, Callaghan & Wickert (2021), doi:10.5194/esurf-9-105-2021.
use super::Field;
use crate::scene::Rainfall;
use glam::{Vec2, Vec4};
use serde::Serialize;
use std::f32::consts::FRAC_1_SQRT_2;

#[derive(Default, Clone, Copy, Debug, Serialize)]
pub struct Balance {
    pub rain_m3: f64,
    pub absorbed_m3: f64,
    pub previous_m3: f64,
    pub drained_m3: f64,
    pub stored_m3: f64,
    pub depth_m: f32,
    pub area_m2: f64,
    pub pools: usize,
}

#[derive(Clone, Debug)]
pub struct Water {
    // Negative infinity denotes dry land. A flat level survives interpolation
    // against a sloped bank, unlike interpolation of the clamped depth.
    pub(crate) levels: Vec<f32>,
    pub(crate) depths: Vec<f32>,
    pub balance: Balance,
}

impl Water {
    pub fn save(&self, path: &std::path::Path, stride: usize, white_mm: f32) -> anyhow::Result<()> {
        anyhow::ensure!(white_mm.is_finite() && white_mm > 0., "White must represent a positive depth");
        anyhow::ensure!(stride.checked_mul(stride) == Some(self.depths.len()), "Incorrect terrain dimensions");
        let image = image::ImageBuffer::from_fn(stride as u32, stride as u32, |x, z| {
            let d = self.depth_at(x as usize + z as usize * stride);
            image::Luma([((d * 1000. / white_mm).clamp(0., 1.) * 65535.).round() as u16])
        });
        let mut buffer = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma16(image).write_to(&mut buffer, image::ImageFormat::Png)?;
        crate::scene::atomic_write(path, &buffer.into_inner())
    }

    /// Use the deepest underlying sample for both preview and navigation.
    /// A single water-filled cell should survive a reduction to a small map.
    pub(crate) fn tile(&self, stride: usize, width: usize, x: usize, z: usize) -> (usize, usize, f32) {
        let span = |i| i * stride / width..(i + 1) * stride / width;
        let mut best = (x * stride / width, z * stride / width, 0.);
        for j in span(z) {
            for i in span(x) {
                let d = self.depth_at(j * stride + i);
                if d > best.2 {
                    best = (i, j, d);
                }
            }
        }
        best
    }
    pub fn depth_at(&self, index: usize) -> f32 {
        self.depths.get(index).copied().unwrap_or(0.)
    }
}

#[derive(Default)]
struct Basin {
    // Subtree dimensions up to the outlet. Volumes inside the solver use
    // metres of water over one grid cell. Convert to m³ only at the boundary.
    count: u32,
    bed_sum: f64,
    children_volume: f64,
    room: f64,
    input: f64,
    stored: f64,
    sibling: u32,
    parent: u32,
    inlet: u32,
    // First the saddle height and area at this basin's floor. Later the
    // exact free surface including its own newly submerged cells.
    height: f64,
    area: u32,
    wet: bool,
}

impl Basin {
    fn close(&mut self, sill: f64) -> f64 {
        let capacity = sill * self.count as f64 - self.bed_sum;
        self.room = (capacity - self.children_volume).max(0.);
        capacity
    }
    fn merge(nodes: &mut Vec<Self>, a: u32, b: u32, sill: f64, from_a: u32, from_b: u32) -> u32 {
        let parent = nodes.len() as u32;
        let mut merged = Basin { height: sill, ..Default::default() };
        for (id, other, inlet) in [(a, b, from_a), (b, a, from_b)] {
            let side = &mut nodes[id as usize];
            side.sibling = other;
            side.inlet = inlet;
            side.parent = parent;
            merged.count += side.count;
            merged.bed_sum += side.bed_sum;
            merged.children_volume += side.close(sill);
        }
        merged.area = merged.count;
        nodes.push(merged);
        parent
    }

    fn rise_to(&mut self, next: f64) {
        let required = (next - self.height) * self.area as f64;
        if required <= self.stored {
            self.stored -= required;
            self.height = next;
            self.area += 1;
        } else {
            self.height += self.stored / self.area as f64;
            self.stored = 0.;
        }
    }
}

// Both the sweep and the subsequent spill routing can traverse long chains
// of nested pools. Iterative path compression avoids a recursive walk.
fn find(link: &mut [u32], mut i: u32) -> u32 {
    while link[i as usize] != i {
        let next = link[i as usize];
        link[i as usize] = link[next as usize];
        i = next;
    }
    i
}

fn build(
    bed: &[super::Sample],
    n: usize,
    order: &[u32],
    mut supply: impl FnMut(usize) -> f64,
) -> (Vec<Basin>, Vec<u32>, f64) {
    const NONE: u32 = u32::MAX;
    let mut nodes = vec![Basin::default()];
    let mut link = vec![0];
    let mut owner = vec![NONE; bed.len()];
    let mut receiver = vec![0; bed.len()];
    let mut drained = 0.;
    for &index in order {
        let i = index as usize;
        let x = i % n;
        let z = i / n;
        let edge = x == 0 || z == 0 || x + 1 == n || z + 1 == n;
        let mut open = edge;
        let mut own = 0;
        let mut inlet = 0;
        let mut target = 0;
        let mut gradient = -1.;
        let y = bed[i].height;
        let h = f64::from(y);
        // The terrain triangles meet along the NE to SW diagonal.
        let mut visit = |j: usize, d: f32| {
            if owner[j] == NONE {
                return;
            }
            let slope = (y - bed[j].height) * d;
            if slope > gradient {
                gradient = slope;
                target = receiver[j];
            }
            let other = find(&mut link, owner[j]);
            if other == 0 {
                open = true;
            } else if own == 0 {
                own = other;
                inlet = receiver[j];
            } else if own != other {
                let merged = Basin::merge(&mut nodes, own, other, h, inlet, receiver[j]);
                link.push(merged);
                link[own as usize] = merged;
                link[other as usize] = merged;
                own = merged;
            }
        };
        if x > 0 {
            visit(i - 1, 1.);
        }
        if x + 1 < n {
            visit(i + 1, 1.);
        }
        if z > 0 {
            visit(i - n, 1.);
            if x + 1 < n {
                visit(i - n + 1, FRAC_1_SQRT_2);
            }
        }
        if z + 1 < n {
            visit(i + n, 1.);
            if x > 0 {
                visit(i + n - 1, FRAC_1_SQRT_2);
            }
        }

        if open {
            if own != 0 {
                nodes[own as usize].close(h);
                link[own as usize] = 0;
            }
            own = 0;
        } else {
            if own == 0 {
                own = nodes.len() as u32;
                nodes.push(Basin { height: h, ..Default::default() });
                link.push(own);
                target = own;
            }
            nodes[own as usize].count += 1;
            nodes[own as usize].bed_sum += h;
        }
        if edge {
            target = 0;
        }
        let arrival = supply(i);
        if target == 0 {
            drained += arrival;
        } else {
            nodes[target as usize].input += arrival;
        }
        owner[i] = own;
        receiver[i] = target;
    }
    (nodes, owner, drained)
}

fn fill(nodes: &mut [Basin]) -> f64 {
    let mut next: Vec<u32> = (0..nodes.len() as u32).collect();
    let mut drained = 0.;
    for source in 1..nodes.len() {
        let mut amount = nodes[source].input;
        let mut here = source as u32;
        while amount > 0. {
            let id = find(&mut next, here) as usize;
            if id == 0 {
                drained += amount;
                break;
            }
            let node = &mut nodes[id];
            node.wet = true;
            let accepted = amount.min(node.room);
            node.stored += accepted;
            node.room -= accepted;
            amount -= accepted;
            if node.room == 0. {
                let other = node.sibling as usize;
                // If our sibling is still filling, enter it at the lower
                // endpoint of the saddle. Full siblings now share a surface.
                here = if other != 0 && next[other] == other as u32 { nodes[other].inlet } else { node.parent };
                next[id] = here;
            }
        }
    }
    drained
}

impl Field {
    pub fn water_level(&self, p: Vec2) -> Option<f32> {
        let wet = self.water.as_ref()?;
        if !self.contains(p) {
            return None;
        }
        let (a, b, c, x, z) = self.triangle(p);
        let surface = wet.levels[a].max(wet.levels[b]).max(wet.levels[c]);
        let floor = self.cells[a].height * (1. - x - z) + self.cells[b].height * x + self.cells[c].height * z;
        (surface > floor).then_some(surface)
    }
    pub fn depth(&self, p: Vec2) -> f32 {
        self.water_level(p).map_or(0., |level| level - self.height(p))
    }

    pub(crate) fn retain(&self, rain: &[f32], opt: &Rainfall) -> Water {
        let n = self.stride;
        let area = f64::from(self.step).powi(2);
        let mut report = Balance::default();
        let mut order: Vec<u32> = (0..self.cells.len() as u32).collect();
        order.sort_unstable_by(|&a, &b| {
            self.cells[a as usize].height.total_cmp(&self.cells[b as usize].height).then(a.cmp(&b))
        });
        let permeability = Vec4::from_array(opt.absorption);
        let (mut nodes, owner, drained) = build(&self.cells, n, &order, |i| {
            let c = self.cells[i];
            let x = i % n;
            let z = i / n;
            let measure = |p: usize| if p == 0 || p == n - 1 { 0.5 } else { 1. };
            let amount =
                f64::from(rain.get(i).copied().unwrap_or(0.) * opt.rain_mm) * 0.001 * measure(x) * measure(z);
            let absorbed = amount * f64::from(c.weights.dot(permeability).clamp(0., 1.));
            let previous = self.water.as_ref().map_or(0., |w| f64::from(w.depths[i]));
            report.rain_m3 += amount * area;
            report.absorbed_m3 += absorbed * area;
            report.previous_m3 += previous * area;
            amount - absorbed + previous
        });
        report.drained_m3 = (drained + fill(&mut nodes)) * area;
        // Invert each basin's volume in one shared ascending scan.
        for &i in &order {
            let node = &mut nodes[owner[i as usize] as usize];
            if node.stored > 0. {
                node.rise_to(self.cells[i as usize].height as f64);
            }
        }
        for i in (1..nodes.len()).rev() {
            let parent = nodes[i].parent as usize;
            if nodes[parent].wet {
                nodes[i].wet = true;
                nodes[i].height = nodes[parent].height;
            } else if nodes[i].wet && nodes[i].area > 0 {
                nodes[i].height += nodes[i].stored / nodes[i].area as f64;
                report.pools += 1;
            }
        }
        let mut levels = vec![f32::NEG_INFINITY; self.cells.len()];
        let mut depths = vec![0.; self.cells.len()];
        for (i, &id) in owner.iter().enumerate() {
            let node = &nodes[id as usize];
            if node.wet && node.height > self.cells[i].height as f64 {
                let depth = node.height - self.cells[i].height as f64;
                levels[i] = node.height as f32;
                depths[i] = depth as f32;
                report.area_m2 += area;
                report.stored_m3 += depth * area;
                report.depth_m = report.depth_m.max(depth as f32);
            }
        }
        Water { levels, depths, balance: report }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Terrain;

    fn plain() -> Field {
        let mut f = Field::load(
            &Terrain { size: 16., resolution: 16, ..Default::default() },
            std::path::Path::new("."),
        )
        .unwrap();
        for c in &mut f.cells {
            c.height = 1.;
            c.weights = Vec4::X;
        }
        f
    }
    fn storm(mm: f32) -> Rainfall {
        Rainfall { rain_mm: mm, absorption: [0.; 4], ..Default::default() }
    }
    fn volume(w: &Water) {
        let b = w.balance;
        let total = b.previous_m3 + b.rain_m3;
        assert!(
            (total - b.drained_m3 - b.absorbed_m3 - b.stored_m3).abs() < 0.00000002 * total.max(1.),
            "{b:?}"
        );
    }

    #[test]
    fn every_sample_including_a_boundary_is_reachable_on_a_small_map() {
        let mut w = Water { levels: vec![], depths: vec![0.; 17 * 17], balance: Balance::default() };
        for (i, j, d) in [(0, 0, 0.003), (16, 16, 0.004), (4, 3, 0.001), (6, 5, 0.061)] {
            w.depths[i + j * 17] = d;
        }
        assert_eq!(w.tile(17, 5, 0, 0), (0, 0, 0.003));
        assert_eq!(w.tile(17, 5, 4, 4), (16, 16, 0.004));
        assert_eq!(w.tile(17, 5, 1, 1), (4, 3, 0.001));
        assert_eq!(w.tile(17, 5, 2, 1), (6, 5, 0.061));
    }
    #[test]
    fn surcharge_crosses_the_saddle_before_the_pools_merge() {
        let mut f = plain();
        let n = f.stride;
        let a = 8 * n + 7;
        f.cells[a].height = -1.;
        f.cells[a + 1].height = 0.;
        f.cells[a + 2].height = -2.;
        let mut rain = vec![0.; n * n];
        rain[a] = 1.;
        for (mm, expected) in [
            (500., [0.5, 0., 0.]),
            (1500., [1., 0., 0.5]),
            (3750., [1.25, 0.25, 2.25]),
            (5000., [1. + 2. / 3., 2. / 3., 2. + 2. / 3.]),
        ] {
            let w = f.retain(&rain, &storm(mm));
            volume(&w);
            assert_eq!(w.balance.drained_m3, 0.);
            for i in 0..3 {
                assert!(
                    (w.depths[a + i] - expected[i]).abs() < 0.00001,
                    "{mm} {:?} {expected:?}",
                    &w.depths[a..a + 3]
                );
            }
        }
        f.water = Some(f.retain(&rain, &storm(5000.)).into());
        let next = f.retain(&rain, &storm(1250.));
        volume(&next);
        assert!((next.balance.drained_m3 - 0.25).abs() < 1e-6);
        assert_eq!(next.balance.stored_m3, 6.);
        assert_eq!(next.balance.pools, 1);
    }
    #[test]
    fn bank_has_a_level_waterline_over_a_sloping_floor() {
        let mut f = plain();
        let i = 8 * f.stride + 8;
        f.cells[i].height = -1.;
        let mut rain = vec![0.; f.cells.len()];
        rain[i] = 1.;
        f.water = Some(f.retain(&rain, &storm(1000.)).into());
        assert_eq!(f.water_level(Vec2::ZERO), Some(0.));
        assert_eq!(f.water_level(Vec2::X * 0.44), Some(0.));
        assert_eq!(f.water_level(Vec2::X * 0.56), None);
        assert_eq!(f.water_level(Vec2::X * 200.), None);
        assert!((f.depth(Vec2::X * 0.19) - 0.62).abs() < 1e-5);
        f.cells[i].height = 1.;
        let after = f.retain(&[], &storm(0.));
        volume(&after);
        assert_eq!(after.balance.drained_m3, 1.);
        assert_eq!(after.balance.stored_m3, 0.);
    }
    #[test]
    fn rain_absorption_and_the_open_perimeter_balance() {
        let mut f = plain();
        let rain = vec![1.; f.cells.len()];
        let settings = Rainfall { absorption: [0.25, 0.75, 0., 0.], ..storm(100.) };
        for c in &mut f.cells {
            c.weights = Vec4::new(0.5, 0.5, 0., 0.);
        }
        let w = f.retain(&rain, &settings);
        volume(&w);
        let q = w.balance;
        assert!((q.rain_m3 - 25.6).abs() < 1e-8);
        assert!((q.drained_m3 - 12.8).abs() < 1e-8);
        assert_eq!(q.stored_m3, 0.);
        assert!(w.levels.iter().all(|h| *h == f32::NEG_INFINITY));
    }
    #[test]
    fn rugged_and_terraced_catchments_conserve_rain_and_have_no_hanging_edges() {
        let mut f = plain();
        let n = f.stride;
        let mut rng = super::super::Rng(0x6cef4739);
        for iter in 0..144 {
            for cell in &mut f.cells {
                let y = rng.range(-0.42, 0.42);
                cell.height = if iter % 2 == 0 { y } else { (y * 12.).floor() * 0.0625 };
            }
            let rain: Vec<_> = f.cells.iter().map(|_| rng.unit().powi(4)).collect();
            let settings = storm(rng.range(1., 2000.));
            let w = f.retain(&rain, &settings);
            volume(&w);
            assert_eq!(w.levels, f.retain(&rain, &settings).levels);
            for (i, &level) in w.levels.iter().enumerate() {
                if !level.is_finite() {
                    continue;
                }
                assert_ne!(i % n, 0);
                assert_ne!(i % n, n - 1);
                assert!(i > n && i < n * (n - 1));
                for j in [i - 1, i + 1, i - n, i + n, i + 1 - n, i - 1 + n] {
                    assert!(
                        level <= f.cells[j].height + 1e-6 || (w.levels[j] - level).abs() < 1e-6,
                        "{iter}: {i} {j} {level} {:?} {:?}",
                        w.levels[j],
                        f.cells[j].height
                    );
                }
            }
        }
    }
}
