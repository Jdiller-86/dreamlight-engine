//! Fluted, tapered old-growth stems. Basal ridges spread into toes and branch stubs fork in 3D.
mod crown;
mod needles;
mod snag;
use needles::spray;
mod sweep;
use super::*;
use crate::scene::{Species, TreeForm};
use crate::terrain::{noise, smooth};
fn point(origin: Vec3, heading: f32, length: f32, height: f32) -> Vec3 {
    origin + Vec3::new(heading.cos() * length, height, heading.sin() * length)
}
fn branch(wood: &mut Geometry, rng: &mut Rng, start: Vec3, heading: f32, len: f32, radius: f32, depth: usize) {
    let segments = [3, 4, 6][depth];
    let mut prev = start;
    let mut prev_radius = radius;
    let slope = rng.range(-0.43, 0.33);
    let turn = rng.range(-0.68, 0.68);
    let sag = rng.range(0.05, 0.46);
    for i in 0..segments {
        let t = (i + 1) as f32 / segments as f32;
        let angle = heading + t * turn + rng.range(-0.17, 0.17);
        let l = len / segments as f32;
        let target = point(prev, angle, l, (slope + (t - 0.36) * sag + rng.range(-0.23, 0.32)) * l);
        let r = (radius * (1. - 0.94 * t).powf(0.82)).max(0.0015);
        wood.tube(prev, target, prev_radius, r, if depth == 2 { 8 } else { 4 }, rng.range(0.54, 0.78));
        if depth > 0 && i > 0 && t < 0.95 && rng.unit() > 0.19 {
            let side = if i % 2 == 0 { -1. } else { 1. };
            let next = angle + side * rng.range(0.32, 1.28);
            let extent = len * rng.range(0.11, 0.48);
            branch(wood, rng, target, next, extent, r * 0.47, depth - 1);
        }
        prev = target;
        prev_radius = r;
    }
}
/// Generated families use independent seeds for the bark, the crown, and the
/// lower branches. Adjusting the canopy leaves the trunk and collision size fixed.
pub fn grow(spec: &Species, seed: u32) -> [Geometry; 3] {
    let thin = spec.form != TreeForm::Redwood;
    let mut needles = Geometry::default();
    let mut wood = Geometry::default();
    let mut rng = Rng(seed);
    let h = rng.range(spec.height.x, spec.height.y);
    let radius = rng.range(spec.radius.x, spec.radius.y);
    let lean = Vec3::new(rng.range(-0.038, 0.038), 0., rng.range(-0.055, 0.055)) * spec.lean;
    let at = |y: f32| {
        Vec3::new((y * 0.42).sin() * 0.083, y, (y * 0.25).sin() * 0.16) * Vec3::new(radius, 1., radius)
            + lean * y * (0.5 + y / h)
    };
    let sides = if thin { 22 } else { 144 };
    let rings = if thin { 37 } else { 94 };
    let roots = if thin { 5 } else { 10 };
    let mut toes = Vec::new();
    for i in 0..roots {
        let a = (i as f32 + rng.range(-0.27, 0.27)) * TAU / roots as f32;
        toes.push((a, rng.range(0.18, 0.89), rng.range(0.45, 0.98), rng.range(0.13, 0.25)));
    }
    let shape = |y: f32| {
        let t = (y / h).clamp(0., 1.);
        radius * (1. - t * 0.99).powf(spec.taper) * (1. - 0.13 * smooth(0., 0.31, t))
    };
    // A redwood on the shoulder of a steep trail can have several metres of
    // exposed root on the downhill side. Return the toes inward below grade
    // and carry a tapered core past the deepest plausible point of contact.
    let bark_repeats = (radius * TAU / if thin { 1.51 } else { 1.26 }).round().max(1.);
    let below = if thin { 3 } else { 11 };
    for j in 0..=rings {
        let f = (j as f32 - below as f32) / (rings - below) as f32;
        let y = if j < below {
            let depth = (below - j) as f32 / below as f32;
            -depth.powf(1.58) * (radius * 2.82 + 0.19)
        } else {
            f.powf(1.63) * h
        };
        let buried = (1. - smooth(-2.53, -0.4, y / radius)).clamp(0., 1.);
        let rise = shape(y);
        for i in 0..=sides {
            let u = i as f32 / sides as f32;
            let a = u * TAU;
            let (s, c) = a.sin_cos();
            let detail = noise(Vec2::new(c * 9. + y * 0.14, s * 7. + y * 0.16), seed);
            let ridges = (a * 7. + 0.48 * (a * 2. + y * 0.3).sin() + 0.165 * y).cos() * 0.025
                + (a * 21. + 0.3 * y).cos() * 0.009
                + (detail - 0.5) * 0.079
                + (a * 3. + y * 0.11).sin() * 0.064;
            let mut flare = 0.;
            for &(angle, scale, rate, width) in &toes {
                let distance = (1. - (a - angle - (y * 0.08).sin() * 0.27).cos()).max(0.);
                let key = (-distance / (width * width)).exp();
                flare += key * scale * (-rate * y.max(-0.44 * radius) / radius.max(0.52)).exp();
            }
            // A rounded toe keeps its silhouette at grade. The previous exponential
            // continued to widen into the air on the downhill side.
            let buttress = 0.235 * (-0.84 * y.max(-0.22)).exp() + flare;
            let depth =
                1. + ridges * spec.furrows + spec.flare * buttress * (1. - 0.96 * buried) - 0.36 * buried;
            let outward = Vec3::new(c, 0., s);
            let p = at(y) + outward * rise * depth;
            let moss = (1. - smooth(-0.55, 2.55, y))
                * smooth(0.35, 0.79, noise(Vec2::new(p.x + p.y * 0.23, p.z + p.y * 0.45), seed ^ 0x51));
            let shade = (0.93 + ridges + 0.21 * detail) * (1. - 0.44 * (1. - smooth(-0.45, 1.75, y)));
            let color = Vec3::ONE.lerp(Vec3::new(0.78, 1.13, 0.56), moss * spec.moss) * shade;
            let uv = Vec2::new(
                u * bark_repeats + 0.007 * (y * 1.26 + 2. * s).sin() + 0.023 * (y * 0.31 + 3. * c).sin(),
                (-y / (if thin { 1.19 } else { 1.71 }) + 0.25 * buttress * spec.flare * (1. - buried * 0.5))
                    + (a * 2. + y * 0.13).cos() * 0.082,
            );
            wood.vertices.push(Vertex::new(p, Vec3::ZERO, uv).color(color.extend(1.)));
            if i < sides && j < rings {
                let a = j * (sides + 1) + i;
                let b = a + sides + 1;
                wood.indices.extend_from_slice(&[a, b, a + 1, b, b + 1, a + 1]);
            }
        }
    }
    let trunk = wood.indices.len();
    let crown_wood = if spec.form == TreeForm::Snag {
        snag::lower_crown(spec, seed, h, &at, &shape, &mut needles)
    } else {
        crown::grow(spec, seed, h, &at, &shape, &mut needles)
    };
    let stubs = match spec.form {
        TreeForm::Redwood => 55.,
        TreeForm::Fir => 11.,
        TreeForm::Snag => 0.,
    };
    for k in 0..(stubs * spec.deadwood) as u32 {
        let y = rng.range(3.75f32.min(h * 0.135), 0.92 * h);
        let r = shape(y);
        let angle = (k as f32 * 2.39996) + rng.range(-0.66, 0.66);
        let len = if thin {
            0.18 + rng.unit().powi(2) * 2.42
        } else {
            0.04 + 2.4 * rng.unit().powi(4) * smooth(2.5, 12., y)
        };
        let w = if thin { rng.range(0.012, 0.038) } else { rng.range(0.041, 0.117) };
        let start = point(at(y), angle, r * 0.89, 0.);
        branch(&mut wood, &mut rng, start, angle, len + r * 0.28, w, if len > 0.8 { 2 } else { 0 });
    }
    // Close both ends so lifted / fallen stems have a solid silhouette.
    for i in 1..sides - 1 {
        wood.indices.extend_from_slice(&[0, i, i + 1]);
    }
    // Closed top for broken trunks.
    let last = rings * (sides + 1);
    for i in 1..sides - 1 {
        wood.indices.extend_from_slice(&[last, last + i + 1, last + i]);
    }
    wood.build_tangents();
    for row in 0..=rings {
        let left = (row * (sides + 1)) as usize;
        let right = left + sides as usize;
        let n = (Vec3::from(wood.vertices[left].normal) + Vec3::from(wood.vertices[right].normal))
            .normalize_or_zero();
        wood.vertices[left].normal = n.into();
        wood.vertices[right].normal = n.into();
    }
    let adapter =
        meshopt::VertexDataAdapter::new(bytemuck::cast_slice(&wood.vertices), size_of::<Vertex>(), 0).unwrap();
    for (j, ratio) in [0.32, 0.075].into_iter().enumerate() {
        let indices = if j == 0 { &wood.indices[..] } else { &wood.indices[..trunk] };
        wood.lods[j] = meshopt::simplify(
            indices,
            &adapter,
            (indices.len() as f32 * ratio) as usize,
            0.065,
            meshopt::SimplifyOptions::empty(),
            None,
        );
    }
    needles.build_tangents();
    [wood, crown_wood, needles]
}
