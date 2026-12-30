//! The base of an old limb forms a collar in the surrounding bark.
//! Interpolate the actual two triangles of a patch instead of assuming a
//! cylindrical trunk. A knot can land on a buttress, ridge or in a crack.
use super::{
    sweep::{Knot, Shoot, sweep},
    *,
};
use crate::terrain::hash;
pub(super) struct Stem {
    pub sides: u32,
    pub rings: u32,
    pub below: u32,
    pub height: f32,
    pub repeats: f32,
}

impl Stem {
    fn sample(&self, wood: &Geometry, a: f32, y: f32) -> (Vec3, Vec2) {
        let u = a / TAU;
        let col = u.rem_euclid(1.) * self.sides as f32;
        // Match the actual spacing of the stem, including closely spaced
        // scan-displaced rings. The first vertex on each row is the seam.
        let stride = (self.sides + 1) as usize;
        let height = |j: u32| wood.vertices[j as usize * stride].position[1];
        let (mut j, mut end) = (self.below, self.rings);
        while end - j > 1 {
            let mid = (j + end) / 2;
            if height(mid) <= y {
                j = mid;
            } else {
                end = mid;
            }
        }
        let i = (col as u32).min(self.sides - 1);
        let x = col - i as f32;
        let v = ((y - height(j)) / (height(end) - height(j))).clamp(0., 1.);
        let s = i as usize + j as usize * stride;
        let b = s + stride;
        let corners = if x + v <= 1. {
            [(s, 1. - x - v), (b, v), (s + 1, x)]
        } else {
            [(b, 1. - x), (b + 1, x + v - 1.), (s + 1, 1. - v)]
        };
        let mut p = Vec3::ZERO;
        let mut uv = Vec2::new(u.floor() * self.repeats, 0.);
        for (idx, w) in corners {
            let vert = wood.vertices[idx];
            p += vert.p() * w;
            uv += Vec2::from(vert.uv) * w;
        }
        (p, uv)
    }
    #[allow(clippy::too_many_arguments)]
    fn collar(
        &self,
        wood: &mut Geometry,
        axis: Vec3,
        a: f32,
        y: f32,
        width: f32,
        radius: f32,
        strength: f32,
        seed: u32,
    ) {
        if strength <= 0. {
            return;
        }
        let count = 18;
        let mut rng = Rng(seed ^ 0xa97497ce);
        let aspect = rng.range(1.23, 1.86);
        let skirt = rng.range(2.24, 3.58);
        let angle = rng.range(0., TAU);
        let base = wood.vertices.len() as u32;
        for (ring, (scale, lift, value)) in [
            (skirt, -0.21, 0.87),
            (skirt * 0.72, 0.21, 1.02),
            (1.24, 0.59, 1.04),
            (0.88, 0.21, 0.44),
            (0.48, -0.36, 0.46),
        ]
        .into_iter()
        .enumerate()
        {
            for i in 0..count {
                let t = i as f32 * TAU / count as f32;
                let (s, c) = t.sin_cos();
                let variation = 1. + 0.099 * (t * 3. + angle).cos() + 0.048 * (t * 5. + angle).sin();
                let size = width * scale * variation;
                let u = a + c * size / radius.max(0.002);
                let v = y - s * size * aspect * (1. + 0.19 * s);
                let (p, uv) = self.sample(wood, u, v);
                let raised = p + axis * (lift * width * strength);
                let color = Vec3::new(1.02, 0.93, 0.82) * (value * variation);
                wood.vertices.push(Vertex::new(raised, Vec3::ZERO, uv).color(color.extend(1.)));
                if ring > 0 {
                    let prev = base + (ring as u32 - 1) * count;
                    let j = prev + i;
                    let k = prev + (i + 1) % count;
                    wood.indices.extend_from_slice(&[j, k, j + count, k, k + count, j + count]);
                }
            }
        }
    }

    pub(super) fn age(
        &self,
        wood: &mut Geometry,
        spec: &Species,
        seed: u32,
        at: &impl Fn(f32) -> Vec3,
        radius: &impl Fn(f32) -> f32,
    ) {
        let old = spec.form == TreeForm::Redwood;
        let count = match spec.form {
            TreeForm::Redwood => 57.,
            TreeForm::Fir => 13.,
            TreeForm::Snag => 0.,
        };
        for i in 0..(count * spec.deadwood) as u32 {
            let key = hash(seed ^ i ^ 0x168b65ac);
            let mut rng = Rng(key);
            let y = rng.range(self.height * 0.042, self.height * 0.849);
            let angle = i as f32 * 2.39996 + rng.range(-0.71, 0.71);
            let r = radius(y);
            let (p, _) = self.sample(wood, angle, y);
            let delta = p - at(y);
            let axis = Vec3::new(delta.x, 0., delta.z).normalize_or(Vec3::X);
            let w = if old { rng.range(0.046, 0.147) } else { rng.range(0.013, 0.044) }.min(r * 0.32);
            let vigor = rng.unit();
            let length = if old {
                0.019 + w * 0.47 + 2.94 * vigor.powf(3.3) * smooth(0.044, 0.24, y / self.height)
            } else {
                0.08 + vigor.powf(2.2) * 1.27
            };
            if old && y < self.height * 0.64 {
                self.collar(wood, axis, angle, y, w, delta.length(), spec.collars, key);
            }
            let start = p - axis * (w * 0.61);
            shoot(wood, start, axis, length + w * 0.61, w, key, if length > 0.68 { 2 } else { 0 });
        }
    }
}
fn shoot(wood: &mut Geometry, p: Vec3, along: Vec3, len: f32, width: f32, seed: u32, depth: u32) {
    let mut r = Rng(seed ^ 0xee81b824);
    let side = along.cross(Vec3::Y).normalize_or(Vec3::X);
    let lean = r.range(-0.57, 0.37);
    let turn = r.range(-0.92, 0.76);
    let bend = r.range(-0.28, 0.54);
    let count = if len > 0.53 { (len * 4.4).round().clamp(4., 14.) as u32 } else { 3 };
    let worn = r.range(0.18, 0.83);
    let broken = depth == 0 && width > 0.02 || r.unit() < 0.17;
    let stub = if broken { r.range(0.34, 0.93) } else { 0.073 };
    let mut dir = (along + Vec3::Y * lean).normalize_or(along);
    let mut pos = p;
    let mut path = Vec::with_capacity(count as usize + 1);
    let bark = Vec3::new(0.93, 0.68, 0.49).lerp(Vec3::new(0.73, 0.82, 0.87), worn) * r.range(0.68, 1.06);
    for j in 0..=count {
        let t = j as f32 / count as f32;
        if j != 0 {
            let aim = (along + side * turn * t + Vec3::Y * (lean + bend * t)).normalize_or(dir);
            let crack = if broken { 0.16 } else { 0.39 };
            dir = (dir.lerp(aim, 0.57) + r.sphere() * r.range(0.07, crack)).normalize_or(dir);
            pos += dir * (len / count as f32) * r.range(0.84, 1.18);
        }
        let thickness =
            width * ((1. - t).powf(1.12) * (1. - stub) + stub) * (1. + 0.37 * (1. - smooth(0., 0.33, t)));
        let mut knot = Knot::new(pos, thickness, 0.);
        if depth > 0 && t > 0.26 && t < 0.91 && r.unit() < 0.73 {
            let sign = if j % 2 == 0 { 1. } else { -1. };
            let fork =
                (dir * r.range(0.41, 1.1) + sign * side * r.range(0.43, 1.06) + Vec3::Y * r.range(-0.79, 0.83))
                    .normalize_or(dir);
            let length = len * (1. - t) * r.range(0.21, 0.78) + 0.081;
            shoot(wood, pos, fork, length, thickness * r.range(0.26, 0.49), hash(seed ^ j), depth - 1);
            knot.joint = true;
        }
        path.push(knot);
    }
    let kind = if width > 0.021 {
        Shoot::Limb
    } else if depth > 0 {
        Shoot::Branch
    } else {
        Shoot::Twig
    };
    sweep(wood, &path, kind, bark, r.circle(), true);
}
