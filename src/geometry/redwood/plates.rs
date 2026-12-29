//! Irregular longitudinal plates. The vertices follow a fissure as it
//! wanders up the trunk, so its valley floor survives even on a steep flank.
use super::*;

#[derive(Clone, Copy)]
struct Plate {
    spacing: f32,
    depth: f32,
    shade: f32,
    drift: f32,
    peel: f32,
    lip: f32,
}
pub(super) struct Ribs {
    plates: Vec<Plate>,
    seed: u32,
    amp: f32,
}
#[derive(Clone, Copy)]
pub(super) struct Section {
    pub angle: f32,
    pub height: f32,
    pub tint: Vec3,
}
impl Ribs {
    pub fn new(seed: u32, radius: f32, density: f32, thin: bool) -> Self {
        let count = if thin { 0 } else { ((TAU * radius / 0.22).round() as usize).clamp(24, 70) };
        let mut r = Rng(seed ^ 0xeca3f018);
        let plates = (0..count)
            .map(|_| Plate {
                spacing: r.range(-0.29, 0.29),
                depth: r.range(0.016, 0.091),
                shade: r.range(0.87, 1.14),
                drift: r.range(0.064, 0.145),
                peel: r.range(0.31, 1.01),
                lip: r.range(0.095, 0.255),
            })
            .collect();
        Self { seed, plates, amp: density }
    }
    pub fn sides(&self, thin: bool) -> u32 {
        if self.plates.is_empty() { if thin { 22 } else { 144 } } else { (self.plates.len() * 4) as u32 }
    }
    fn edge(&self, i: usize, y: f32) -> (f32, f32) {
        let k = i % self.plates.len();
        let f = self.plates[k];
        let pos = Vec2::new(k as f32 * 27.31, y);
        let slip = noise(pos * Vec2::new(1., 1.13), self.seed ^ 0xf5312);
        let cut = noise(pos * Vec2::new(1., 0.55), self.seed ^ 0xca744);
        let scar = noise(pos * Vec2::new(1., 2.19), self.seed ^ 0x9857);
        let movement = (slip - 0.5) * f.drift + (scar - 0.5) * 0.06;
        let strength = (f.peel * 0.53 + cut * 0.76 + scar * 0.37 - 0.32).clamp(0., 1.12);
        (i as f32 + f.spacing + movement, strength * f.depth)
    }
    pub fn sample(&self, i: u32, sides: u32, y: f32, r: f32) -> Section {
        if self.plates.is_empty() {
            return Section { angle: (i % sides) as f32 * TAU / sides as f32, height: 0., tint: Vec3::ONE };
        }
        let n = self.plates.len();
        let k = ((i / 4) as usize) % n;
        let a = self.plates[k];
        let b = self.plates[(k + 1) % n];
        let (l, d) = self.edge(k, y);
        let (h, e) = self.edge(k + 1, y);
        let ratio = smooth(0.065, 0.88, r) * self.amp;
        let (fraction, displacement, shadow) = match i % 4 {
            0 => (0., -d, 1. - (d * 5.73).min(0.53)),
            1 => (a.lip, d * 0.094, a.shade),
            2 => (0.5 + 0.18 * a.spacing, d * 0.19 + e * 0.12, a.shade * 1.03),
            _ => (1. - b.lip, e * 0.17, a.shade * 0.97),
        };
        let angle = (l + (h - l) * fraction) * TAU / n as f32;
        let cast = (a.shade - 1.) * ratio;
        let tint = Vec3::new(1. + cast * 0.39, 1. + cast * 0.11, 1. - cast * 0.56)
            * (1. + (shadow - 1.) * ratio.min(1.4));
        Section { angle, height: displacement * ratio, tint }
    }
}

// Redistribute some of the texture along the circumference of the roots.
// This avoids a metre of wood stretching across a few centimetres of bark
// while keeping the texture continuous through a full revolution.
pub(super) fn root_uv(row: &mut [Vertex], repeats: f32, blend: f32) {
    if blend <= 0. {
        return;
    }
    let total: f32 = row.windows(2).map(|w| w[1].p().distance(w[0].p())).sum();
    if total < 0.0001 {
        return;
    }
    let step = (row.len() - 1) as f32;
    let mut distance = 0.;
    let mut prev = row[0].p();
    for (i, v) in row.iter_mut().enumerate() {
        distance += v.p().distance(prev);
        v.uv[0] += (distance / total - i as f32 / step) * repeats * blend;
        prev = v.p();
    }
}
