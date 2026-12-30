//! Folded fronds share their basal attachment in every index buffer.
use super::{
    sweep::{Knot, wind},
    *,
};
pub(super) fn spray(leaf: &mut Geometry, r: &mut Rng, stem: Knot, along: Vec3, size: f32, color: Vec3) {
    let index = (r.unit() * 4.) as u32;
    // Centres and lengths of the individual stems, measured on the fir atlas.
    // Put the base of the scanned stem exactly on its supporting branch.
    let (base, tip, left, right) = match index {
        0 => (Vec2::new(0.305, 0.311), Vec2::new(0.292, 0.033), 0.178, 0.438),
        1 => (Vec2::new(0.809, 0.368), Vec2::new(0.831, 0.031), 0.649, 0.957),
        2 => (Vec2::new(0.481, 0.773), Vec2::new(0.496, 0.395), 0.306, 0.65),
        _ => (Vec2::new(0.79, 0.831), Vec2::new(0.819, 0.447), 0.624, 0.965),
    };
    let dir = along.normalize_or(Vec3::Z);
    let wide = dir.cross(Vec3::Y).normalize_or(Vec3::X);
    let twist = r.range(-1.12, 1.12);
    let side = wide * twist.cos() + dir.cross(wide) * twist.sin();
    let up = side.cross(dir).normalize_or(Vec3::Y);
    let span = size * (right - left) / (base.y - tip.y) * r.range(0.85, 1.04);
    let kink = r.range(-0.14, 0.15);
    let arch = r.range(0.015, 0.126);
    let fall = r.range(0.034, 0.29);
    let roll = kink * 3.1;
    let start = leaf.vertices.len() as u32;
    for j in 0..3 {
        let t = j as f32 * 0.5;
        let axis =
            stem.p + size * (dir * t + side * kink * t * t + Vec3::Y * (arch * (t * PI).sin() - fall * t * t));
        let mid = base.lerp(tip, t);
        let freedom = stem.flexibility + (1. - stem.flexibility) * t;
        for i in 0..3 {
            let d = i as f32 - 1.;
            // Cut the corners so a needle never samples the next stem.
            let (l, h) = match (index, j) {
                (0, 0) => (0.242, 0.37),
                (1, 0) => (0.74, 0.887),
                (2, 2) => (0.455, 0.545),
                (2, 0) => (0.38, 0.554),
                (3, 0) => (0.72, 0.86),
                (3, 2) => (0.682, 0.944),
                _ => (left, right),
            };
            let uv = Vec2::new([l, mid.x, h][i], mid.y);
            let delta = (uv.x - mid.x) / (right - left);
            let edge = side * delta - up * (delta.abs() * 0.31 + delta * t * roll);
            let position = axis + edge * span;
            let n =
                (up + Vec3::Y * 0.66 + side * (d * 0.48 + roll * t) + dir * (0.26 * t)).normalize_or(Vec3::Y);
            let tint = color * (0.65 + 0.4 * t + 0.045 * d);
            leaf.vertices.push(Vertex::new(position, n, uv).color(tint.extend(wind(freedom))));
        }
    }
    let corners =
        |a: u32, b: u32, c: u32, d: u32| [start + a, start + b, start + c, start + c, start + b, start + d];
    for a in [0, 1, 3, 4] {
        leaf.indices.extend_from_slice(&corners(a, a + 1, a + 3, a + 4));
    }
    // Preserve the exact anchor at vertex 1, even on the two-triangle
    // distant spray. Its sides span the two furthest points on the frond.
    leaf.lods[0].extend([1, 5, 3, 3, 5, 6, 6, 5, 8].map(|i| start + i));
    leaf.lods[1].extend([1, 5, 3, 3, 5, 7].map(|i| start + i));
}
