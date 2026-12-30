//! Continuous branch sweeps with nested angular and longitudinal detail.
//! A small section of the shoot can never vanish on its own. At each
//! distance use fewer complete rings down the same centreline.
use super::*;
#[derive(Clone, Copy)]
pub(super) struct Knot {
    pub p: Vec3,
    pub radius: f32,
    pub flexibility: f32,
    pub joint: bool,
}
impl Knot {
    pub(super) fn new(p: Vec3, radius: f32, flexibility: f32) -> Self {
        Self { p, radius, flexibility, joint: false }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Shoot {
    Limb,
    Branch,
    Twig,
    Carrier,
}
fn span(out: &mut Vec<u32>, first: u32, second: u32, sides: u32, inc: u32) {
    let mut i = 0;
    while i < sides {
        let (a, b) = (first + i, second + i);
        out.extend_from_slice(&[a, a + inc, b, b, a + inc, b + inc]);
        i += inc;
    }
}
// At subpixel widths two intersecting strips give a silhouette from
// every angle. The strips share the same opposing vertices, wind weights
// and attachment points as the complete cross section.
fn cross(out: &mut Vec<u32>, start: u32, end: u32, sides: u32) {
    for offset in 0..2 {
        let a = start + offset;
        let b = end + offset;
        let h = sides / 2;
        out.extend_from_slice(&[a, a + h, b, b, a + h, b + h]);
    }
}
pub(super) fn sweep(mesh: &mut Geometry, knots: &[Knot], kind: Shoot, tint: Vec3, offset: Vec2, broken: bool) {
    if knots.len() < 2 {
        return;
    }
    let snapped = broken && knots.last().unwrap().radius > 0.018;
    let sides = match kind {
        Shoot::Limb if snapped => 12,
        Shoot::Limb => 6,
        Shoot::Carrier | Shoot::Branch => 4,
        Shoot::Twig => 3,
    };
    let stride = sides + 1;
    let count = knots.len() as u32;
    let begin = mesh.vertices.len() as u32;
    let axis = (knots[1].p - knots[0].p).normalize_or(Vec3::X);
    let mut right = axis.any_orthonormal_vector();
    let mut dist = 0.;
    let mut previous = [begin; 2];
    for (i, knot) in knots.iter().enumerate() {
        let a = knots[i.saturating_sub(1)];
        let b = knots[(i + 1).min(knots.len() - 1)];
        let dir = (b.p - a.p).normalize_or(axis);
        right = (right - dir * dir.dot(right)).try_normalize().unwrap_or_else(|| dir.any_orthonormal_vector());
        let binormal = dir.cross(right);
        dist += a.p.distance(knot.p);
        let taper = ((a.radius - b.radius) / a.p.distance(b.p).max(0.001)).clamp(-0.45, 0.45);
        let height = dist * 1.35;
        let t = i as f32 / (count - 1) as f32;
        let color = (tint * (0.72 + 0.36 * smooth(0., 0.42, t))).extend(wind(knot.flexibility));
        for s in 0..=sides {
            let u = s as f32 / sides as f32;
            let (sn, cs) = (u * TAU).sin_cos();
            let radial = right * cs + binormal * sn;
            let n = (radial + dir * taper).normalize_or(radial);
            // Follow the split grain rather than ending every snapped limb
            // on a plane. The cap below reuses this exact torn perimeter.
            let end = snapped && i + 1 == knots.len();
            let tear = if end {
                let phase = offset.x * TAU;
                (3. * sn + phase).sin() * 0.23 + (cs * 6.8 - sn * 3.77 + phase).cos() * 0.39
            } else {
                0.
            };
            let p = knot.p + (radial + dir * tear) * knot.radius;
            let uv = offset + Vec2::new(u * (knots[0].radius * 6.4).clamp(0.041, 1.), -height);
            mesh.vertices.push(Vertex::new(p, n, uv).color(color));
        }
        if i == 0 {
            continue;
        }
        let start = begin + i as u32 * stride;
        span(&mut mesh.indices, start - stride, start, sides, 1);
        let tip = i + 1 == knots.len();
        let joint = knot.joint && matches!(kind, Shoot::Limb | Shoot::Carrier);
        if !matches!(kind, Shoot::Twig) && (tip || joint || i % 3 == 0) {
            if sides == 6 {
                span(&mut mesh.lods[0], previous[0], start, sides, 2);
            } else {
                cross(&mut mesh.lods[0], previous[0], start, sides);
            }
            previous[0] = start;
        }
        if matches!(kind, Shoot::Limb | Shoot::Carrier) && (tip || joint || i % 5 == 0) {
            cross(&mut mesh.lods[1], previous[1], start, sides);
            previous[1] = start;
        }
        if tip && snapped {
            let cap = mesh.vertices.len() as u32;
            let weathered = Vec3::new(1.38, 1.28, 1.13) * tint;
            for j in 0..sides {
                let p = mesh.vertices[(start + j) as usize].p();
                let delta = p - knot.p;
                let radial = Vec2::new(delta.dot(right), delta.dot(binormal));
                let age = 0.73 + 0.44 * delta.dot(dir) / knot.radius;
                mesh.vertices
                    .push(Vertex::new(p, dir, offset + radial * 1.8).color((weathered * age).extend(color.w)));
                let next = cap + (j + 1) % sides;
                mesh.indices.extend([cap + sides, cap + j, next]);
            }
            mesh.vertices.push(
                Vertex::new(knot.p - dir * knot.radius * 0.22, dir, offset)
                    .color((weathered * 0.34).extend(color.w)),
            );
        } else if tip && broken {
            for j in 1..sides - 1 {
                mesh.indices.extend_from_slice(&[start, start + j, start + j + 1]);
            }
        }
    }
}
// Negative alpha marks a procedural wind weight. The vertex shader
// restores opacity before sending the color to the material.
pub(super) fn wind(weight: f32) -> f32 {
    -1. - weight.clamp(0., 1.)
}
