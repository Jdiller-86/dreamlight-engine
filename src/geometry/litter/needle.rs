//! Conifer litter. Near blades have a rolled ridge. Distant versions
//! reconnect existing edges and keep each attachment point and tip.
use super::*;

const STEPS: u32 = 6;
const WIDTH: u32 = 3;

fn strip(index: &mut Vec<u32>, base: u32, step: u32, across: u32) {
    for j in (0..STEPS).step_by(step as usize) {
        for k in (0..WIDTH - 1).step_by(across as usize) {
            let a = base + j * WIDTH + k;
            let b = a + across;
            let c = a + WIDTH * step;
            let d = c + across;
            index.extend([a, b, c, c, b, d]);
        }
    }
}

pub(super) fn blades(g: &mut Geometry, m: &Litter, seed: &mut Rng, p: Vec3, heading: f32, length: f32) {
    // Isolate the stream for each sheath. Increasing the fraction of pairs
    // adds siblings without reshuffling the rest of the drift.
    seed.unit();
    let mut r = Rng(seed.0 ^ 0x8976b12f);
    let n = &m.needle;
    let pair = r.unit() < n.pairs;
    let opening = r.range(0.117, 0.594);
    let root = p - direction(heading) * length * 0.5;
    let width = r.range(0.00037, 0.00092) * m.width;
    let tint = color(&mut r, Vec3::new(0.057, 0.032, 0.013), Vec3::new(0.294, 0.165, 0.068));
    let color = tint.lerp(tint * Vec3::new(0.48, 1.09, 0.46), (1. - n.dryness) * r.range(0.54, 1.));
    let start = g.vertices.len();
    let mut low = f32::INFINITY;
    for sibling in 0..=u32::from(pair) {
        let len = if sibling == 0 { length } else { length * r.range(0.684, 1.145) };
        let axis = if pair { heading + opening * (sibling as f32 - 0.5) } else { heading };
        let f = direction(axis);
        let side = f.cross(Vec3::Y);
        let w = width * r.range(0.74, 1.1);
        let hue = color * Vec3::new(1., r.range(0.69, 1.), r.range(0.58, 1.01));
        let curl = r.range(-0.104, 0.112) * m.curl;
        let kink = r.range(-0.014, 0.014) * m.curl;
        let arc = r.range(-0.038, 0.061) * m.curl;
        let tip = r.range(-0.023, 0.018) * m.curl;
        let twist = r.range(-1.61, 1.97) * n.twist;
        let initial = r.range(-0.96, 0.96);
        let first = g.vertices.len() as u32;
        for j in 0..=STEPS {
            let u = j as f32 / STEPS as f32;
            let (s, c) = (u * PI).sin_cos();
            let (bend, slope) = (u * TAU).sin_cos();
            let dy = arc * s + tip * u;
            let dx = curl * s + kink * bend;
            let point = root + (f * u + side * dx + Vec3::Y * dy) * len;
            let dxdu = curl * PI * c + kink * TAU * slope;
            let tangent = (f + side * dxdu + Vec3::Y * (PI * c * arc + tip)).normalize();
            let across = (side - f * dxdu).normalize();
            let lift = across.cross(tangent);
            let (sr, cr) = (initial + twist * u).sin_cos();
            let cross = across * cr + lift * sr;
            let up = lift * cr - across * sr;
            let span = w * (0.681 + 0.342 * s) * (1. - smooth(0.687, 1., u) * 0.941);
            let stain = 0.66 + 0.49 * smooth(0., 0.37, u) - 0.19 * u;
            for k in 0..WIDTH {
                let sign = k as f32 - 1.;
                let rim = sign.abs();
                let position = point + span * (sign * cross + 0.31 * (1. - rim) * up);
                let normal = (up + cross * (0.53 * sign)).normalize();
                let uv = Vec2::new((sign + 1.) * 0.5, u);
                low = low.min(position.y);
                g.vertices.push(
                    Vertex::new(position, normal, uv).color((hue * stain * (1.11 - 0.21 * rim)).extend(1.)),
                );
            }
        }
        strip(&mut g.indices, first, 1, 1);
        strip(&mut g.lods[0], first, 2, 2);
        if sibling == 0 {
            strip(&mut g.lods[1], first, 3, 2);
        }
    }
    // Keep the whole pair together. Each curved span rests
    // on its lowest edge before draping.
    for v in &mut g.vertices[start..] {
        v.position[1] += p.y - low;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rolled_needles_touch_the_soil_and_keep_their_tips() {
        let mut m = Litter::default();
        let p = Vec3::new(0.17, 0.42, -0.07);
        for i in 0..72u32 {
            m.needle.pairs = (i % 2) as f32;
            m.curl = 3. * (i % 5) as f32 / 4.;
            let mut g = Geometry::default();
            blades(&mut g, &m, &mut Rng(357 * i), p, 0.54, 0.074);
            let low = g.vertices.iter().map(|v| v.p().y).fold(f32::INFINITY, f32::min);
            assert!((low - p.y).abs() < 1e-6);
            assert!(g.vertices.iter().all(|v| Vec3::from(v.normal).is_normalized()));
            for lod in &g.lods {
                assert!(lod.len() * 3 < g.indices.len());
                assert!(lod.contains(&0) && lod.contains(&(WIDTH * (STEPS + 1) - 1)));
            }
            if i % 2 != 0 {
                let second = (WIDTH * (STEPS + 1)) as usize;
                assert!(g.vertices[0].p().distance(g.vertices[second].p()) < 0.0019);
            }
        }
    }
}
