//! Gravel shapes from intersecting fracture planes. A shared vertex at each
//! three-plane corner keeps seams closed under drape and compression. Work
//! in a unit cell first so the solve is independent of the stone's span.
use super::*;
use glam::DVec3;

struct Plane {
    n: DVec3,
    depth: f64,
}

struct Corner {
    pos: Vec3,
    smooth: Vec3,
    faces: [usize; 3],
}

fn corners(planes: &[Plane]) -> Vec<Corner> {
    let mut points = Vec::with_capacity(planes.len() * 2);
    for (i, a) in planes.iter().enumerate() {
        for (j, b) in planes[..i].iter().enumerate() {
            let axis = a.n.cross(b.n);
            for (k, c) in planes[..j].iter().enumerate() {
                let det = axis.dot(c.n);
                if det.abs() < 1e-9 {
                    continue;
                }
                let p = (b.n.cross(c.n) * a.depth + c.n.cross(a.n) * b.depth + axis * c.depth) / det;
                if planes.iter().all(|plane| plane.n.dot(p) <= plane.depth + 1e-9) {
                    points.push(Corner {
                        pos: p.as_vec3(),
                        smooth: (a.n + b.n + c.n).normalize().as_vec3(),
                        faces: [i, j, k],
                    });
                }
            }
        }
    }
    points
}

fn fracture(r: &mut Rng, large: bool, round: f32) -> Vec<Plane> {
    let mut planes = Vec::with_capacity(if large { 23 } else { 10 });
    // The uneven upper bedding plane and its shallow break give split
    // flakes a broad reflective face. The underside stays below the rim.
    let skew = r.range(-0.34, 0.34);
    let top = Vec3::new(skew, 1., r.range(-0.29, 0.29)).normalize();
    planes.push(Plane { n: top.as_dvec3(), depth: r.range(0.68, 0.96) as f64 });
    planes.push(Plane { n: -DVec3::Y, depth: 0.54 + 0.21 * round as f64 });
    let sides = if large { 6 } else { 5 };
    let start = r.range(0., TAU);
    for j in 0..sides {
        let phi = start + (j as f32 + r.range(-0.245, 0.245)) * TAU / sides as f32;
        let slope = r.range(-0.33, 0.11);
        let n = (direction(phi) + Vec3::Y * slope).normalize();
        planes.push(Plane { n: n.as_dvec3(), depth: r.range(0.62, 0.95) as f64 });
    }
    let chips = if large { 6 } else { 3 };
    for j in 0..chips {
        let phi = start + (j as f32 + r.range(-0.17, 0.41)) * TAU / chips as f32;
        let rise = r.range(0.47, 1.43);
        let n = (direction(phi) + Vec3::Y * rise).normalize();
        // Rounding cuts farther across the shoulders, eroding the flat cap.
        let depth = r.range(0.74, 1.10) - 0.157 * round;
        planes.push(Plane { n: n.as_dvec3(), depth: depth as f64 });
    }
    if large {
        // A second family of oblique cuts breaks the corners at the
        // lower edge. A worn river stone loses more of the corner than
        // a freshly deposited flake. The stream for the bands is stable.
        let mut cut = Rng(r.0 ^ 0x98c47ea2);
        for j in 0..sides {
            let phi = start + (j as f32 + cut.range(0.26, 0.78)) * TAU / sides as f32;
            let n = (direction(phi) - Vec3::Y * cut.range(0.27, 0.94)).normalize();
            let depth = cut.range(0.834, 1.017) - 0.19 * round;
            planes.push(Plane { n: n.as_dvec3(), depth: depth as f64 });
        }
        for j in 0..3 {
            let phi = start + (j as f32 + cut.range(-0.26, 0.19)) * TAU / 3.;
            let n = (direction(phi) + top * cut.range(1.7, 2.57)).normalize();
            let depth = cut.range(0.84, 1.024) - 0.13 * round;
            planes.push(Plane { n: n.as_dvec3(), depth: depth as f64 });
        }
    }
    planes
}

fn palette(r: &mut Rng, iron: f32) -> Vec3 {
    let salt = r.unit();
    let hue = if salt < 0.115 {
        color(r, Vec3::new(0.145, 0.124, 0.093), Vec3::new(0.39, 0.331, 0.235))
    } else {
        color(r, Vec3::new(0.039, 0.034, 0.029), Vec3::new(0.24, 0.234, 0.231))
    };
    let oxide = color(r, Vec3::new(0.053, 0.016, 0.006), Vec3::new(0.29, 0.115, 0.047));
    hue.lerp(oxide, (iron + r.range(-0.22, 0.24)).clamp(0., 1.))
}

pub(super) fn stone(g: &mut Geometry, m: &Litter, seed: &mut Rng, p: Vec3, angle: f32, length: f32) {
    // Material changes must not move the neighboring stones.
    seed.unit();
    let r = &mut Rng(seed.0 ^ 0x524a3f77);
    let settings = &m.pebble;
    let f = direction(angle);
    let across = f.cross(Vec3::Y);
    let width = length * r.range(0.39, 0.98) * m.width;
    let round = (settings.rounding + r.range(-0.15, 0.15)).clamp(0., 1.);
    let height = width * settings.thickness * r.range(0.67, 1.27);
    let color = palette(r, settings.iron);
    let size = Vec3::new(length, height, width) * 0.55;
    let orient = |d: Vec3| f * d.x + Vec3::Y * d.y + across * d.z;
    let shade = |n: Vec3| orient(n / size).normalize();
    let planes = fracture(r, length > 0.016, round);
    let points = corners(&planes);
    let offset = g.vertices.len() as u32;
    let top = planes[0].n.as_vec3();
    let phase = r.unit();
    let bands = top + Vec3::new(r.range(-0.22, 0.24), 0., r.range(-0.27, 0.27));
    for v in &points {
        let relief = v.pos.y;
        let d = orient(v.pos * size);
        // Preserve the geological layers across the chipped faces. The
        // second UV coordinate follows a slanted bedding plane.
        let uv = Vec2::new(v.pos.x * 0.4 + 0.5, phase + v.pos.dot(bands) * 0.44);
        let tint = color * r.range(0.78, 1.21) * (0.53 + 0.65 * smooth(-0.15, 0.93, relief));
        let n = shade(v.smooth.lerp(v.pos.normalize(), 0.71 * round));
        g.vertices.push(Vertex::new(p + d, n, uv).color(tint.extend(1.)));
    }
    let mut face = Vec::with_capacity(12);
    for (i, plane) in planes.iter().enumerate() {
        face.clear();
        let n = plane.n.as_vec3();
        let mut center = Vec3::ZERO;
        for (j, v) in points.iter().enumerate() {
            if v.faces.contains(&i) {
                face.push(j);
                center += v.pos;
            }
        }
        if face.len() < 3 {
            continue;
        }
        center /= face.len() as f32;
        let a = n.any_orthonormal_vector();
        let b = n.cross(a);
        let heading = |j: usize| {
            let d = points[j].pos - center;
            d.dot(b).atan2(d.dot(a))
        };
        face.sort_unstable_by(|&j, &k| heading(j).total_cmp(&heading(k)));
        // Split the hard edge on the cap and fresh fractures only. Round
        // fragments keep a single vertex and smoothly eroded normals.
        let split = round < 0.88 && (i == 0 || (n.y > 0.3 && round < 0.43));
        let mut previous = [0; 2];
        for (k, &j) in face.iter().enumerate() {
            let id = offset + j as u32;
            let next = if split {
                let mut v = g.vertices[id as usize];
                let weight = (round / 0.88).powi(2);
                v.normal = shade(n).lerp(Vec3::from(v.normal), weight).normalize().into();
                let index = g.vertices.len() as u32;
                g.vertices.push(v);
                index
            } else {
                id
            };
            if k == 0 {
                previous[0] = next;
            }
            if k >= 2 {
                g.indices.extend([previous[0], previous[1], next]);
            }
            previous[1] = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn cuts_form_closed_outward_hulls_at_both_scales() {
        let mut m = Litter::preset(Debris::Gravel);
        for seed in 0..240 {
            let mut g = Geometry::default();
            let mut rng = Rng(seed);
            m.pebble.rounding = (seed % 3) as f32 * 0.5;
            m.pebble.thickness = [0.07, 0.4, 1.45][seed as usize % 3];
            let length = if seed % 2 == 0 { 0.006 } else { 0.033 };
            stone(&mut g, &m, &mut rng, Vec3::ZERO, 1.741, length);
            assert!(g.indices.len() >= 12);
            // Weld the deliberately split cap for incidence checks.
            let mut edges = HashMap::new();
            for tri in g.indices.as_chunks::<3>().0 {
                let ps = tri.map(|i| g.vertices[i as usize].p());
                let [a, b, c] = ps;
                assert!((b - a).cross(c - a).dot(a) > 0., "inverted triangle for seed {seed}");
                for j in 0..3 {
                    let pair =
                        (ps[j].to_array().map(f32::to_bits), ps[(j + 1) % 3].to_array().map(f32::to_bits));
                    assert!(edges.insert(pair, ()).is_none());
                }
            }
            assert!(edges.keys().all(|&(a, b)| edges.contains_key(&(b, a))));
        }
    }
    #[test]
    fn pigment_keeps_layout_and_old_recipes_load() {
        let mut m: Litter = serde_json::from_str(r#"{"kind":"Gravel","pieces":6}"#).unwrap();
        assert_eq!(m.pebble, crate::scene::Pebble::default());
        let a = ground_cover(&m, 2);
        m.pebble.iron = 0.97;
        let b = ground_cover(&m, 2);
        assert_eq!(a.indices, b.indices);
        assert!(a.vertices.iter().zip(&b.vertices).all(|(x, y)| x.position == y.position));
        assert!(a.vertices.iter().zip(&b.vertices).any(|(x, y)| x.color != y.color));
        m.pebble.thickness = 0.;
        assert!(m.validate().is_err());
        m.pebble.thickness = 0.1;
        m.pebble.rounding = f32::NAN;
        assert!(m.validate().is_err());
    }
}
