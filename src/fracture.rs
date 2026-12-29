//! Seeded, model-space Voronoi fracture for static meshes. Ordinary surfaces
//! carry interpolated attributes. Each internal face is built once and reused
//! on both sides of the break so the two sides fit even on nonconvex objects.
use crate::{
    assets::{Material, Model, Part},
    geometry::{Bounds, Geometry, Vertex},
    scene::*,
    terrain::Rng,
};
use anyhow::{Context, Result, ensure};
use glam::{DVec3, Mat3, Mat4, Vec2, Vec3, Vec4};
use rayon::prelude::*;
use std::{collections::HashMap, sync::Arc};
mod section;
pub mod stage;

pub const CORE: &str = "Fracture core";

/// Runtime handles refer to the exact same geometry in physics and rendering.
/// A scene file contains only the original mesh and the authoring recipe.
#[derive(Clone)]
pub struct Fragment(pub Arc<Piece>);
impl std::fmt::Debug for Fragment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Fragment").field(&self.0.center).finish()
    }
}
impl PartialEq for Fragment {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Fragment {}
impl std::hash::Hash for Fragment {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0), state);
    }
}
pub struct Piece {
    pub center: Vec3,
    pub model: Model,
    pub volume: f64,
}
pub struct Assembly {
    pub fragments: Vec<Fragment>,
    pub bounds: Bounds,
    pub stats: Report,
}
#[derive(Default, Debug, serde::Serialize)]
pub struct Report {
    pub requested: u32,
    pub pieces: u32,
    pub original_triangles: usize,
    pub degenerate_triangles: usize,
    pub sheet_triangles: usize,
    pub exterior_triangles: usize,
    pub interior_triangles: usize,
    pub open_sections: usize,
    pub source_area: f64,
    pub exterior_area: f64,
    pub cut_area: f64,
    pub source_volume: f64,
    pub volume: f64,
}
#[derive(Copy, Clone)]
struct Plane {
    normal: DVec3,
    offset: f64,
}
impl Plane {
    fn through(p: DVec3, normal: DVec3) -> Self {
        Self { normal, offset: normal.dot(p) }
    }
    fn distance(self, p: DVec3) -> f64 {
        p.dot(self.normal) - self.offset
    }
}
#[derive(Copy, Clone)]
struct Corner {
    p: DVec3,
    weights: Vec3,
}
impl Corner {
    fn between(a: Self, b: Self, t: f64) -> Self {
        Self { p: a.p.lerp(b.p, t), weights: a.weights.lerp(b.weights, t as f32) }
    }
    fn sample(self, src: [Vertex; 3]) -> Vertex {
        let [a, b, c] = src;
        let [x, y, z] = self.weights.to_array();
        let lerp4 =
            |a: [f32; 4], b: [f32; 4], c: [f32; 4]| Vec4::from(a) * x + Vec4::from(b) * y + Vec4::from(c) * z;
        let n = Vec3::from(a.normal) * x + Vec3::from(b.normal) * y + Vec3::from(c.normal) * z;
        let uv = Vec2::from(a.uv) * x + Vec2::from(b.uv) * y + Vec2::from(c.uv) * z;
        let t = lerp4(a.tangent, b.tangent, c.tangent);
        let mut v =
            Vertex::new(self.p.as_vec3(), n.normalize_or_zero(), uv).color(lerp4(a.color, b.color, c.color));
        v.tangent = t.truncate().normalize_or_zero().extend(t.w.signum()).into();
        v
    }
}
struct PlaneClip {
    polygon: Vec<Corner>,
    next: Vec<Corner>,
}
impl Default for PlaneClip {
    fn default() -> Self {
        Self { polygon: Vec::with_capacity(12), next: Vec::with_capacity(12) }
    }
}
impl PlaneClip {
    fn triangle(&mut self, tri: [DVec3; 3]) {
        self.polygon.clear();
        self.polygon.extend(std::array::from_fn::<_, 3, _>(|i| Corner { p: tri[i], weights: Vec3::AXES[i] }));
    }
    fn plane(&mut self, plane: Plane) -> bool {
        let Some(&last) = self.polygon.last() else { return false };
        let mut a = last;
        let mut d = plane.distance(last.p);
        self.next.clear();
        for &b in &self.polygon {
            let e = plane.distance(b.p);
            if (d < 0. && e > 0.) || (d > 0. && e < 0.) {
                self.next.push(Corner::between(a, b, d / (d - e)));
            }
            if e <= 0. {
                self.next.push(b);
            }
            a = b;
            d = e;
        }
        std::mem::swap(&mut self.polygon, &mut self.next);
        self.polygon.len() >= 3
    }
    fn clip(&mut self, planes: impl Iterator<Item = Plane>) -> bool {
        for p in planes {
            if !self.plane(p) {
                return false;
            }
        }
        true
    }
    fn triangles(&self) -> impl Iterator<Item = [Corner; 3]> + '_ {
        self.polygon[1..]
            .windows(2)
            .map(|ab| [self.polygon[0], ab[0], ab[1]])
            .filter(|[a, b, c]| (b.p - a.p).cross(c.p - a.p).length_squared() > 1e-28)
    }
}

// A cell needs only planes whose faces intersect both the asset bounds and
// every other half-space. This also bounds work for detailed glTF assemblies.
struct Cell {
    neighbors: Vec<(usize, Plane)>,
}
fn cells(b: Bounds, count: usize, recipe: &Fracture) -> Vec<Cell> {
    let center = b.center().as_dvec3();
    let half = b.half().as_dvec3();
    let radius = half.length().max(1e-8);
    let inv = recipe.stretch.as_dvec3().recip();
    let mut random = Rng(recipe.seed);
    let mut sites = Vec::with_capacity(count);
    for k in 0..count {
        let mut best = center;
        let mut best_d = -1.;
        for _ in 0..if k == 0 { 1 } else { 16 } {
            let offset = DVec3::from_array(std::array::from_fn(|_| random.range(-0.97, 0.97) as f64));
            let p = center + half * offset;
            let nearest =
                sites.iter().map(|q: &DVec3| ((p - *q) * inv).length_squared()).fold(f64::INFINITY, f64::min);
            if nearest > best_d {
                best_d = nearest;
                best = p;
            }
        }
        sites.push(best);
    }
    let bb = [DVec3::X, DVec3::Y, DVec3::Z]
        .map(|a| [Plane::through(center + half, a), Plane::through(center - half, -a)]);
    (0..count)
        .into_par_iter()
        .map(|i| {
            let mut poly = PlaneClip::default();
            let mut neighbors = Vec::new();
            let mut clips: Vec<_> = (0..count)
                .filter(|&j| j != i)
                .map(|j| {
                    let n = ((sites[j] - sites[i]) * inv * inv).normalize();
                    let mid = (sites[i] + sites[j]) * 0.5;
                    (j, Plane::through(mid, n))
                })
                .collect();
            clips.sort_by(|a, b| {
                sites[i].distance_squared(sites[a.0]).total_cmp(&sites[i].distance_squared(sites[b.0]))
            });
            for &(j, plane) in &clips {
                let mid = (sites[i] + sites[j]) * 0.5;
                let (u, v) = plane.normal.any_orthonormal_pair();
                poly.polygon.clear();
                for dir in [u + v, v - u, -u - v, u - v] {
                    poly.polygon.push(Corner { p: mid + dir * radius * 2.1, weights: Vec3::ZERO });
                }
                if poly.clip(bb.iter().flatten().copied())
                    && poly.clip(clips.iter().filter(|(k, _)| *k != j).map(|(_, p)| *p))
                {
                    neighbors.push((j, plane));
                }
            }
            Cell { neighbors }
        })
        .collect()
}

// Adjoining triangles may have different UVs, normals and material seams.
// Group by welded positions for section topology only. The actual exterior
// continues to sample each triangle's original attribute stream.
struct Triangle {
    p: [DVec3; 3],
    src: [Vertex; 3],
    slot: usize,
    shell: usize,
    sheet: bool,
}
fn root(groups: &mut [usize], mut n: usize) -> usize {
    while groups[n] != n {
        groups[n] = groups[groups[n]];
        n = groups[n];
    }
    n
}
fn read(model: &Model, part: i32, bounds: Bounds) -> Result<(Vec<Triangle>, Vec<Material>)> {
    let mut materials = Vec::new();
    let mut triangles = vec![];
    let mut groups = Vec::new();
    let mut weld = HashMap::new();
    let eps = (bounds.radius() as f64 * 2e-6).max(1e-10);
    for sub in model.parts_for(part) {
        ensure!(sub.skin.is_none(), "Fracture requires rigid geometry. Use Chips for a skinned mesh");
        let m = if part < 0 { model.rest[sub.node] } else { Mat4::IDENTITY };
        let sign = m.determinant().signum();
        let normal = Mat3::from_mat4(m).inverse().transpose();
        let slot = materials.len();
        materials.push(sub.material.clone());
        let g = &sub.geometry;
        let positions: Vec<_> = g.vertices.iter().map(|s| m.transform_point3(s.p())).collect();
        ensure!(positions.iter().all(|v| v.is_finite()), "Nonfinite source mesh");
        for &tri in g.indices.as_chunks::<3>().0 {
            let mut tri = tri.map(|i| i as usize);
            if sign < 0. {
                tri.swap(1, 2);
            }
            let p = tri.map(|i| positions[i].as_dvec3());
            if (p[1] - p[0]).cross(p[2] - p[0]).length_squared() < 1e-30 {
                continue;
            }
            let shell = triangles.len();
            groups.push(shell);
            for q in p {
                let key = (q / eps).round().as_i64vec3();
                let other = *weld.entry(key).or_insert(shell);
                let a = root(&mut groups, shell);
                let b = root(&mut groups, other);
                groups[a] = b;
            }
            let src = tri.map(|i| {
                let mut v = g.vertices[i];
                v.position = positions[i].into();
                v.normal = (normal * Vec3::from(v.normal)).normalize_or_zero().into();
                let tangent = Vec4::from(v.tangent);
                v.tangent =
                    m.transform_vector3(tangent.truncate()).normalize_or_zero().extend(sign * tangent.w).into();
                v
            });
            triangles.push(Triangle { p, src, slot, shell, sheet: false });
        }
    }
    // Determine flat decals from their complete connected shell. A section
    // through printed lettering must not produce a cap spanning the letters.
    let mut planes = HashMap::new();
    for f in &mut triangles {
        f.shell = root(&mut groups, f.shell);
        let [a, b, c] = f.p;
        let cross = (b - a).cross(c - a);
        let area = cross.length_squared();
        let best = planes.entry(f.shell).or_insert((0., Plane::through(a, DVec3::Y), true));
        if area > best.0 {
            *best = (area, Plane::through(a, cross.normalize()), true);
        }
    }
    for f in &triangles {
        let (_, p, flat) = planes.get_mut(&f.shell).unwrap();
        *flat &= f.p.iter().all(|q| p.distance(*q).abs() < eps);
    }
    for f in &mut triangles {
        f.sheet = planes[&f.shell].2;
    }
    ensure!(!triangles.is_empty(), "The selected mesh has no usable faces");
    Ok((triangles, materials))
}
fn measure([a, b, c]: [DVec3; 3], center: DVec3) -> (f64, f64) {
    let normal = (b - a).cross(c - a);
    (normal.length() * 0.5, (a - center).dot(normal) / 6.)
}
fn append(g: &mut Geometry, tri: [Vertex; 3]) {
    let i = g.vertices.len() as u32;
    g.indices.extend([i, i + 1, i + 2]);
    g.vertices.extend(tri);
}
fn exterior(cell: &Cell, source: &[Triangle], slots: usize) -> Vec<Geometry> {
    let mut acc = vec![Geometry::default(); slots];
    let mut clip = PlaneClip::default();
    for t in source {
        // Reject complete triangles without constructing temporary polygons.
        let mut inside = true;
        if cell.neighbors.iter().any(|(_, plane)| {
            let d = t.p.map(|p| plane.distance(p));
            inside &= d.iter().all(|v| *v <= 0.);
            d.iter().all(|v| *v > 0.)
        }) {
            continue;
        }
        let g = &mut acc[t.slot];
        if inside {
            append(g, t.src);
            continue;
        }
        clip.triangle(t.p);
        if clip.clip(cell.neighbors.iter().map(|(_, p)| *p)) {
            for tri in clip.triangles() {
                append(g, tri.map(|corner| corner.sample(t.src)));
            }
        }
    }
    acc
}
pub fn cut(model: &Model, part: i32, settings: &Breakable) -> Result<Assembly> {
    ensure!(settings.fracture.valid(), "Invalid fracture material or stretch");
    let count = settings.fragments.min(96);
    ensure!(count > 0, "Choose at least one fragment");
    let b = model.bounds(part);
    ensure!(
        b.half().min_element() >= 0. && b.radius().is_finite() && b.radius() > 1e-6,
        "Choose a nonempty mesh"
    );
    let source_count = model.parts_for(part).map(|p| p.geometry.indices.len() / 3).sum::<usize>();
    ensure!(
        source_count <= 220_000 && source_count * count as usize <= 8_000_000,
        "Use a simpler fracture mesh or fewer pieces for this asset"
    );
    let (source, mut materials) = read(model, part, b)?;
    let core = materials.len();
    materials.push(Material {
        slot: Arc::from(CORE),
        core: Some(settings.fracture.core),
        base: settings.fracture.tint.extend(1.),
        metal: settings.fracture.metal,
        rough: settings.fracture.roughness,
        ..Default::default()
    });
    let mut stats = Report {
        requested: count,
        original_triangles: source_count,
        degenerate_triangles: source_count - source.len(),
        sheet_triangles: source.iter().filter(|f| f.sheet).count(),
        ..Default::default()
    };
    let center = b.center().as_dvec3();
    for tri in &source {
        let (area, volume) = measure(tri.p, center);
        stats.source_area += area;
        stats.source_volume += volume;
    }
    let cells = cells(b, count as usize, &settings.fracture);
    let planes: Vec<_> = cells
        .iter()
        .enumerate()
        .flat_map(|(i, c)| c.neighbors.iter().filter(move |(j, _)| *j > i).map(move |&(j, p)| (i, j, p)))
        .collect();
    let eps = (b.radius() as f64 * 2e-8).max(1e-11);
    let (mut shapes, cuts) = rayon::join(
        || cells.par_iter().map(|cell| exterior(cell, &source, materials.len())).collect::<Vec<_>>(),
        || {
            planes
                .par_iter()
                .map(|&(i, j, p)| section::section(&source, i, j, p, &cells[i], eps))
                .collect::<Vec<_>>()
        },
    );
    for cut in cuts {
        stats.open_sections += cut.skipped;
        let n = cut.normal.as_vec3();
        let (u, v) = n.any_orthonormal_pair();
        for tri in cut.faces {
            for (cell, sign) in [(cut.i, 1.), (cut.j, -1.)] {
                let mut face = tri.map(|p| {
                    let p = p.as_vec3();
                    let mut vertex = Vertex::new(p, n * sign, Vec2::new(p.dot(u), p.dot(v)));
                    vertex.tangent = u.extend(sign).into();
                    vertex
                });
                if sign < 0. {
                    face.swap(1, 2);
                }
                append(&mut shapes[cell][core], face);
            }
        }
    }
    let mut fragments = Vec::new();
    for shape in shapes {
        let mut bounds = Bounds::default();
        for g in &shape {
            for point in &g.vertices {
                bounds.add(point.p());
            }
        }
        if bounds.radius() < 1e-6 || !bounds.radius().is_finite() {
            continue;
        }
        let pivot = bounds.center();
        // Keep material-local positions intact across the break. Motion and
        // physics pivot about the shard, object-space patina stays registered.
        let mut model = Model { rest: vec![Mat4::from_translation(-pivot)], ..Default::default() };
        let mut volume = 0.;
        for (slot, mut geo) in shape.into_iter().enumerate() {
            if geo.indices.is_empty() {
                continue;
            }
            for tri in geo.vertices.as_chunks::<3>().0 {
                let (area, vol) = measure(tri.map(|v| v.p().as_dvec3()), center);
                if slot == core {
                    stats.interior_triangles += 1;
                    stats.cut_area += area * 0.5;
                } else {
                    stats.exterior_triangles += 1;
                    stats.exterior_area += area;
                }
                volume += vol;
            }
            let (count, remap) = meshopt::generate_vertex_remap(&geo.vertices, None);
            if count < geo.vertices.len() {
                geo.indices = remap;
                geo.vertices = meshopt::remap_vertex_buffer(&geo.vertices, count, &geo.indices);
            }
            let material = materials[slot].clone();
            model.parts.push(Part { geometry: Arc::new(geo), material, mesh: 0, node: 0, skin: None });
        }
        stats.volume += volume;
        fragments.push(Fragment(Arc::new(Piece { center: pivot, model, volume })));
    }
    ensure!(!fragments.is_empty(), "Fracture produced no pieces");
    stats.pieces = fragments.len() as u32;
    Ok(Assembly { fragments, bounds: b, stats })
}
impl Fragment {
    pub fn entity(&self, e: &Entity, id: Id, matrix: Mat4) -> Result<Entity> {
        let mut mesh = e.mesh.clone().context("A fragment needs a mesh")?;
        mesh.fragment = Some(self.clone());
        mesh.slots.entry(CORE.to_string()).or_default();
        mesh.part = -1;
        let mut object =
            Entity::new(id, format!("{} fragment", e.name), matrix.transform_point3(self.0.center));
        object.transform = Transform::from_matrix(matrix * Mat4::from_translation(self.0.center));
        object.mesh = Some(mesh);
        Ok(object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets;
    use std::path::Path;
    #[test]
    fn seeded_closed_cells_preserve_area_volume_and_materials() -> Result<()> {
        let src = assets::load(Path::new("."), "cube")?;
        for (count, seed, stretch) in
            [(1, 0, Vec3::ONE), (2, 1111, Vec3::ONE), (12, 10, Vec3::new(0.7, 2.5, 1.)), (34, 309, Vec3::ONE)]
        {
            let cfg = Breakable {
                fragments: count,
                fracture: Fracture { seed, stretch, ..Default::default() },
                ..Default::default()
            };
            let a = cut(&src, -1, &cfg)?;
            let b = cut(&src, -1, &cfg)?;
            let s = &a.stats;
            assert_eq!(s.pieces, count, "{s:?}");
            assert_eq!(s.open_sections, 0);
            assert!((s.exterior_area - 6.).abs() < 1e-5, "{s:?}");
            assert!((s.volume - 1.).abs() < 1e-5, "{s:?}");
            assert_eq!(s.interior_triangles > 0, count > 1);
            for (p, q) in a.fragments.iter().zip(b.fragments.iter()) {
                assert_eq!(p.0.center, q.0.center);
                assert!(p.0.volume > 1e-8, "{} {s:?}", p.0.volume);
                assert_eq!(p.0.model.parts.len(), q.0.model.parts.len());
                for (x, y) in p.0.model.parts.iter().zip(&q.0.model.parts) {
                    assert_eq!(
                        bytemuck::cast_slice::<_, u8>(&x.geometry.vertices),
                        bytemuck::cast_slice::<_, u8>(&y.geometry.vertices)
                    );
                    // A cap must be on the outward side of the face relative to the interior of this convex shard.
                    let local =
                        p.0.model
                            .parts
                            .iter()
                            .flat_map(|v| v.geometry.vertices.iter())
                            .fold((Vec3::ZERO, 0.), |(p, n), v| (p + v.p(), n + 1.));
                    let inside = local.0 / local.1;
                    for tri in x.geometry.indices.as_chunks::<3>().0 {
                        let [a, b, c] = tri.map(|i| x.geometry.vertices[i as usize].p());
                        let n = (b - a).cross(c - a);
                        assert!(n.dot(a - inside) >= -1e-7, "inverted triangle {a} {b} {c}");
                    }
                }
            }
        }
        Ok(())
    }
    #[test]
    fn supply_case_breaks_preserve_exterior_slots() -> Result<()> {
        let src = assets::load(Path::new("projects/Stillwater"), "assets/instruments/supply_case.glb")?;
        let start = std::time::Instant::now();
        let a = cut(&src, -1, &Breakable { fragments: 17, ..Default::default() })?;
        let s = &a.stats;
        println!("{s:?} {:?}", start.elapsed());
        assert_eq!(s.pieces, 17);
        assert_eq!(s.open_sections, 0);
        assert!(s.sheet_triangles > 0);
        assert!((s.source_area - s.exterior_area).abs() < s.source_area * 1e-5);
        assert!(s.cut_area > 0.1);
        for slot in src.parts.iter().map(|p| &p.material.slot) {
            assert!(a.fragments.iter().any(|f| f.0.model.parts.iter().any(|p| &p.material.slot == slot)));
        }
        Ok(())
    }
}
