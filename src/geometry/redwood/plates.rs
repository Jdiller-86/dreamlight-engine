//! Split, overlapping plates on the outer bole. Each fissure opens, drifts
//! and heals independently. The split and the lips on either side share
//! one centerline, so a closed crack never tears a hole through the trunk.
use super::*;
use image::{GrayImage, imageops};

/// Only the wavelengths supported by the stem mesh belong in its silhouette.
/// The shader reads detail from the full scan in the same coordinates.
pub(crate) struct Relief {
    image: GrayImage,
    mean: f32,
}
impl Relief {
    pub(crate) fn new(height: &GrayImage) -> Self {
        let image = imageops::resize(height, 48, 24, imageops::FilterType::Triangle);
        let mean = image.as_raw().iter().map(|&v| f32::from(v)).sum::<f32>() / image.len() as f32;
        Self { image, mean }
    }

    fn sample(&self, uv: Vec2) -> f32 {
        let (w, h) = self.image.dimensions();
        let p = uv * Vec2::new(w as f32, 0.67 * h as f32) - 0.5;
        let i = p.floor().as_ivec2();
        let f = p - p.floor();
        let row = |y: i32| {
            let pixel = |x: i32| {
                f32::from(
                    self.image.get_pixel(
                        (i.x + x).rem_euclid(w as i32) as u32,
                        (i.y + y).rem_euclid(h as i32) as u32,
                    )[0],
                )
            };
            pixel(0) * (1. - f.x) + pixel(1) * f.x
        };
        (row(0) * (1. - f.y) + row(1) * f.y - self.mean) / 255.
    }

    pub(super) fn displace(&self, row: &mut [Vertex], center: Vec3, strength: f32) {
        if strength <= 0. {
            return;
        }
        let (seam, unique) = row.split_last_mut().unwrap();
        for v in unique.iter_mut() {
            let radial = (v.p() - center).normalize_or_zero();
            let h = self.sample(v.uv.into());
            v.position = (v.p() + radial * (h * 0.089 * strength)).into();
        }
        seam.position = unique[0].position;
    }
}

const SAMPLES: u32 = 6;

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

struct Edge {
    x: f32,
    depth: f32,
    width: f32,
    split: f32,
}
impl Ribs {
    pub fn new(seed: u32, radius: f32, density: f32, thin: bool) -> Self {
        let count = if thin { 0 } else { ((TAU * radius / 0.244).round() as usize).clamp(23, 63) };
        let mut r = Rng(seed ^ 0xeca3f018);
        let plates = (0..count)
            .map(|_| Plate {
                spacing: r.range(-0.24, 0.24),
                depth: r.range(0.052, 0.139),
                shade: r.range(0.74, 1.12),
                drift: r.range(0.17, 0.39),
                peel: r.range(0.19, 1.),
                lip: r.range(0.058, 0.169),
            })
            .collect();
        Self { seed, plates, amp: density }
    }
    pub fn sides(&self) -> u32 {
        if self.plates.is_empty() { 22 } else { self.plates.len() as u32 * SAMPLES }
    }
    fn edge(&self, i: usize, y: f32) -> Edge {
        let k = i % self.plates.len();
        let f = self.plates[k];
        let pos = Vec2::new(k as f32 * 27.31, y);
        let slip = noise(pos * Vec2::new(1., 0.75), self.seed ^ 0xf5312);
        let cut = noise(pos * Vec2::new(1., 0.49), self.seed ^ 0xca744);
        let scar = noise(pos * Vec2::new(1., 2.71), self.seed ^ 0x9857);
        let wave = (f.spacing + (slip - 0.5) * f.drift + (scar - 0.5) * 0.139).clamp(-0.38, 0.38);
        let open = smooth(0.28, 0.81, f.peel * 0.28 + cut * 0.61 + scar * 0.25);
        Edge {
            x: i as f32 + wave,
            depth: f.depth * (0.05 + open * 0.91) * (0.67 + 0.61 * scar),
            width: f.lip * (0.63 + 0.68 * open),
            split: smooth(0.37, 0.83, slip * 0.6 + scar * 0.73 - cut * 0.34),
        }
    }
    pub fn sample(&self, i: u32, sides: u32, y: f32, r: f32) -> Section {
        if self.plates.is_empty() {
            return Section { angle: (i % sides) as f32 * TAU / sides as f32, height: 0., tint: Vec3::ONE };
        }
        let n = self.plates.len();
        let k = ((i / SAMPLES) as usize) % n;
        let a = self.plates[k];
        let l = self.edge(k, y);
        let h = self.edge(k + 1, y);
        let ratio = smooth(0.05, 0.64, r) * self.amp;
        let core = 0.5 + a.spacing * 0.37 + 0.037 * (l.split - h.split);
        let cut = l.split * a.depth * 0.63;
        let (fraction, displacement, shadow) = match i % SAMPLES {
            0 => (0., -l.depth, 1. - (l.depth * 8.6).min(0.81)),
            1 => (l.width, l.depth * 0.16, a.shade * 0.93),
            2 => (core * 0.7, l.depth * 0.24 + cut * 0.15, a.shade * 1.075),
            3 => (core, l.depth * 0.12 + h.depth * 0.08 - cut, a.shade * (1. - l.split * 0.58)),
            4 => (core + 0.29 * (1. - core), h.depth * 0.24, a.shade * 1.02),
            _ => (1. - h.width, h.depth * 0.11, a.shade * 0.91),
        };
        // Shared torsion carries neighbouring flutes around a swell. This is
        // periodic in angle and monotone even at maximum relief.
        let x = (l.x + (h.x - l.x) * fraction) * TAU / n as f32;
        let angle = x + self.amp * (0.043 * (x * 2. + y * 0.89).sin() + 0.016 * (x * 5. - y * 1.57).sin());
        let cast = (a.shade - 1.) * ratio;
        let tint = Vec3::new(1. + cast * 0.39, 1. + cast * 0.11, 1. - cast * 0.56)
            * (1. + (shadow - 1.) * ratio).max(0.125);
        Section { angle, height: displacement * ratio, tint }
    }
}

// A buttress can have several times the area of the surrounding trunk.
// Fit U to measured arc length, then smooth the correction along the grain
// in metres. Fitting each ring independently kinks the fibres wherever a
// root or a scar changes the circumference on just one side of the trunk.
pub(super) fn root_uv(stem: &mut [Vertex], stride: usize, repeats: f32, radius: f32) {
    let reach = (1.19 * radius).clamp(0.68, 1.9);
    let rows = stem.chunks_exact(stride).take_while(|row| row[0].position[1] <= radius * 4.7 + reach);
    let mut measured = Vec::new();
    for row in rows {
        let mut delta = vec![0.; stride];
        for (i, pair) in row.windows(2).enumerate() {
            delta[i + 1] = delta[i] + pair[1].p().distance(pair[0].p());
        }
        let total = delta[stride - 1].max(1e-5);
        for (i, d) in delta.iter_mut().enumerate() {
            *d = (*d / total - i as f32 / (stride - 1) as f32) * repeats;
        }
        // Keep a wound at the UV seam from dragging the entire scan sideways.
        let shift = delta[..stride - 1].iter().sum::<f32>() / (stride - 1) as f32;
        for d in &mut delta {
            *d -= shift;
        }
        measured.push((row[0].position[1], delta));
    }
    let mut fitted = vec![0.; stride];
    for row in stem.chunks_exact_mut(stride) {
        let y = row[0].position[1];
        let blend = (1. - smooth(0.4, 4.7, y / radius)) * 0.6;
        if blend <= 0. {
            break;
        }
        fitted.fill(0.);
        let mut weight = 0.;
        for (height, delta) in &measured {
            let dist = (height - y).abs();
            if dist >= reach {
                continue;
            }
            let w = 1. - smooth(0., reach, dist);
            for (u, d) in fitted.iter_mut().zip(delta) {
                *u += d * w;
            }
            weight += w;
        }
        for (v, u) in row.iter_mut().zip(&fitted) {
            v.uv[0] += u * (blend / weight);
        }
    }
}

/// A closed-over injury runs up one side of some old trees. Grow lobes
/// around its sides and expose darker wood where the lips haven't met.
/// Work in polar space, so the new bark and every attached shoot are
/// still part of the same watertight stem.
pub(super) struct Wound {
    azimuth: f32,
    width: f32,
    length: f32,
    slope: f32,
    extent: f32,
    seed: u32,
}

impl Wound {
    pub(super) fn new(seed: u32, radius: f32, height: f32, rind: f32) -> Self {
        let mut r = Rng(seed ^ 0x05b6f937);
        let extent = (1. - smooth(0.19, 0.59, r.unit())) * rind.min(1.);
        Self {
            seed,
            extent,
            azimuth: r.range(-1.5 * PI, 0.5 * PI),
            length: (r.range(1.45, 3.56) * radius).min(height * 0.31),
            width: r.range(0.198, 0.403),
            slope: r.range(-0.18, 0.18),
        }
    }

    pub(super) fn shape(&self, a: f32, y: f32) -> (f32, Vec3) {
        let t = y / self.length;
        if self.extent == 0. || !(-0.3..1.2).contains(&t) {
            return (0., Vec3::ONE);
        }
        let tip = 1. - smooth(0.66, 1.19, t);
        let axis = self.azimuth + t * self.slope + 0.029 * (y * 1.26).sin() + 0.008 * (y * 3.15).cos();
        let d = (a - axis).sin();
        let side = (a - axis).cos();
        if side < 0.54 {
            return (0., Vec3::ONE);
        }
        let ragged = noise(Vec2::new(d * 12., y * 0.95), self.seed ^ 0x40847f1);
        let margin = self.width * (1. - 0.88 * smooth(-0.19, 1.12, t)) * (0.86 + 0.23 * ragged);
        let dist = d.abs() - margin;
        let gain = self.extent * smooth(-0.3, -0.04, t) * tip;
        let roll = (-((dist - 0.071) / 0.14).powi(2)).exp();
        let cavity = 1. - smooth(-0.155, 0.042, dist);
        let swelling = noise(Vec2::new(d * 7., y * 1.11), self.seed ^ 0x68a06b46);
        let offset = gain * (roll * (0.059 + 0.094 * swelling) - cavity * (0.129 + 0.143 * ragged));
        let shade = Vec3::ONE.lerp(Vec3::new(0.127, 0.097, 0.073), gain * cavity);
        (offset, shade * (1. + gain * roll * (0.36 * swelling - 0.17)))
    }
}
