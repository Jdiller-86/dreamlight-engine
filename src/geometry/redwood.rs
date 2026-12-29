//! Fluted, tapered old-growth stems. Basal ridges spread into toes and branch stubs fork in 3D.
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
// Sparse foliage grows on the last few years of secondary shoots. A spray is
// a folded fan, with a central vein and two sides using different tip normals.
fn fan(needles: &mut Geometry, r: &mut Rng, start: Vec3, tangent: Vec3, scale: f32, vigor: f32) {
    let reach = scale * r.range(0.54, 1.25);
    let tip = tangent.normalize_or(Vec3::Y);
    let width = reach * r.range(0.32, 0.53);
    for k in 0..2 {
        let roll = (k as f32) * 1.57 + r.range(-0.81, 0.81);
        let lateral = tip.cross(Vec3::Y).normalize_or(Vec3::X);
        let side = lateral * roll.cos() + tip.cross(lateral) * roll.sin();
        let normal = tip.cross(side);
        let up = if normal.y < 0. { -normal } else { normal };
        let color = r.range(0.67, 1.11) * vigor;
        let (u, v, w, h) = match (r.unit() * 3.) as u32 {
            0 => (0.30, 0.782, 0.344, 0.387),
            1 => (0.635, 0.831, 0.347, 0.416),
            _ => (0.642, 0.377, 0.35, 0.342),
        };
        let base = needles.vertices.len() as u32;
        for j in 0..=2 {
            let t = j as f32 * 0.5;
            let p = start + tip * (reach * t) - Vec3::Y * sq(t) * reach * 0.16;
            for i in 0..=2 {
                let b = i as f32 - 1.;
                let dir = p + side * width * b - up * width * b.abs() * 0.48;
                let n = (up + side * b * 0.46 + Vec3::Y * 0.53).normalize_or(Vec3::Y);
                let uv = Vec2::new(u + w * i as f32 * 0.5, v - t * h);
                let tint = Vec3::new(0.81, 0.93, 0.59) * color * (0.54 + 0.51 * t);
                needles.vertices.push(Vertex::new(dir, n, uv).color(tint.extend(1.)));
                if i < 2 && j < 2 {
                    let a = base + i + j * 3;
                    let f = [a, a + 3, a + 1, a + 1, a + 3, a + 4];
                    needles.indices.extend_from_slice(&f);
                    if k == 0 {
                        needles.lods[0].extend_from_slice(&f);
                    }
                    if k == 0 && (base / 18).is_multiple_of(3) {
                        needles.lods[1].extend_from_slice(&f);
                    }
                }
            }
        }
    }
}
fn sq(x: f32) -> f32 {
    x * x
}

fn whorl(
    wood: &mut Geometry,
    needles: &mut Geometry,
    r: &mut Rng,
    start: Vec3,
    angle: f32,
    length: f32,
    vigor: f32,
) {
    let dir = Vec3::new(angle.cos(), 0., angle.sin());
    let cross = dir.cross(Vec3::Y);
    let drop = r.range(-0.78, 0.44);
    let bend = r.range(-0.23, 0.23);
    let lift = r.range(0.09, 0.5);
    let radius = r.range(0.015, 0.043) * (0.74 + length * 0.28);
    let steps = (length * 3.9).round() as u32 + 2;
    let mut prev = start;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let lateral = r.range(-0.035, 0.035);
        let p = start
            + length
                * t
                * (dir + cross * (bend * t + lateral) + Vec3::Y * (drop + t * lift + r.range(-0.039, 0.039)));
        let w = radius * (1.04 - t).powf(0.76);
        wood.tube(prev, p, (w + radius / steps as f32).min(radius), w, if i < 4 { 7 } else { 4 }, 0.81);
        if i > 1 && length > 0.37 && r.unit() > 0.11 {
            let s = if i % 2 == 0 { 1. } else { -1. };
            let spread = r.range(0.42, 1.09);
            let extent = (length * (1. - t) * r.range(0.16, 0.56) + r.range(0.07, 0.2)).min(1.15);
            let fork = dir * r.range(0.26, 0.73) + cross * spread * s + Vec3::Y * r.range(-0.65, 0.53);
            let mut a = p;
            for j in 1..=4 {
                let q = (j as f32) * 0.25;
                let b = p + extent
                    * q
                    * (fork + Vec3::Y * (r.range(-0.081, 0.081) + q * 0.33) + cross * r.range(-0.043, 0.043));
                let w0 = (w * 0.5).clamp(0.004, 0.019);
                wood.tube(a, b, w0 * (1.3 - q), w0 * (1.06 - q), 4, 0.65);
                let side = if j % 2 == 0 { 1. } else { -1. };
                let last = (b - a) * r.range(0.29, 1.44)
                    + Vec3::Y * r.range(-0.104, 0.077)
                    + dir * r.range(0.05, 0.21) * side;
                if j < 4 && r.unit() > 0.29 {
                    wood.tube(b, b + last, w0 * (0.56 - 0.37 * q), 0.00086, 3, 0.64);
                }
                if vigor > 0. && r.unit() < vigor * 0.71 {
                    fan(needles, r, a, b - a + last * 0.83, 0.29 + extent * 0.29, vigor + 0.18);
                }
                a = b;
            }
        }
        if t > 0.68 && vigor > 0. && r.unit() < vigor {
            fan(needles, r, prev, p - prev, 0.59, vigor + 0.12);
        }
        prev = p;
    }
}
// A branch follows a sagging, curved leader. Smaller shoots break its
// outline. Folded fans are reserved for terminal growth, never whole trees.
#[allow(clippy::too_many_arguments)]
fn bough(
    wood: &mut Geometry,
    foliage: &mut Geometry,
    r: &mut Rng,
    start: Vec3,
    angle: f32,
    len: f32,
    spec: &Species,
    scale: f32,
) {
    let x = Vec3::new(angle.cos(), 0., angle.sin());
    let z = x.cross(Vec3::Y);
    let drop = spec.droop * r.range(0.41, 1.21) - r.range(-0.12, 0.33);
    let lift = r.range(0.12, 0.51);
    let bend = r.range(-0.37, 0.37);
    let radius = len * r.range(0.015, 0.037);
    let sections = ((len / scale * 2.9).round() as u32).clamp(4, 18);
    let mut prev = start;
    let mut prev_w = radius;
    let health = r.range(0.71, 1.2);
    for i in 1..=sections {
        let t = i as f32 / sections as f32;
        let radial = drop * (-t) + lift * t * t + r.range(-0.033, 0.042);
        let p = start + len * (x * t + z * (bend * t * t + r.range(-0.033, 0.033)) + Vec3::Y * radial);
        let w = radius * (1.05 - t).powf(1.06);
        wood.tube(prev, p, prev_w, w, if i > 3 { 4 } else { 6 }, 0.68);
        let tangent = (p - prev).normalize_or(x);
        let span = (len * (1. - t) * r.range(0.16, 0.34) + 0.31 * scale).min(1.47 * scale);
        for side in [-1., 1.] {
            if (t < 0.2 && r.unit() < 0.76) || r.unit() > spec.density * 1.2 {
                continue;
            }
            let pos = prev.lerp(p, r.range(0.36, 1.));
            let dir =
                tangent * r.range(0.28, 0.95) + side * z * r.range(0.45, 1.05) + Vec3::Y * r.range(-0.53, 0.43);
            let end = pos + dir * span;
            if span > 0.39 * scale {
                wood.tube(pos, end, w * 0.45, 0.004 * scale, 3, 0.71);
            }
            let reach = span * 0.94 + 0.28 * scale;
            fan(foliage, r, pos, dir, reach, health);
            if r.unit() < spec.density {
                let twig = dir + Vec3::Y * r.range(-0.39, 0.91) + x * r.range(-0.36, 0.8);
                fan(foliage, r, pos.lerp(end, 0.42), twig, reach * 0.8, health);
            }
        }
        if t > 0.62 && r.unit() <= spec.density {
            fan(foliage, r, prev, tangent, scale * 0.96, health);
        }
        prev = p;
        prev_w = w;
    }
}

fn crown(
    spec: &Species,
    seed: u32,
    h: f32,
    at: &impl Fn(f32) -> Vec3,
    shape: &impl Fn(f32) -> f32,
    foliage: &mut Geometry,
) -> Geometry {
    let mut branches = Geometry::default();
    let mut r = Rng(seed ^ 0x1600bd2f);
    let base = spec.crown.clamp(0., 0.995);
    let width = spec.width * r.range(0.91, 1.22);
    let scale = (width * 0.177).clamp(0.25, 1.26);
    let phases = [r.range(-PI, PI), r.range(-PI, PI)];
    for i in 0..spec.branches {
        let q = (i as f32 + r.unit()) / spec.branches.max(1) as f32;
        let tier = (q * 27.73 + phases[1]).cos();
        let y = h * (base + q * (1. - base));
        let a = i as f32 * 2.39996 + r.range(-0.29, 0.29);
        let start = point(at(y), a, shape(y) * 0.7, 0.);
        let habit = if spec.form == TreeForm::Redwood {
            (1. - q.powf(1.56)).sqrt() * (0.68 + 0.25 * (q * PI).sin())
        } else {
            (1. - q).powf(0.77)
        };
        let len = width * habit * r.range(0.63, 1.28) * (1. + tier * 0.21 + (a * 2. + phases[0]).cos() * 0.13);
        if len > scale * 0.31 {
            bough(&mut branches, foliage, &mut r, start, a, len, spec, scale);
        }
    }
    if spec.density > 0. && spec.branches > 0 {
        for i in 0..9 {
            let a = i as f32 * 2.39996;
            fan(foliage, &mut r, at(h - scale * 0.44), Vec3::new(a.sin(), 1., a.cos()), scale, 1.);
        }
    }
    branches.finish(false);
    branches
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
        let mature = rng.range(0.48, 0.88);
        let first = rng.range(0.75, 2.34).min(h * 0.2);
        let bare = spec.crown
            + match seed % 4 {
                0 => -0.18,
                1 => 0.13,
                2 => 0.29,
                _ => -0.09,
            };
        for k in 0..spec.branches {
            let q = (k as f32 + rng.unit()) / spec.branches.max(1) as f32;
            let y = first + q * (h - first);
            let angle = k as f32 * 2.39996 + rng.range(-0.52, 0.52);
            let len = 0.105 + (1. - q * q) * rng.unit().powf(1.12) * spec.width;
            let v = if q > bare && len > 0.71 && rng.unit() > 0.22 {
                mature * rng.range(0.73, 1.42) * spec.density * 1.37
            } else {
                0.
            };
            let start = point(at(y), angle, shape(y) * 0.76, 0.);
            whorl(&mut wood, &mut needles, &mut rng, start, angle, len, v);
        }
        Geometry::default()
    } else {
        crown(spec, seed, h, &at, &shape, &mut needles)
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
