//! Centimetre-scale ground cover. Geometry is generated once per recipe.
//! Each tuft contains many connected parts. Coarse LODs retain the largest
//! pieces, so a disappearing needle never takes the whole deposit with it.
use super::*;
use crate::{
    scene::{Debris, Litter},
    terrain::smooth,
};

fn direction(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), 0., angle.sin())
}

fn color(r: &mut Rng, a: Vec3, b: Vec3) -> Vec3 {
    a.lerp(b, r.unit()) * r.range(0.72, 1.23)
}

fn tint(g: &mut Geometry, start: usize, c: Vec3) {
    for v in &mut g.vertices[start..] {
        v.color = (Vec4::from(v.color) * c.extend(1.)).into();
    }
}

fn needle(g: &mut Geometry, m: &Litter, r: &mut Rng, p: Vec3, heading: f32, length: f32) {
    let f = direction(heading);
    let side = f.cross(Vec3::Y);
    let w = r.range(0.00042, 0.00115) * m.width;
    let col = color(r, Vec3::new(0.043, 0.015, 0.007), Vec3::new(0.303, 0.13, 0.047));
    let curl = r.range(-0.16, 0.16) * m.curl;
    let dip = r.range(-0.068, 0.102) * m.curl;
    let base = g.vertices.len() as u32;
    let n = (Vec3::Y + side * r.range(-1.2, 1.2)).normalize();
    let y = r.range(-0.001, 0.003);
    for j in 0..3u32 {
        let u = j as f32 * 0.5;
        let offset = (u * PI).sin();
        let center = p
            + f * length * (u - 0.5)
            + side * (length * offset * curl)
            + Vec3::Y * (y + length * dip * offset);
        let half = w * [0.61, 1., 0.14][j as usize];
        let tint = col * (0.67 + u * 0.66);
        for k in 0..2 {
            let sign = k as f32 * 2. - 1.;
            let pos = center + side * sign * half;
            g.vertices.push(
                Vertex::new(pos, (n + side * sign * 0.33).normalize(), Vec2::new(k as f32, u))
                    .color((tint * (1. + sign * 0.11)).extend(1.)),
            );
        }
    }
    for i in [base, base + 2] {
        g.indices.extend_from_slice(&[i, i + 1, i + 2, i + 2, i + 1, i + 3]);
    }
}

fn leaf(g: &mut Geometry, m: &Litter, r: &mut Rng, p: Vec3, heading: f32, length: f32) {
    let f = direction(heading);
    let side = f.cross(Vec3::Y);
    let width = length * r.range(0.14, 0.34) * m.width;
    let curve = r.range(-0.17, 0.17) * m.curl;
    let fold = r.range(-0.27, 0.66) * m.curl;
    let twist = r.range(-0.45, 0.51) * m.curl;
    let arch = r.range(-0.068, 0.133) * m.curl;
    let bronze = Vec3::new(0.237, 0.086, 0.0096);
    let other = match (r.unit() * 5.) as u32 {
        0 => Vec3::new(0.29, 0.205, 0.069),
        1 => Vec3::new(0.19, 0.185, 0.058),
        2 => Vec3::new(0.125, 0.038, 0.013),
        _ => Vec3::new(0.047, 0.016, 0.006),
    };
    let c = color(r, other, bronze);
    let root = p - f * (length * 0.5) + Vec3::Y * 0.0018;
    let tint_start = g.vertices.len();
    g.tube(root - f * length * 0.21, root, length * 0.006, length * 0.009, 3, 1.);
    tint(g, tint_start, c * 0.52);
    let row0 = g.vertices.len() as u32;
    for j in 0..=7 {
        let t = j as f32 / 7.;
        let k = (PI * t).sin().max(0.);
        let spine = root
            + f * length * t
            + side * curve * length * k
            + Vec3::Y * (arch * (1. - k) * length + length * 0.024 * k);
        let normal = (Vec3::Y - f * arch * (t - 0.5) * 6. - side * twist * (t - 0.5)).normalize();
        for a in -1..=1i32 {
            let s = a as f32;
            let edge = width * (0.014 + k.powf(0.73) * (1.17 - 0.47 * t)) * r.range(0.67, 1.15);
            let y = (fold + twist * s * (t - 0.5) + r.range(-0.16, 0.16)) * edge * s.abs();
            let pt = spine + side * edge * s + Vec3::Y * y;
            let n = (normal - side * (s * fold) + f * r.range(-0.21, 0.21)).normalize();
            let light = if a == 0 { 1.11 } else { r.range(0.47, 1.) };
            g.vertices.push(Vertex::new(pt, n, Vec2::new(s * 0.5 + 0.5, t)).color((c * light).extend(1.)));
        }
        if j > 0 {
            let idx = row0 + (j - 1) * 3;
            g.indices.extend_from_slice(&[
                idx,
                idx + 1,
                idx + 3,
                idx + 1,
                idx + 4,
                idx + 3,
                idx + 1,
                idx + 2,
                idx + 4,
                idx + 2,
                idx + 5,
                idx + 4,
            ]);
        }
    }
    // Raise the fine central vein and end it just short of the leaf tip.
    for j in 0..6 {
        let center = row0 + j * 3 + 1;
        let a = g.vertices[center as usize].p() + Vec3::Y * 0.00021;
        let b = g.vertices[center as usize + 3].p() + Vec3::Y * 0.00021;
        let w = length * (1. - j as f32 / 7.) * 0.008;
        g.quad(
            [a - w * side, a + w * side, b + w * side, b - w * side],
            Vec3::Y,
            UV,
            [(c * 1.76).extend(1.); 4],
        );
    }
}

fn stone(g: &mut Geometry, m: &Litter, r: &mut Rng, p: Vec3, heading: f32, length: f32) {
    let f = direction(heading);
    let side = f.cross(Vec3::Y);
    let width = length * r.range(0.33, 0.93) * m.width;
    let h = width * r.range(0.17, 0.46);
    let key = r.unit();
    let c = if key < 0.17 {
        color(r, Vec3::new(0.046, 0.042, 0.037), Vec3::new(0.19, 0.18, 0.149))
    } else if key < 0.29 {
        color(r, Vec3::new(0.27, 0.167, 0.089), Vec3::new(0.295, 0.247, 0.147))
    } else {
        color(r, Vec3::new(0.046, 0.021, 0.01), Vec3::new(0.144, 0.073, 0.043))
    };
    let sides = if length > 0.021 { 7 } else { 5 };
    let mut ring = Vec::new();
    for j in 0..sides {
        let a = (j as f32 + r.range(-0.21, 0.21)) * TAU / sides as f32;
        ring.push(
            (f * length * a.cos() + side * width * a.sin()) * r.range(0.35, 0.60)
                + Vec3::Y * h * r.range(-0.24, 0.18),
        );
    }
    let offset = f * length * r.range(-0.14, 0.14) + side * width * r.range(-0.095, 0.095);
    let tilt = r.range(-0.41, 0.41);
    let col = g.vertices.len();
    for ring_index in 0..3 {
        let size = [0.65, 1., r.range(0.3, 0.78)][ring_index];
        let y = h * [-0.74, 0.26, 1.][ring_index];
        let stain = [0.33, 0.62, 1.08][ring_index];
        for &d in &ring {
            let t = if ring_index == 2 { 1. } else { 0. };
            let v = p + d * size + Vec3::Y * (y + tilt * d.dot(f) * t * 0.46) + offset * t;
            let uv = Vec2::new(d.dot(f) / length, d.dot(side) / width) * 0.39 + Vec2::splat(0.5);
            let n = (d.normalize() + Vec3::Y * [-0.32, 0.37, 2.2][ring_index]).normalize();
            g.vertices.push(Vertex::new(v, n, uv).color((c * stain * r.range(0.81, 1.13)).extend(1.)));
        }
    }
    for j in 0..sides {
        let next = (j + 1) % sides;
        for i in 0..2 {
            let a = col + i * sides;
            let [a, b, c, d] = [a + j, a + next, a + j + sides, a + next + sides].map(|x| x as u32);
            g.indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
        if j > 0 && j + 1 < sides {
            let t = col + 2 * sides;
            g.indices.extend_from_slice(&[t, t + j + 1, t + j].map(|x| x as u32));
        }
    }
}
fn woody(g: &mut Geometry, m: &Litter, r: &mut Rng, p: Vec3, heading: f32, length: f32) {
    let root = m.kind == Debris::Roots;
    let base_radius = length * m.width * if root { r.range(0.022, 0.061) } else { r.range(0.012, 0.039) };
    let col = color(r, Vec3::new(0.046, 0.021, 0.008), Vec3::new(0.151, 0.073, 0.031));
    let mut prev = p - direction(heading) * length * 0.45;
    let drift = r.range(-0.34, 0.34);
    let mut yaw = heading;
    let mut before_radius = base_radius;
    let steps = if root { 32 } else { 6 };
    let sides = if root { 14 } else { 5 };
    let mut walk = 0.;
    let phase = r.range(0., TAU);
    let mut last = None;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let width = base_radius * (1. - t * 0.91).powf(0.74) * r.range(0.81, 1.16);
        let arc = (t * 12. + phase).sin();
        let dir = direction(yaw);
        let side = dir.cross(Vec3::Y);
        let mut pt = if i == 0 { prev } else { prev + dir * length / steps as f32 };
        pt.y = if root {
            base_radius
                * ((t * PI).sin() * 1.15 - 1.08 + 0.43 * m.curl * arc - 0.55 * (1. - smooth(0., 0.15, t)))
        } else {
            width * 0.67 + base_radius * 0.84 * (arc + 0.19) * m.curl
        };
        walk += pt.distance(prev);
        let offset = g.vertices.len() as u32;
        for j in 0..=sides {
            let u = j as f32 / sides as f32;
            let a = u * TAU;
            let n = side * a.cos() + Vec3::Y * a.sin();
            let radial = 1.
                + (a * 4. + t * 8.).sin() * 0.106
                + if root {
                    (a * 7. + t * 9. + phase).sin() * 0.084 + (a * 2. + t * 22.).sin() * 0.117
                } else {
                    0.
                };
            let contour = pt + n * width * radial;
            let uv =
                if root { Vec2::new(u * TAU * base_radius, walk) } else { Vec2::new(walk / 0.38, u * 0.47) };
            let shade = (0.68 + 0.27 * n.y + 0.095 * (a * 3.).cos()) * r.range(0.77, 1.21);
            g.vertices.push(Vertex::new(contour, n, uv).color((col * shade).extend(1.)));
            if j < sides
                && let Some(old) = last
            {
                let a = old + j;
                let b = offset + j;
                g.indices.extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
            }
        }
        last = Some(offset);
        if i > 0 && t < 0.96 && r.unit() < 0.32 {
            let sign = if r.unit() < 0.5 { -1. } else { 1. };
            let out = direction(yaw + sign * r.range(0.55, 1.09));
            let end = pt + length * r.range(0.11, 0.32) * out;
            let mut knee = pt.lerp(end, 0.46) + dir * length * r.range(-0.054, 0.062);
            knee.y = if root { width * 0.11 } else { width * 1.2 };
            let end = Vec3::new(end.x, if root { -before_radius * 0.68 } else { width * 0.58 }, end.z);
            let start = g.vertices.len();
            g.tube(pt, knee, width * 0.65, width * 0.39, 5, 0.75);
            g.tube(knee, end, width * 0.41, width * 0.08, 4, 1.);
            if root {
                for v in &mut g.vertices[start..] {
                    v.uv = [v.uv[0] * 3.3 * width, v.uv[1] * length * 0.22];
                }
            }
            tint(g, start, col);
        }
        yaw = heading + drift * t + (yaw - heading) * 0.53 + r.range(-0.24, 0.24) * m.curl;
        prev = pt;
        before_radius = width;
    }
}

fn cone(g: &mut Geometry, m: &Litter, r: &mut Rng, p: Vec3, heading: f32, length: f32) {
    let f = direction(heading);
    let side = f.cross(Vec3::Y);
    let radius = length * r.range(0.2, 0.33) * m.width;
    let core = p + Vec3::Y * (radius * 0.74) - f * length * 0.5;
    let c = color(r, Vec3::new(0.047, 0.024, 0.011), Vec3::new(0.134, 0.052, 0.014));
    let start = g.vertices.len();
    g.tube(core, core + f * length, radius * 0.59, radius * 0.14, 8, 0.37);
    tint(g, start, c);
    let a = r.range(0., TAU);
    for i in 0..52 {
        let u = i as f32 / 52.;
        let axis = a + i as f32 * 2.3999631;
        let radial = side * axis.cos() + Vec3::Y * axis.sin();
        let normal = radial.cross(f);
        let center = core + f * u * length;
        let r = (radius * (1.02 - u.powi(3)) * ((u * PI).sin().max(0.).powf(0.25) * 0.57 + 0.43)).max(0.0001);
        let tip = center + radial * r + f * length * 0.125 * m.curl;
        let v = normal * r * 0.33;
        let base = center + radial * r * 0.27;
        let col = (c * 1.4).extend(1.);
        g.quad(
            [base - v * 0.44, base + v * 0.44, tip + v, tip - v],
            (radial - f * 0.48).normalize(),
            UV,
            [(c * 0.25).extend(1.), (c * 0.31).extend(1.), col, col],
        );
        let lip = f * length * 0.032;
        g.quad([tip - v, tip + v, tip + v * 0.84 + lip, tip - v * 0.84 + lip], radial, UV, [col; 4]);
    }
}

// A woody root emerges from the slope, divides, and disappears into the
// next bank. Longitudinal grooves and finer strands share the same centre
// curve. Radius, fork count, branch lengths and directions vary per seed.
#[derive(Clone, Copy)]
struct Root {
    start: Vec3,
    heading: f32,
    length: f32,
    radius: f32,
    color: Vec3,
    order: u32,
}

fn grow_root(g: &mut Geometry, m: &Litter, r: &mut Rng, root: Root) {
    let Root { start, heading, length, radius, color, order } = root;
    let count = [88, 33, 13][order as usize];
    let sides = [24, 12, 6][order as usize];
    let seed = r.range(0., TAU);
    let seed2 = r.range(0., TAU);
    let drift = r.range(-0.59, 0.59) * m.curl;
    let bends = r.range(4.2, 9.8);
    let knots = r.range(11., 19.);
    let mut distance = 0.;
    let mut last = start;
    let mut heading_now = heading;
    let first = g.vertices.len();
    let mut branches = vec![];
    let mut fork = r.range(0.118, 0.26);
    let mut side_sign = if r.unit() < 0.5 { -1. } else { 1. };
    for i in 0..=count {
        let t = i as f32 / count as f32;
        let arc = (bends * t + seed).sin();
        let twist = (knots * t + seed2).sin();
        let theta =
            heading + drift * t + m.curl * (0.205 * arc + 0.092 * twist + 0.067 * (t * 41. + seed).sin());
        let dir = direction(theta);
        let lateral = dir.cross(Vec3::Y);
        let mut pt =
            if i == 0 { start } else { last + direction(0.5 * (theta + heading_now)) * length / count as f32 };
        heading_now = theta;
        let reach = smooth(0.66, 1., t);
        let marrow = radius * (1. - 0.96 * t).powf(0.79);
        let fissure = (t * 57. + seed2).sin();
        let width = marrow * (1. + 0.093 * twist + 0.12 * arc + 0.051 * fissure);
        let lift = radius * (0.29 * arc + 0.184 * twist + 0.061 * fissure) * m.curl;
        pt.y = if order == 0 {
            -radius * (1.76 * (1. - smooth(0., 0.267, t)) + 0.146 + 0.95 * reach) + lift
        } else {
            let y = lift * 0.86 + radius * (-0.12 - 0.85 * reach);
            start.y + (y - start.y) * smooth(0., 0.182, t)
        };
        if i > 0 {
            distance += pt.distance(last);
        }
        if t >= fork && t < 0.84 && order < 2 {
            let radius_scale = r.range(0.24, 0.61);
            let angle = r.range(0.39, 1.23);
            let end = r.range(0.21, 0.49);
            branches.push(Root {
                start: pt + lateral * side_sign * (0.265 * width) + Vec3::Y * (width * r.range(-0.23, 0.25)),
                heading: theta + angle * side_sign,
                length: length * end * (1. - 0.5 * t),
                radius: width * radius_scale,
                color: color * r.range(0.73, 1.23),
                order: order + 1,
            });
            fork += if order == 0 { r.range(0.085, 0.206) } else { r.range(0.26, 0.52) };
            side_sign *= if r.unit() < 0.78 { -1. } else { 1. };
        }
        let base = g.vertices.len();
        for j in 0..=sides {
            let u = j as f32 / sides as f32;
            let angle = (u - 0.25) * TAU;
            let a = angle + 0.29 * arc + 0.087 * twist;
            let jaw = (a * 3. + 4.3 * t + seed).sin();
            let ridge = (a * 7. + twist + seed2 + 0.38 * fissure).cos();
            let grooves = (a * 11. + t * 13. + seed).cos();
            let radial = width * (1. + 0.129 * jaw + 0.105 * ridge + 0.043 * grooves);
            let up = angle.sin();
            let n = (lateral * angle.cos() + Vec3::Y * up).normalize();
            let p = pt + radial * (lateral * (angle.cos() * (1.07 - 0.19 * up)) + Vec3::Y * up);
            let shade = (0.73 + up * 0.27 + ridge * 0.163 + 0.12 * jaw + 0.089 * grooves).max(0.15);
            let uv = Vec2::new(u * TAU * radius, distance);
            g.vertices.push(Vertex::new(p, n, uv).color((color * shade).extend(1.)));
            if i > 0 && j < sides {
                let b = (base + j) as u32;
                let a = b - (sides as u32 + 1);
                g.indices.extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
            }
        }
        last = pt;
    }
    // Reconstruct the normal of the fluted surface across the UV seam.
    let stride = sides + 1;
    for i in 0..=count {
        for j in 0..=sides {
            let k = first + i * stride;
            let d = g.vertices[first + (i + 1).min(count) * stride + j].p()
                - g.vertices[first + i.saturating_sub(1) * stride + j].p();
            let across = g.vertices[k + (j + 1) % sides].p() - g.vertices[k + (j + sides - 1) % sides].p();
            let v = &mut g.vertices[k + j];
            let n = Vec3::from_array(v.normal);
            if let Some(refined) = d.cross(across).try_normalize() {
                v.normal = n.lerp(refined, 0.8).normalize().to_array();
            }
        }
    }
    for branch in branches {
        grow_root(g, m, r, branch);
    }
}

fn buttress(g: &mut Geometry, m: &Litter, r: &mut Rng, p: Vec3, heading: f32, length: f32) {
    let root = Root {
        start: p - direction(heading) * (0.49 * length),
        heading,
        length,
        radius: r.range(0.037, 0.059) * length * m.width,
        color: color(r, Vec3::new(0.042, 0.018, 0.008), Vec3::new(0.115, 0.056, 0.022)),
        order: 0,
    };
    grow_root(g, m, r, root);
}

// Short rosettes rise out of a dark matted base. Spiral phyllotaxis keeps
// tips separated in silhouette even with a lower level of detail.
fn moss(g: &mut Geometry, m: &Litter, r: &mut Rng, p: Vec3, heading: f32, len: f32) {
    let ochre = r.unit().powi(3);
    let base = Vec3::new(0.011, 0.013, 0.002).lerp(Vec3::new(0.032, 0.024, 0.007), ochre);
    let leaf = Vec3::new(0.031, 0.085, 0.008).lerp(Vec3::new(0.116, 0.101, 0.018), ochre) * r.range(0.47, 1.12);
    let tip = leaf * Vec3::new(1.78, 1.5, 1.02);
    let lean = direction(heading) * r.range(0.13, 0.46) * m.curl;
    let height = len * r.range(0.61, 1.1);
    let core = height * 0.72;
    for j in 0..15 {
        let t = (j as f32 + 0.5) / 15.;
        let dir = direction(heading + j as f32 * 2.399_963 + r.range(-0.09, 0.09));
        let side = dir.cross(Vec3::Y);
        let root = p - Vec3::Y * (0.008 + 0.003 * m.curl);
        let rise = (t + 0.02).powf(0.75);
        let reach = len * r.range(0.51, 0.94) * (1. - rise * 0.81);
        let y = height * (0.31 + 0.73 * t);
        let start = g.vertices.len() as u32;
        let width = len * r.range(0.047, 0.109) * m.width;
        let twist = side * r.range(-0.22, 0.22);
        let color = r.range(0.67, 1.25);
        let upper = y + core * 0.18;
        // Two curved sections sharing a narrow base. Keep wind and light on
        // the upper blade, shadow the lower leaves inside the cushion.
        let mid = p + dir * reach * 0.21 + lean * y * 0.56 + Vec3::Y * y * 0.68;
        let rim =
            p + dir * reach * 0.58 + (lean + twist * 0.4) * y * 0.83 + Vec3::Y * upper * (0.94 - 0.09 * t);
        let end = p + dir * reach + (lean + twist) * y + Vec3::Y * (upper * (1.13 - (1. - t) * m.curl * 0.56));
        let n = (Vec3::Y * 0.83 - dir * 0.41).normalize();
        let mut point = |pos: Vec3, axis: Vec3, tint: Vec3, x: f32, y: f32| {
            g.vertices
                .push(Vertex::new(pos, axis.normalize(), Vec2::new(x, y)).color((tint * color).extend(1.)));
        };
        point(root, -dir, base, 0.5, 0.);
        for sign in [-1., 1.] {
            let z = side * sign;
            let u = sign * 0.5 + 0.5;
            point(mid + z * width, n + z * 0.42, leaf * 0.62, u, 0.42);
            point(rim + z * width * 0.73, n + z * 0.33 + dir * (0.61 - t), leaf, u, 0.75);
        }
        point(end, n + dir * (1. - t), tip, 0.5, 1.);
        let full = [0, 3, 1, 1, 3, 4, 1, 4, 2, 2, 4, 5];
        g.indices.extend(full.map(|v| start + v));
        if j % 2 == 0 {
            g.lods[0].extend([start, start + 3, start + 1, start + 1, start + 3, start + 5]);
        }
        if j % 4 == 0 && (g.lods[1].len() < 12 || len > m.length.x + 0.09 * (m.length.y - m.length.x)) {
            g.lods[1].extend([start, start + 4, start + 2]);
        }
    }
}

// +X follows gravity in the tangent plane. Each bracket wraps around the
// surface with a softly scalloped pale rim, a banded cap and a pore layer.
fn bracket(g: &mut Geometry, m: &Litter, r: &mut Rng, p: Vec3, heading: f32, len: f32) {
    let down = direction(heading);
    let side = down.cross(Vec3::Y);
    let phase = r.range(0., TAU);
    let width = len * m.width * r.range(0.76, 1.3);
    let rust = color(r, Vec3::new(0.104, 0.038, 0.009), Vec3::new(0.255, 0.123, 0.045));
    let cream = Vec3::new(0.60, 0.444, 0.236) * r.range(0.72, 1.);
    let rows = [
        (0.012, -0.048, rust * 0.24),
        (0.46, -0.123, rust * 0.69),
        (0.68, -0.1, rust * 1.33),
        (0.887, -0.051, rust * 0.76),
        (0.969, -0.026, cream),
        (1., 0., cream * 0.86),
        (0.951, 0.048, cream * 0.82),
        (0.47, 0.117, cream * 0.54),
        (0.01, 0.18, rust * 0.2),
    ];
    let start = g.vertices.len() as u32;
    let steps = 15;
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let a = (u - 0.5) * 3.32;
        let (s, c) = a.sin_cos();
        let scallop =
            1. + 0.047 * (a * 9. + phase).cos() + 0.057 * (a * 4. - phase).sin() + r.range(-0.029, 0.029);
        let wave = (0.065 * (a * 3. + phase).sin() + 0.025 * (a * 11. + phase).sin()) * m.curl;
        for (j, &(radius, y, col)) in rows.iter().enumerate() {
            let reach = radius * scallop;
            let pos = p
                + side * (s * width * reach)
                + Vec3::Y * (len * (c * reach - 0.115))
                + down * (len * (y + wave * reach + 0.065 * s * s));
            let out = Vec3::Y * c + side * s;
            let n = match j {
                0..=2 => -down - out * 0.05,
                3 => -down + out * 0.3,
                4 => -down + out,
                5 => out,
                6 => down + out * 0.7,
                _ => down + out * 0.21,
            };
            g.vertices.push(Vertex::new(pos, n.normalize(), Vec2::new(u, reach)).color(col.extend(1.)));
            if i > 0 && j > 0 {
                let b = start + i * rows.len() as u32 + j as u32;
                let a = b - rows.len() as u32;
                g.indices.extend([a - 1, b - 1, b, a - 1, b, a]);
            }
        }
    }
}

pub fn ground_cover(m: &Litter, variant: u32) -> Geometry {
    let mut g = Geometry::default();
    let mut r = Rng(m.seed.wrapping_add(variant.wrapping_mul(1374521)));
    let create = match m.kind {
        Debris::Needles => needle,
        Debris::Twigs | Debris::Roots => woody,
        Debris::Gravel => stone,
        Debris::Leaves => leaf,
        Debris::Cones => cone,
        Debris::Buttress => buttress,
        Debris::Moss => moss,
        Debris::Brackets => bracket,
    };
    // The longest elements form a persistent skeleton at all distances.
    let main = match m.kind {
        Debris::Buttress => {
            if r.unit() < 0.5 {
                0.
            } else {
                PI
            }
        }
        Debris::Brackets => 0.,
        _ => r.range(0., TAU),
    };
    let count = ((m.pieces as f32 * r.range(0.64, 1.)).round() as u32).max(1);
    for i in 0..count {
        let u = (i as f32 + r.unit()) / count as f32;
        let distance = r.unit().powf(0.71) * m.radius;
        let offset = r.circle() * distance;
        let point = Vec3::new(offset.x, 0., offset.y);
        let angle = main + r.range(-PI, PI) * (1. - m.alignment);
        let len = m.length.x + (m.length.y - m.length.x) * (1. - u).powf(1.75);
        let start = g.indices.len();
        create(&mut g, m, &mut r, point, angle, len);
        if matches!(m.kind, Debris::Buttress | Debris::Moss) {
            continue;
        }
        if i * 2 < count {
            g.lods[0].extend_from_slice(&g.indices[start..]);
        }
        if i * 5 < count {
            g.lods[1].extend_from_slice(&g.indices[start..]);
        }
    }
    tint(&mut g, 0, m.tint);
    g.finish(false);
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ground_cover_has_stable_geometry_and_lods() {
        for &kind in Debris::ALL {
            let model = Litter::preset(kind);
            model.validate().unwrap();
            let a = ground_cover(&model, 0);
            let b = ground_cover(&model, 0);
            assert_eq!(
                bytemuck::cast_slice::<Vertex, u8>(&a.vertices),
                bytemuck::cast_slice::<Vertex, u8>(&b.vertices)
            );
            assert!(a.vertices.iter().all(|v| v.p().is_finite() && Vec3::from_array(v.normal).is_normalized()));
            assert!(
                !a.lods[1].is_empty()
                    && a.lods[1].len() <= a.lods[0].len()
                    && a.lods[0].len() <= a.indices.len()
            );
            assert!(a.indices.iter().all(|i| (*i as usize) < a.vertices.len()));
        }
    }
}
