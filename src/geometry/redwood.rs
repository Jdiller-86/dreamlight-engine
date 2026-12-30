//! Fluted, tapered old-growth stems. Basal ridges spread into toes and branch stubs fork in 3D.
mod crown;
mod needles;
mod plates;
pub(crate) use plates::Relief;
mod snag;
mod stubs;
mod sweep;
use super::*;
use crate::scene::{Species, TreeForm};
use crate::terrain::{noise, smooth};
use needles::spray;
fn point(origin: Vec3, heading: f32, length: f32, height: f32) -> Vec3 {
    origin + Vec3::new(heading.cos() * length, height, heading.sin() * length)
}
/// Generated families use independent seeds for the bark, the crown, and the
/// lower branches. Adjusting the canopy leaves the trunk and collision size fixed.
pub fn grow(spec: &Species, seed: u32) -> [Geometry; 3] {
    grow_with_relief(spec, seed, None)
}

pub(crate) fn grow_with_relief(spec: &Species, seed: u32, relief: Option<&Relief>) -> [Geometry; 3] {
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
    let ribs = plates::Ribs::new(seed, radius, spec.rind, thin);
    let wound = plates::Wound::new(seed, radius, h, if thin { 0. } else { spec.rind });
    let sides = if thin && relief.is_some() { 38 } else { ribs.sides() };
    let detailed = !thin && relief.is_some();
    let rings = if thin {
        if relief.is_some() { 67 } else { 37 }
    } else if detailed {
        121
    } else {
        94
    };
    // Some stems have a few broad buttresses, others have a dense,
    // twisting skirt. Give each toe a separate centerline and taper.
    let roots = if thin { 5 } else { rng.range(6., 13.) as u32 };
    let vigor = rng.range(0.67, 1.08) * (10. / roots as f32).sqrt();
    let twist = rng.range(-0.31, 0.31);
    let phase = rng.range(0., TAU);
    let mut toes = Vec::new();
    for i in 0..roots {
        let a = (i as f32 + rng.range(-0.34, 0.34)) * TAU / roots as f32 + phase;
        let length = vigor * rng.range(0.17, 0.93);
        let width = rng.range(0.086, 0.218);
        toes.push((a, length, rng.range(0.36, 1.15), width, rng.range(-0.32, 0.32)));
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
        } else if detailed {
            // Half the rings in the first fifth of the bole. Continue with
            // the same derivative as the fine spacing gives way to the crown.
            h * (0.37 * f + 2.52 * (f - 0.5).max(0.).powi(2))
        } else {
            f.powf(1.63) * h
        };
        let buried = (1. - smooth(-2.53, -0.4, y / radius)).clamp(0., 1.);
        let rise = shape(y);
        for i in 0..=sides {
            let u = i as f32 / sides as f32;
            let section = ribs.sample(i, sides, y, rise);
            let a = section.angle;
            let (s, c) = a.sin_cos();
            let detail = noise(Vec2::new(c * 9. + y * 0.14, s * 7. + y * 0.16), seed);
            let ridges = (a * 7. + 0.48 * (a * 2. + y * 0.3).sin() + 0.165 * y).cos() * 0.025
                + (a * 21. + 0.3 * y).cos() * 0.009
                + (detail - 0.5) * 0.079
                + (a * 3. + y * 0.11).sin() * 0.064;
            let mut flare = 0.;
            let turn = twist * (y * 0.43).sin();
            for &(angle, scale, rate, width, bend) in &toes {
                let curl = bend * (y * 0.89 + angle * 3.).sin() * 0.45;
                let distance = (1. - (a - angle - turn - curl).cos()).max(0.);
                let key = (-distance / (width * width)).exp();
                flare += key * scale * (-rate * y.max(-0.44 * radius) / radius.max(0.52)).exp();
            }
            // A rounded toe keeps its silhouette at grade. The previous exponential
            // continued to widen into the air on the downhill side.
            let buttress = 0.216 * vigor * (-0.84 * y.max(-0.22)).exp() + flare;
            let (injury, healing) = wound.shape((i % sides) as f32 * TAU / sides as f32, y);
            let depth = 1. + injury + ridges * spec.furrows + spec.flare * buttress * (1. - 0.96 * buried)
                - 0.36 * buried;
            let outward = Vec3::new(c, 0., s);
            let p = at(y) + outward * (rise * depth + section.height).max(rise * 0.26);
            let moss = (1. - smooth(-0.55, 2.55, y))
                * smooth(0.35, 0.79, noise(Vec2::new(p.x + p.y * 0.23, p.z + p.y * 0.45), seed ^ 0x51));
            let shade = (0.93 + ridges + 0.21 * detail) * (1. - 0.44 * (1. - smooth(-0.45, 1.75, y)));
            let color =
                Vec3::ONE.lerp(Vec3::new(0.78, 1.13, 0.56), moss * spec.moss) * shade * section.tint * healing;
            let uv = Vec2::new(
                u * bark_repeats + 0.007 * (y * 1.26 + 2. * s).sin() + 0.023 * (y * 0.31 + 3. * c).sin(),
                (-y / (if thin { 1.19 } else { 1.71 }) + 0.13 * buttress * spec.flare * (1. - buried * 0.5))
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
    let stride = (sides + 1) as usize;
    if !thin {
        plates::root_uv(&mut wood.vertices, stride, bark_repeats, radius);
    }
    if let Some(relief) = relief {
        for row in wood.vertices.chunks_exact_mut(stride) {
            let y = row[0].position[1];
            let weight = (1. - smooth(5.3, 13., y)) * smooth(0.09, 0.65, shape(y));
            relief.displace(row, at(y), weight * spec.rind);
        }
    }
    let trunk = wood.indices.len();
    let crown_wood = if spec.form == TreeForm::Snag {
        snag::lower_crown(spec, seed, h, &at, &shape, &mut needles)
    } else {
        crown::grow(spec, seed, h, &at, &shape, &mut needles)
    };
    let stem = stubs::Stem { sides, rings, below, height: h, repeats: bark_repeats };
    stem.age(&mut wood, spec, seed, &at, &shape);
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
        let t = Vec4::from(wood.vertices[left].tangent).truncate()
            + Vec4::from(wood.vertices[right].tangent).truncate();
        let t = (t - n * t.dot(n))
            .try_normalize()
            .unwrap_or_else(|| n.any_orthonormal_vector())
            .extend(wood.vertices[left].tangent[3]);
        wood.vertices[left].tangent = t.into();
        wood.vertices[right].tangent = t.into();
    }
    let adapter =
        meshopt::VertexDataAdapter::new(bytemuck::cast_slice(&wood.vertices), size_of::<Vertex>(), 0).unwrap();
    let budgets = if detailed { [0.19, 0.038] } else { [0.32, 0.075] };
    for (j, ratio) in budgets.into_iter().enumerate() {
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
