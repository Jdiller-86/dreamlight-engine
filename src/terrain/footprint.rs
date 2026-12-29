//! Project actual opaque rest geometry onto the same piecewise linear ground
//! used by physics. Working in terrain grid coordinates avoids an arbitrary
//! raster resolution, and preserves slivers thinner than a grid cell.
use super::Field;
use crate::{
    assets,
    ecology::Stamp,
    geometry::Geometry,
    scene::{AnchorShape, Biome},
};
use anyhow::Result;
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};
use rayon::prelude::*;
use std::{collections::HashMap, path::Path, sync::Arc};

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Source {
    pub key: String,
    pub part: i32,
    pub model: Mat4,
}

struct Piece {
    number: usize,
    mesh: Arc<Geometry>,
    bounds: crate::geometry::Bounds,
    rest: Mat4,
}
struct Shape {
    variants: bool,
    parts: Vec<Piece>,
}
impl Shape {
    fn new(model: &assets::Model) -> Self {
        let parts = model
            .parts
            .iter()
            .filter(|part| part.skin.is_none() && !part.material.blend && part.material.cutoff <= 0.)
            .map(|part| Piece {
                number: part.mesh,
                mesh: part.geometry.clone(),
                bounds: part.geometry.bounds(),
                rest: model.rest[part.node],
            })
            .collect();
        Self { variants: model.variants, parts }
    }
}
#[derive(Clone, Default)]
pub(crate) struct Library(HashMap<String, Arc<Shape>>);
impl Library {
    // Reuse uploaded geometry in Studio and load the same data on CPU-only
    // builds. Transforms and mask edits never re-import a model.
    pub(crate) fn resolve<'a>(
        &self,
        root: &Path,
        stamps: &[Stamp],
        loaded: impl Fn(&str) -> Option<&'a assets::Model>,
    ) -> Result<Self> {
        let mut shapes = HashMap::new();
        for source in stamps.iter().filter_map(|s| s.mesh.as_ref()) {
            let k = &source.key;
            if shapes.contains_key(k) {
                continue;
            }
            let shape = if let Some(cached) = self.0.get(k) {
                cached.clone()
            } else if let Some(model) = loaded(k) {
                Arc::new(Shape::new(model))
            } else {
                Arc::new(Shape::new(&assets::load(root, k)?))
            };
            shapes.insert(k.clone(), shape);
        }
        Ok(Self(shapes))
    }
}

#[derive(Clone, Copy)]
struct Triangle([Vec2; 3]);
impl Triangle {
    fn center(&self, axis: usize) -> f32 {
        self.0[0][axis] + self.0[1][axis] + self.0[2][axis]
    }
    fn distance_squared(&self, p: Vec2) -> f32 {
        let [a, b, c] = self.0;
        let edge = |a: Vec2, b: Vec2| {
            let d = b - a;
            let r = p - a;
            let w = (r.dot(d) / d.length_squared().max(1e-20)).clamp(0., 1.);
            (r - d * w).length_squared()
        };
        let x = (b - a).perp_dot(p - a);
        let y = (c - b).perp_dot(p - b);
        let z = (a - c).perp_dot(p - c);
        if (x > 0. && y > 0. && z > 0.) || (x < 0. && y < 0. && z < 0.) {
            return 0.;
        }
        edge(a, b).min(edge(b, c)).min(edge(c, a))
    }
}

// A compact depth-first tree. The end index lets a query jump over an entire
// branch without allocating a stack per terrain sample.
struct Branch {
    low: Vec2,
    high: Vec2,
    end: usize,
    range: std::ops::Range<usize>,
}
impl Branch {
    fn insert(nodes: &mut Vec<Self>, faces: &mut [Triangle], first: usize) {
        let mut low = Vec2::splat(f32::INFINITY);
        let mut high = Vec2::splat(f32::NEG_INFINITY);
        for face in faces.iter() {
            for &p in &face.0 {
                low = low.min(p);
                high = high.max(p);
            }
        }
        let here = nodes.len();
        nodes.push(Branch { low, high, end: 0, range: 0..0 });
        if faces.len() > 10 {
            let w = high - low;
            let axis = usize::from(w.y > w.x);
            let n = faces.len() / 2;
            faces.select_nth_unstable_by(n, |a, b| a.center(axis).total_cmp(&b.center(axis)));
            let (l, r) = faces.split_at_mut(n);
            Self::insert(nodes, l, first);
            Self::insert(nodes, r, first + n);
        } else {
            nodes[here].range = first..first + faces.len();
        }
        nodes[here].end = nodes.len();
    }
    fn nearest(nodes: &[Self], faces: &[Triangle], p: Vec2, reach: f32) -> f32 {
        let mut best = reach * reach;
        let mut i = 0;
        while i < nodes.len() {
            let node = &nodes[i];
            if p.distance_squared(p.clamp(node.low, node.high)) >= best {
                i = node.end;
                continue;
            }
            for f in &faces[node.range.clone()] {
                best = best.min(f.distance_squared(p));
                if best < 1e-12 {
                    return 0.;
                }
            }
            i += 1;
        }
        if best < reach * reach { best.sqrt() } else { f32::INFINITY }
    }
}

// The distance field is independent of paint, threshold and material.
// Reserve a small collar around the active band for interactive falloff.
pub(crate) struct Projection {
    source: Vec<Stamp>,
    footprint: crate::scene::Footprint,
    range: f32,
    pub distances: Vec<f32>,
}
impl Projection {
    pub(crate) fn matches(&self, f: &Field, b: &Biome) -> bool {
        self.footprint == b.footprint
            && self.range >= b.band.y + b.feather + b.warp.abs()
            && self.source.iter().eq(f.anchors.iter().filter(|s| s.source == b.anchor))
    }
    pub(crate) fn new(f: &Field, b: &Biome) -> Self {
        let range = b.band.y + b.feather + b.warp.abs() + f.step.max(0.5);
        Self {
            source: f.anchors.iter().filter(|s| s.source == b.anchor).cloned().collect(),
            footprint: b.footprint.clone(),
            range,
            distances: f.footprint(b, range),
        }
    }
}

// A triangle cut by three ground boundaries and two altitude planes
// produces at most eight vertices. Keep the clipper allocation-free.
struct Polygon {
    points: [Vec3; 12],
    len: usize,
}
impl Polygon {
    fn new(v: [Vec3; 3]) -> Self {
        // Leave room for duplicate intersections on a coplanar edge.
        let mut points = [Vec3::ZERO; 12];
        points[..3].copy_from_slice(&v);
        Self { points, len: 3 }
    }
    fn clip(&mut self, plane: impl Fn(Vec3) -> f32) {
        if self.len == 0 {
            return;
        }
        let input = self.points;
        let mut a = input[self.len - 1];
        let mut d = plane(a);
        let n = self.len;
        self.len = 0;
        for &b in &input[..n] {
            let e = plane(b);
            if (d < 0.) != (e < 0.) {
                self.points[self.len] = a.lerp(b, d / (d - e));
                self.len += 1;
            }
            if e >= 0. {
                self.points[self.len] = b;
                self.len += 1;
            }
            a = b;
            d = e;
        }
    }
    fn emit(&self, out: &mut Vec<Triangle>) {
        for i in 2..self.len {
            out.push(Triangle([self.points[0].xz(), self.points[i - 1].xz(), self.points[i].xz()]));
        }
    }
}

impl Field {
    /// Intersect each mesh triangle with the vertical prism of a ground
    /// triangle. The height difference inside that prism is a linear form.
    fn slice(&self, v: [Vec3; 3], slab: f32, out: &mut Vec<Triangle>) {
        let low = v[0].min(v[1]).min(v[2]);
        let high = v[0].max(v[1]).max(v[2]);
        let last = self.stride - 2;
        let x0 = (low.x.floor() as usize).min(last);
        let z0 = (low.z.floor() as usize).min(last);
        let x1 = (high.x.floor() as usize).min(last);
        let z1 = (high.z.floor() as usize).min(last);
        let height = |i: usize| self.cells[i].height;
        for z in z0..=z1 {
            for x in x0..=x1 {
                let a = z * self.stride + x;
                let b = a + 1;
                let c = a + self.stride;
                let d = c + 1;
                for (origin, sign, i, j, k) in [(ori(x, z), 1., a, b, c), (ori(x + 1, z + 1), -1., d, c, b)] {
                    let h = height(i);
                    let dh = Vec2::new(height(j) - h, height(k) - h);
                    if low.y > h + dh.max_element().max(0.) + slab
                        || high.y < h + dh.min_element().min(0.) - slab
                    {
                        continue;
                    }
                    let rel = |p: Vec3| (p.xz() - origin) * sign;
                    let altitude = |p: Vec3| p.y - h - dh.dot(rel(p));
                    let mut polygon = Polygon::new(v);
                    polygon.clip(|p| rel(p).x);
                    polygon.clip(|p| rel(p).y);
                    polygon.clip(|p| 1. - rel(p).element_sum());
                    polygon.clip(|p| slab - altitude(p));
                    polygon.clip(|p| slab + altitude(p));
                    polygon.emit(out);
                }
            }
        }
    }
    pub(crate) fn footprint(&self, b: &Biome, range: f32) -> Vec<f32> {
        let mut faces = vec![];
        let slab = b.footprint.tolerance.max(0.00001);
        let touch = b.footprint.shape == AnchorShape::Contact;
        let (min, max) = if touch {
            self.cells
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), s| (a.min(s.height), b.max(s.height)))
        } else {
            (0., 0.)
        };
        let reach = range / self.step + 1.;
        for stamp in self.anchors.iter().filter(|s| s.source == b.anchor) {
            let Some(source) = &stamp.mesh else {
                continue;
            };
            let shape = &self.footprints.0[&source.key];
            let index = if shape.variants { source.part.max(0) } else { source.part };
            for part in &shape.parts {
                if index >= 0 && part.number != index as usize {
                    continue;
                }
                let matrix = if index >= 0 { source.model } else { source.model * part.rest };
                let mesh = &part.mesh;
                let world = part.bounds.transform(matrix);
                if touch && (world.min.y > max + slab || world.max.y < min - slab) {
                    continue;
                }
                let ground = |p: Vec3| {
                    let w = matrix.transform_point3(p);
                    let uv = self.coord(w.xz());
                    Vec3::new(uv.x, w.y, uv.y)
                };
                let points = mesh.vertices.iter().map(|v| ground(v.p())).collect::<Vec<_>>();
                let bound = self.stride as f32 - 1.;
                let pad = if touch { 0. } else { reach };
                for indices in mesh.indices.as_chunks::<3>().0 {
                    let v = indices.map(|i| points[i as usize]);
                    let low = v[0].min(v[1]).min(v[2]);
                    let high = v[0].max(v[1]).max(v[2]);
                    if low.xz().max_element() > bound + pad || high.xz().min_element() < -pad {
                        continue;
                    }
                    if !touch || (low.y >= max - slab && high.y <= min + slab) {
                        faces.push(Triangle(v.map(|p| p.xz())));
                    } else if low.y <= max + slab && high.y >= min - slab {
                        self.slice(v, slab, &mut faces);
                    }
                }
            }
        }
        let mut tree = vec![];
        if !faces.is_empty() {
            Branch::insert(&mut tree, &mut faces, 0);
        }
        (0..self.cells.len())
            .into_par_iter()
            .map(|i| Branch::nearest(&tree, &faces, ori(i % self.stride, i / self.stride), reach) * self.step)
            .collect()
    }
}
fn ori(x: usize, z: usize) -> Vec2 {
    Vec2::new(x as f32, z as f32)
}
