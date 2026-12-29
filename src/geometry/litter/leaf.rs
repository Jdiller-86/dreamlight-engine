//! A curled lamina with a shared spine. Coarse meshes reconnect the same
//! vertices, so stems, tips and creases stay in place at a distance.
use super::*;
use crate::scene::LeafShape;

const STEPS: u32 = 24;
const COLUMNS: u32 = 7;

fn stitch(out: &mut Vec<u32>, start: u32, step: u32, columns: &[u32]) {
    for j in (0..STEPS).step_by(step as usize) {
        for pair in columns.windows(2) {
            let a = start + j * COLUMNS + pair[0];
            let b = start + j * COLUMNS + pair[1];
            let c = a + COLUMNS * step;
            let d = b + COLUMNS * step;
            out.extend_from_slice(&[a, b, c, c, b, d]);
        }
    }
}

pub(super) fn blade(g: &mut Geometry, m: &Litter, seed: &mut Rng, p: Vec3, heading: f32, len: f32) {
    // Keep the shape stream independent from the layout of the next leaf.
    seed.unit();
    let mut r = Rng(seed.0 ^ 0xadb4bd6b);
    let f = direction(heading);
    let side = f.cross(Vec3::Y);
    let kind = if m.blade.shape == LeafShape::Mixed {
        match r.unit() {
            x if x < 0.48 => LeafShape::Ovate,
            x if x < 0.79 => LeafShape::Heart,
            _ => LeafShape::Lance,
        }
    } else {
        m.blade.shape
    };
    let (radius, exponent, point, lobes) = match kind {
        LeafShape::Lance => (0.181, 0.76, 0.043, 0.),
        LeafShape::Heart => (0.37, 0.44, 0.23, 0.112),
        _ => (0.30, 0.59, 0.116, 0.015),
    };
    let width = radius * m.width * r.range(0.81, 1.09);
    let bend = m.curl * r.range(-0.084, 0.084);
    let tip = m.curl * r.range(-0.034, 0.156);
    let twist = m.curl * r.range(-0.31, 0.33);
    let curl = m.curl * r.range(-0.14, 0.47);
    let roll = m.curl * r.range(-0.15, 0.15);
    let arch = m.curl * r.range(-0.087, 0.058);
    let shrink = r.range(0.75, 1.23);
    let phase = r.range(0., TAU);
    let decay = m.blade.weathering * r.range(0.5, 1.46);
    let wine = Vec3::new(0.175, 0.044, 0.008);
    let palette = match (r.unit() * 6.) as u32 {
        0 => Vec3::new(0.199, 0.183, 0.041),
        1 => Vec3::new(0.315, 0.181, 0.046),
        2 => Vec3::new(0.227, 0.124, 0.038),
        _ => Vec3::new(0.060, 0.021, 0.009),
    };
    let base = color(&mut r, palette, wine) * (1.08 - 0.25 * decay);
    let bite = [r.range(0.11, 0.87), r.range(0.17, 0.88)];
    let width_loss = [r.range(0., 0.76), r.range(0., 0.7)];
    let skew = r.range(-0.117, 0.13);
    let start = g.vertices.len() as u32;
    let mut ground = f32::INFINITY;
    for row in 0..=STEPS {
        let t = row as f32 / STEPS as f32;
        let envelope = (PI * t).sin().max(0.);
        let end = smooth(0.66, 1., t);
        let radius = width * (0.004 + envelope.powf(exponent) * (1.22 - 0.46 * t) * (1. - end * point * 2.8));
        let axis = bend * envelope + 0.017 * end * (phase + t * 6.).cos();
        let height = arch * envelope + tip * end + 0.006 * envelope * (11. * t + phase).sin();
        for k in [-1., -0.77, -0.38, 0., 0.38, 0.77, 1.] {
            let half = usize::from(k > 0.);
            let s: f32 = k;
            let a = s.abs();
            let wave = phase + 2.31 * s.signum() + t * 17.;
            let tears = (1. - smooth(0.007, 0.062, (t - bite[half]).abs())) * decay * width_loss[half];
            let saw = if row.is_multiple_of(2) { -0.061 } else { 0.041 };
            let tooth = (saw + r.range(-0.027, 0.021)) * m.blade.teeth;
            let edge = radius * (1. + skew * s + 0.036 * wave.sin());
            // Contract a whole cross section at a split to keep the edge
            // ordered even in weathered material.
            let half_width = edge * (1. - tears).max(0.16) * (1. + a.powi(5) * tooth);
            let lateral = half_width * s;
            let lobe = lobes * (1. - smooth(0.02, 0.33, t));
            let x = t - 0.5 + a * (edge * (0.17 + 0.11 * t) - lobe * envelope.powf(0.42));
            let wrinkle = 0.053 * m.curl * ((phase + t * TAU * 9.5 - 1.4 * a).cos() + 0.62 * wave.cos());
            let fold = (curl + wave.sin() * roll) * a.powf(1.42) + twist * s * (t - 0.39);
            let y = height + edge * (fold + wrinkle * a + 0.026 * (1. - a).powi(6));
            let pos = p + len * (f * x + side * (axis + lateral) + Vec3::Y * y);
            ground = ground.min(pos.y);
            let age = decay * smooth(0.48, 1., a) * (0.61 + 0.18 * wave.cos()) + 0.27 * tears;
            let pigment = base.lerp(Vec3::new(0.037, 0.012, 0.006), age.min(0.9));
            let light = r.range(0.91, 1.12) * (1. - 0.22 * a + 0.086 * wave.cos() * shrink);
            let uv = Vec2::new(s * 0.5 + 0.5, t);
            g.vertices.push(Vertex::new(pos, Vec3::ZERO, uv).color((pigment * light).extend(1.)));
        }
    }
    // Rest the lowest point against the support. A stem joins the actual
    // base of the rib even if a folded blade has lifted it into the air.
    for v in &mut g.vertices[start as usize..] {
        v.position[1] += p.y - ground;
    }
    stitch(&mut g.indices, start, 1, &[0, 1, 2, 3, 4, 5, 6]);
    stitch(&mut g.lods[0], start, 3, &[0, 2, 3, 4, 6]);
    stitch(&mut g.lods[1], start, 6, &[0, 3, 6]);
    let root = g.vertices[start as usize + 3].p();
    let mut stem = root - f * (len * r.range(0.107, 0.283)) + side * len * r.range(-0.042, 0.042);
    stem.y = p.y + len * 0.004;
    let at = g.vertices.len();
    g.tube(stem, root, len * 0.0041, len * 0.0073, 4, 1.);
    tint(g, at, base * 0.64);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blades_rest_on_their_lowest_points_at_all_settings() {
        for &shape in LeafShape::ALL {
            let mut m = Litter::preset(Debris::Leaves);
            m.blade.shape = shape;
            m.blade.weathering = 1.;
            m.blade.teeth = 1.;
            for stretch in [0.05, 1., 6.] {
                m.width = stretch;
                for i in 0..32 {
                    m.curl = i as f32 * 3. / 31.;
                    let mut g = Geometry::default();
                    let p = Vec3::new(0., 0.2, 0.);
                    blade(&mut g, &m, &mut Rng(479 * i), p, 0., 0.13);
                    let grid = &g.vertices[..(COLUMNS * (STEPS + 1)) as usize];
                    let min = grid.iter().map(|v| v.p().y).fold(f32::INFINITY, f32::min);
                    assert!((min - p.y).abs() < 1e-6);
                    for row in grid.as_chunks::<{ COLUMNS as usize }>().0 {
                        assert!(row.windows(2).all(|ab| ab[1].p().z > ab[0].p().z));
                    }
                    for lod in &g.lods {
                        assert!(lod.contains(&3) && lod.contains(&(COLUMNS * STEPS + 3)));
                        assert!(lod.len() * 4 < g.indices.len());
                    }
                }
            }
        }
    }
}
