//! Indexed meshes, generated primitives, tangent space and geometric levels of detail.
use crate::terrain::{Field, Rng};
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3, Vec4};
use std::f32::consts::{PI, TAU};

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}
impl Vertex {
    pub fn new(p: Vec3, n: Vec3, uv: Vec2) -> Self {
        Self {
            position: p.into(),
            normal: n.into(),
            uv: uv.into(),
            tangent: [0.; 4],
            color: [1.; 4],
            joints: [0; 4],
            weights: [0.; 4],
        }
    }
    pub fn color(mut self, c: Vec4) -> Self {
        self.color = c.into();
        self
    }
    pub fn p(self) -> Vec3 {
        self.position.into()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}
impl Default for Bounds {
    fn default() -> Self {
        Self { min: Vec3::splat(f32::INFINITY), max: Vec3::splat(f32::NEG_INFINITY) }
    }
}
impl Bounds {
    pub fn add(&mut self, p: Vec3) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }
    pub fn center(self) -> Vec3 {
        (self.max + self.min) * 0.5
    }
    pub fn radius(self) -> f32 {
        self.max.distance(self.min) * 0.5
    }
    pub fn half(self) -> Vec3 {
        (self.max - self.min) * 0.5
    }
    pub fn transform(self, m: glam::Mat4) -> Self {
        let p = m.transform_point3(self.center());
        let h = glam::Mat3::from_mat4(m).abs() * self.half();
        Self { min: p - h, max: p + h }
    }
}

#[derive(Clone, Default, Debug)]
pub struct Geometry {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub lods: [Vec<u32>; 2],
}
impl Geometry {
    pub fn bounds(&self) -> Bounds {
        let mut b = Bounds::default();
        for v in &self.vertices {
            b.add(v.p());
        }
        b
    }
    pub fn build_tangents(&mut self) {
        let mut tn = vec![(Vec3::ZERO, Vec3::ZERO, Vec3::ZERO); self.vertices.len()];
        for tri in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| self.vertices[i as usize]);
            let ab = b.p() - a.p();
            let ac = c.p() - a.p();
            let du = Vec2::from(b.uv) - Vec2::from(a.uv);
            let dv = Vec2::from(c.uv) - Vec2::from(a.uv);
            let det = du.perp_dot(dv);
            let inv = if det.abs() > 0.0000001 { det.recip() } else { 0. };
            let s = (ab * dv.y - ac * du.y) * inv;
            let t = (ac * du.x - ab * dv.x) * inv;
            for i in tri {
                let e = &mut tn[*i as usize];
                e.0 += s;
                e.1 += t;
                e.2 += ab.cross(ac);
            }
        }
        for (v, (s, t, n)) in self.vertices.iter_mut().zip(tn) {
            let n = Vec3::from(v.normal).try_normalize().or_else(|| n.try_normalize()).unwrap_or(Vec3::Y);
            v.normal = n.into();
            if v.tangent[3] != 0. {
                continue;
            }
            let u = (s - n * n.dot(s)).try_normalize().unwrap_or_else(|| n.any_orthonormal_vector());
            let w = if n.cross(u).dot(t) < 0. { -1. } else { 1. };
            v.tangent = u.extend(w).into();
        }
    }
    pub fn finish(&mut self, lock_edges: bool) {
        self.build_tangents();
        let count = self.vertices.len();
        if self.indices.len() < 240 {
            return;
        }
        self.indices = meshopt::optimize_vertex_cache(&self.indices, count);
        let data =
            meshopt::VertexDataAdapter::new(bytemuck::cast_slice(&self.vertices), size_of::<Vertex>(), 0)
                .unwrap();
        for (lod, (fraction, error)) in [(0.36, 0.017), (0.10, 0.06)].into_iter().enumerate() {
            if !self.lods[lod].is_empty() {
                continue;
            }
            let options = if lock_edges {
                meshopt::SimplifyOptions::LockBorder
            } else {
                meshopt::SimplifyOptions::empty()
            };
            let reduced = meshopt::simplify(
                &self.indices,
                &data,
                (self.indices.len() as f32 * fraction) as usize,
                error,
                options,
                None,
            );
            if reduced.len() >= 3 && reduced.len() < self.indices.len() {
                self.lods[lod] = meshopt::optimize_vertex_cache(&reduced, count);
            }
        }
    }
    fn quad(&mut self, p: [Vec3; 4], n: Vec3, uv: [Vec2; 4], col: [Vec4; 4]) {
        let start = self.vertices.len() as u32;
        for i in 0..4 {
            self.vertices.push(Vertex::new(p[i], n, uv[i]).color(col[i]));
        }
        self.indices.extend_from_slice(&[start, start + 1, start + 2, start, start + 2, start + 3]);
    }
    fn tube(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, sides: u32, shade: f32) {
        let axis = (b - a).normalize_or_zero();
        if axis == Vec3::ZERO {
            return;
        }
        let side = axis.any_orthonormal_vector();
        let up = axis.cross(side);
        let start = self.vertices.len() as u32;
        for i in 0..=sides {
            let x = i as f32 / sides as f32;
            let (s, c) = (x * TAU).sin_cos();
            let n = side * c + up * s;
            let tint = Vec3::splat(shade).extend(1.);
            self.vertices.push(Vertex::new(a + n * r0, n, Vec2::new(x, 0.)).color(tint));
            self.vertices.push(Vertex::new(b + n * r1, n, Vec2::new(x, 1.)).color(tint));
            let j = start + i * 2;
            if i < sides {
                self.indices.extend_from_slice(&[j, j + 2, j + 3, j, j + 3, j + 1]);
            }
        }
    }
}
const UV: [Vec2; 4] = [Vec2::Y, Vec2::ONE, Vec2::X, Vec2::ZERO];
mod litter;
pub use litter::ground_cover;
mod redwood;
pub use redwood::grow;
pub(crate) use redwood::{Relief, grow_with_relief};
pub const BUILTINS: &[&str] = &[
    "cube",
    "sphere",
    "cylinder",
    "capsule",
    "plane",
    "cone",
    "torus",
    "grass",
    "conifer",
    "bush",
    "redwood",
    "snag",
    "pine_needles",
    "twigs",
    "gravel",
    "fallen_leaves",
    "pine_cones",
    "surface_roots",
    "root_fan",
    "root_flare",
    "moss",
    "shelf_fungus",
];
pub fn primitive(name: &str) -> Geometry {
    let mut g = Geometry::default();
    match name {
        "cube" | "plane" => {
            for n in [Vec3::Y, -Vec3::Y, Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
                let up = if n.y.abs() > 0.9 { -Vec3::Z } else { Vec3::Y };
                let d = up.cross(n) * 0.5;
                let h = up * 0.5;
                let c = if name == "plane" { Vec3::ZERO } else { n * 0.5 };
                g.quad([c - d - h, c + d - h, c + d + h, c - d + h], n, UV, [Vec4::ONE; 4]);
                if name == "plane" {
                    break;
                }
            }
        }
        "sphere" | "torus" | "capsule" => {
            let (nu, nv) = (48u32, 24u32);
            for j in 0..=nv {
                let v = j as f32 / nv as f32;
                for i in 0..=nu {
                    let u = i as f32 / nu as f32;
                    let (s, c) = (u * TAU).sin_cos();
                    let axis = Vec3::new(c, 0., s);
                    let (p, n) = if name == "torus" {
                        let (sy, cy) = (v * TAU).sin_cos();
                        let n = axis * cy + Vec3::Y * sy;
                        (axis * 0.37 + n * 0.13, n)
                    } else {
                        let (sy, cy) = (PI * v).sin_cos();
                        let n = axis * sy + Vec3::Y * cy;
                        if name == "capsule" {
                            (n * 0.25 + Vec3::Y * cy.signum() * 0.25, n)
                        } else {
                            (n * 0.5, n)
                        }
                    };
                    g.vertices.push(Vertex::new(p, n, Vec2::new(u, v)));
                    if i < nu && j < nv {
                        let a = j * (nu + 1) + i;
                        let b = a + nu + 1;
                        if name == "torus" {
                            g.indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
                        } else {
                            g.indices.extend_from_slice(&[a, a + 1, b, a + 1, b + 1, b]);
                        }
                    }
                }
            }
        }
        "cylinder" | "cone" => {
            let top = if name == "cone" { 0. } else { 0.5 };
            g.tube(-Vec3::Y * 0.5, Vec3::Y * 0.5, 0.5, top, 40, 1.);
            for side in [-1., 1.] {
                if side > 0. && top == 0. {
                    continue;
                }
                let a = g.vertices.len() as u32;
                let n = Vec3::Y * side;
                g.vertices.push(Vertex::new(n * 0.5, n, Vec2::splat(0.5)));
                for i in 0..=40 {
                    let (s, c) = (i as f32 * TAU / 40.).sin_cos();
                    g.vertices.push(Vertex::new(
                        Vec3::new(c, side, -s * side) * 0.5,
                        n,
                        Vec2::new(c, s) * 0.5 + Vec2::splat(0.5),
                    ));
                    if i < 40 {
                        g.indices.extend_from_slice(&[a, a + 1 + i, a + 2 + i]);
                    }
                }
            }
        }
        _ => {}
    }
    g.finish(false);
    g
}

pub fn terrain_patch(f: &Field, x0: usize, z0: usize, span: usize, preview: u32) -> Geometry {
    let mask = f.mask(preview);
    let mut g = Geometry::default();
    let width = (span + 1) as u32;
    for z in z0..=z0 + span {
        for x in x0..=x0 + span {
            let p = f.point(x, z);
            let n = f.normal_at(x, z);
            let c = f.cells[z * f.stride + x];
            let overlay = c.display_data(mask.map(|m| m.data[z * f.stride + x]));
            let mut v = Vertex::new(p, n, Vec2::new(overlay, c.wetness)).color(c.weights);
            // Terrain has no bone palette. Carry linear color here to keep the same vertex layout.
            v.joints = c.tint.extend(1.).to_array().map(|c| (c * 16384.).round() as u16);
            v.tangent = (Vec3::X - n * n.x).normalize_or_zero().extend(-1.).into();
            g.vertices.push(v);
            if x < x0 + span && z < z0 + span {
                let a = (z - z0) as u32 * width + (x - x0) as u32;
                let b = a + width;
                g.indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }
    // Preserve every boundary vertex so neighboring patches may choose independent LODs.
    for (level, step) in [2usize, 4].into_iter().enumerate() {
        let indices = &mut g.lods[level];
        for z in (0..span).step_by(step) {
            for x in (0..span).step_by(step) {
                let idx = |x: usize, z: usize| z as u32 * width + x as u32;
                let (a, b, c, d) = (idx(x, z), idx(x, z + step), idx(x + step, z + step), idx(x + step, z));
                if x > 0 && z > 0 && x + step < span && z + step < span {
                    indices.extend_from_slice(&[a, b, d, d, b, c]);
                } else {
                    let mid = idx(x + step / 2, z + step / 2);
                    for (u, v, divs) in
                        [(a, b, x == 0), (b, c, z + step == span), (c, d, x + step == span), (d, a, z == 0)]
                    {
                        let n = if divs { step as i32 } else { 1 };
                        let delta = (v as i32 - u as i32) / n;
                        for k in 0..n {
                            let s = u as i32 + delta * k;
                            indices.extend_from_slice(&[s as u32, (s + delta) as u32, mid]);
                        }
                    }
                }
            }
        }
    }
    g
}

pub fn grass(seed: u32) -> Geometry {
    let mut g = Geometry::default();
    let mut r = Rng(seed);
    for i in 0..32 {
        let v = r.circle();
        let p = r.circle() * r.range(0.01, 0.26);
        let base = Vec3::new(p.x, -0.025, p.y);
        let width = Vec3::new(-v.y, 0., v.x) * r.range(0.002, 0.0095);
        let arc = Vec3::new(v.x, 0., v.y) * r.range(0.04, 0.23);
        let height = r.range(0.09, 0.42) * (1. - p.length() * 1.5);
        let n = (Vec3::Y + arc.normalize() * 0.76).normalize();
        let k = g.vertices.len() as u32;
        let shade = r.range(0.6, 1.2);
        for j in 0..3 {
            let f = j as f32 * 0.5;
            let center = base + arc * f * f + Vec3::Y * height * f;
            let color =
                Vec3::new(0.48 + 0.32 * f, 0.73 + 0.18 * f, 0.27 + 0.09 * f) * (0.14 + 0.86 * f.sqrt()) * shade;
            for side in [-1., 1.] {
                let u = side * 0.5 + 0.5;
                g.vertices.push(
                    Vertex::new(center + side * width * (1. - f * f * 0.98), n, Vec2::new(u, 1. - f))
                        .color(color.extend(1.)),
                );
            }
        }
        let mut blades = [0u32; 12];
        for (to, idx) in blades.iter_mut().zip([0, 1, 2, 1, 3, 2, 2, 3, 4, 3, 5, 4]) {
            *to = k + idx;
        }
        g.indices.extend_from_slice(&blades);
        if i % 2 == 0 {
            g.lods[0].extend_from_slice(&blades);
        }
        if i % 4 == 0 {
            g.lods[1].extend_from_slice(&[k, k + 1, k + 4]);
        }
    }
    g.build_tangents();
    g
}

/// Irregular fluted trunks with rooted bases, a tapered branch skeleton and layered needle sprays.
/// All generated variants share one bark material and one cutout atlas.
pub fn conifer(seed: u32, shrub: bool) -> [Geometry; 2] {
    let mut wood = Geometry::default();
    let mut leaves = Geometry::default();
    let mut r = Rng(seed);
    let h = if shrub { 2.8 } else { r.range(22., 33.) };
    let radius = if shrub { 0.068 } else { r.range(0.37, 0.87) };
    let bend = Vec3::new(r.range(-1., 1.), 0., r.range(-1., 1.)) * h * 0.05;
    let center =
        |y: f32| Vec3::Y * y + bend * (y / h).powi(2) + Vec3::X * 0.00185 * h * (y * 0.61 + seed as f32).sin();
    let rings = if shrub { 10 } else { 32 };
    let sides = if shrub { 9 } else { 32 };
    let ridge_count = r.range(6., 10.).round();
    for j in 0..=rings {
        let f = j as f32 / rings as f32;
        let y = h * f.powf(1.65) - 0.043 * h;
        let radius_at = radius * (1. - 0.985 * f.powf(1.65)).max(0.015);
        let root = (-y.max(-0.62) * 1.22).exp();
        for i in 0..=sides {
            let u = i as f32 / sides as f32;
            let a = u * TAU;
            let (s, c) = a.sin_cos();
            let ridge = (a * ridge_count + 0.65 * (a * 3. + y * 0.05).sin() + 0.2 * y).cos();
            let flute =
                1. + 0.059 * (a * 3. + y * 0.25).sin() + ridge * 0.04 + (a * 15. + y * 0.65).sin() * 0.016;
            let w = radius_at * flute * (1. + root * (0.48 + 0.36 * ridge));
            let p = center(y) + Vec3::new(c, 0., s) * w;
            let shade = (0.9 + 0.10 * ridge) * (1. - 0.36 * root.min(1.));
            let uv = Vec2::new(u * (radius * TAU / 1.8).round().max(1.), -y / 2.4);
            wood.vertices.push(Vertex::new(p, Vec3::ZERO, uv).color(Vec3::splat(shade).extend(1.)));
            if i < sides && j < rings {
                let a = j * (sides + 1) + i;
                let b = a + sides + 1;
                wood.indices.extend_from_slice(&[a, b, a + 1, b, b + 1, a + 1]);
            }
        }
    }
    let first = if shrub { 0.08 } else { r.range(0.25, 0.48) };
    if !shrub {
        let mut snag = Rng(seed ^ 0xa17f3b22);
        for i in 0..18 {
            let y = snag.range(3.55, h * first + 2.);
            let heading = snag.circle();
            let axis = Vec3::new(heading.x, snag.range(-0.35, 0.61), heading.y);
            let start = center(y) + axis * radius * 0.55;
            let extension = snag.unit().powi(5) * 0.56;
            let tip = start + axis * (radius * 0.72 + extension);
            let width = snag.range(0.016, 0.057);
            wood.tube(start, tip, width, width * 0.28, 6, 0.55);
            if i % 2 == 0 && extension > 0.38 {
                wood.tube(
                    start.lerp(tip, 0.68),
                    tip + Vec3::Y * 0.29 + Vec3::X * 0.18,
                    width * 0.5,
                    0.005,
                    4,
                    0.7,
                );
            }
        }
    }
    let branches = if shrub { 42 } else { 112 };
    for i in 0..branches {
        let f = (i as f32 + r.unit()) / branches as f32;
        let y = h * (first + (0.96 - first) * f);
        let angle = i as f32 * 2.39996 + r.range(-0.48, 0.48);
        let (s, c) = angle.sin_cos();
        let dir = Vec3::new(c, 0., s);
        let lateral = Vec3::new(-s, 0., c);
        let length = (1. - f).powf(0.61) * r.range(0.65, 1.35) * if shrub { 1.22 } else { 4.1 } + 0.12;
        let droop = r.range(-0.39, 0.14);
        let from = center(y);
        let along = |t: f32| from + length * (dir * t + Vec3::Y * (t * droop + 0.22 * t * t));
        let br = if shrub { 0.014 } else { 0.064 } * (1. - 0.72 * f);
        let wi = wood.indices.len();
        wood.tube(from, along(0.58), br, br * 0.54, 5, 0.72);
        wood.tube(along(0.58), along(1.), br * 0.54, br * 0.08, 4, 0.8);
        if i % 2 == 0 {
            wood.lods[0].extend_from_slice(&wood.indices[wi..]);
        }
        let sprays = if shrub { 8 } else { 13 };
        for j in 0..sprays {
            let t = 0.16 + 0.85 * (j as f32 / sprays as f32);
            let a = along(t);
            let side = if j % 2 == 0 { 1. } else { -1. };
            let vector = (dir * (0.26 + t * 0.72) + lateral * side * (1. - t) + Vec3::Y * r.range(-0.33, 0.5))
                .normalize();
            let wide = Vec3::Y.cross(vector).normalize();
            let roll = r.range(-1., 1.);
            let axis = (wide + Vec3::Y * roll).normalize();
            let l = (length * 0.42 + if shrub { 0.19 } else { 0.74 }) * r.range(0.7, 1.15);
            let b = a + vector * l;
            let w = axis * l * 0.44;
            let n = (vector.cross(axis) + Vec3::Y * 0.95).normalize_or_zero();
            let mut shade = r.range(0.65, 1.23) * (0.72 + 0.35 * t);
            if !shrub {
                shade *= 0.86;
            }
            let colors = [0.6, 0.6, 1., 1.].map(|x| Vec3::splat(shade * x).extend(1.));
            let uv = if j % 3 == 0 {
                [
                    Vec2::new(0.652, 0.826),
                    Vec2::new(0.974, 0.826),
                    Vec2::new(0.974, 0.421),
                    Vec2::new(0.652, 0.421),
                ]
            } else {
                [
                    Vec2::new(0.287, 0.785),
                    Vec2::new(0.652, 0.785),
                    Vec2::new(0.652, 0.395),
                    Vec2::new(0.287, 0.395),
                ]
            };
            let li = leaves.indices.len();
            leaves.quad([a - w, a + w, b + w, b - w], n, uv, colors);
            if j % 2 == 0 {
                leaves.lods[0].extend_from_slice(&leaves.indices[li..]);
            }
            if j % 4 == 0 && i % 2 == 0 {
                leaves.lods[1].extend_from_slice(&leaves.indices[li..]);
            }
        }
    }
    // Keep a complete trunk even when the outer twigs are culled.
    let trunk = (rings * sides * 6) as usize;
    wood.lods[0].extend_from_slice(&wood.indices[..trunk]);
    wood.lods[1].extend_from_slice(&wood.indices[..trunk]);
    wood.build_tangents();
    leaves.build_tangents();
    [wood, leaves]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_vertices_and_indices_are_valid() {
        for g in [primitive("cube"), primitive("sphere"), grass(3)].into_iter().chain(conifer(2, false)) {
            assert!(g.bounds().radius() > 0.);
            assert!(g.vertices.iter().all(|v| v.p().is_finite() && Vec3::from(v.normal).is_normalized()));
            for ix in [&g.indices, &g.lods[0], &g.lods[1]] {
                assert_eq!(ix.len() % 3, 0);
                assert!(ix.iter().all(|&i| (i as usize) < g.vertices.len()));
            }
        }
    }
}
