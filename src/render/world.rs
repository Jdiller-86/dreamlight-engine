use super::{
    gpu::Gpu,
    texture::{Grain, ImageBank, MaterialViews},
};
use crate::{
    assets::{self, Maps, Material, Model},
    fracture::Fragment,
    geometry::{self, Bounds, Geometry},
    scene::*,
    terrain::{self, Field, Placement},
};
mod atlas;
pub(super) mod clusters;
pub(super) use atlas::Atlas;
mod frustum;
mod lamps;
mod landscape;
pub(super) use lamps::{Face, MAX_FACES, VIEWS};
mod photometry;
mod pressure;
mod sectors;
mod stains;
mod supports;
use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable};
use frustum::{Frustum, Passes};
pub(super) use frustum::{MOTION, TURN};
use glam::{Mat4, Vec3, Vec4};
use rayon::prelude::*;
use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};
use wgpu as w;

#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct Instance {
    model: [[f32; 4]; 4],
    previous: [[f32; 4]; 4],
    base: [f32; 4],
    emission: [f32; 3],
    transmission: u32,
    surface: [f32; 4],
    detail: [f32; 4],
    pub(super) flags: [u32; 4],
}
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[repr(C)]
pub struct Lamp {
    position: [f32; 4],
    color: [f32; 4],
    direction: [f32; 4],
    right: [f32; 4],
    shadow: [f32; 4],
}
#[derive(Clone, Copy, Debug, Default)]
pub struct LightUse {
    pub id: Id,
    pub position: Vec3,
    pub range: f32,
    pub faces: u32,
    pub reused: u32,
    pub side: u32,
    pub over_budget: bool,
}
#[derive(Clone, Debug, Default)]
pub struct RenderStats {
    pub submitted: u32,
    pub bent: u32,
    pub visible: u32,
    pub lights: u32,
    pub draws: u32,
    pub triangles: u64,
    pub shadow_draws: u32,
    pub local_faces: u32,
    pub reused_faces: u32,
    pub light_usage: Vec<LightUse>,
    pub light_grid: [u32; 3],
    pub light_index_bytes: u64,
    pub unshadowed_lamps: u32,
    pub local_triangles: u64,
    pub shadow_triangles: u64,
    pub shadow_patches: u32,
    pub shadow_pixels: u64,
    pub objects: [u32; 3],
    pub textures: u64,
    pub meshes: u64,
    pub mist: u32,
    pub voxel_bytes: u64,
    pub particles: u32,
    pub cpu_ms: f32,
    pub size: [u32; 2],
    pub soil_pages: u32,
    pub soil_uploads: u32,
    pub soil_texels: u32,
    pub soil_bytes: u64,
    pub stain_bytes: u64,
    pub decals: u32,
    pub decal_passes: u32,
    pub decal_pixels: u64,
    pub decal_triangles: u64,
    pub resident: u32,
    pub culled_cells: u32,
    pub sector_triangles: u64,
    pub frame_bytes: u64,
    pub terrain_triangles: u64,
    pub terrain_prepass_triangles: u64,
}
// Keep position and UV at full precision for both material and depth passes.
// Rigid meshes share an all-zero second stream instead of storing twenty-four
// empty bytes of skinning data per vertex. Static terrain also uses the extra
// stream for its per-vertex tints.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(super) struct Attributes {
    position: [f32; 3],
    uv: [f32; 2],
    normal: [i16; 4],
    tangent: [i16; 4],
    color: [f32; 4],
}
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(super) struct Weights {
    joints: [u16; 4],
    weights: [f32; 4],
}
#[derive(Clone)]
pub struct GpuMesh {
    vertex: w::Buffer,
    skin: Option<w::Buffer>,
    index: w::Buffer,
    format: w::IndexFormat,
    pub(super) ranges: [Range<u32>; 3],
    sectors: Option<Box<sectors::Sectors>>,
    pub bounds: Bounds,
}
impl GpuMesh {
    pub fn upload(gpu: &Gpu, g: &Geometry) -> Self {
        Self::upload_mesh(gpu, g, false)
    }
    fn upload_mesh(gpu: &Gpu, g: &Geometry, split: bool) -> Self {
        // Use the hardware normal formats for the unit-length shading
        // frame. Position and UV stay full precision, including cutout
        // texture gradients. Wind masks share color alpha and move geometry.
        let signed = |v: f32| (v.clamp(-1., 1.) * 32767.).round() as i16;
        let mut attributes: Vec<_> = g
            .vertices
            .iter()
            .map(|v| Attributes {
                position: v.position,
                uv: v.uv,
                normal: Vec3::from(v.normal).extend(0.).to_array().map(signed),
                tangent: v.tangent.map(signed),
                color: v.color,
            })
            .collect();
        let skin = if g.vertices.iter().any(|v| v.joints != [0; 4] || v.weights != [0.; 4]) {
            let weights: Vec<_> =
                g.vertices.iter().map(|v| Weights { joints: v.joints, weights: v.weights }).collect();
            Some(gpu.buffer("Joint attributes", w::BufferUsages::VERTEX, &weights))
        } else {
            None
        };
        let mut indices = g.indices.clone();
        let mut ranges = [0..indices.len() as u32, 0..0, 0..0];
        for (n, l) in g.lods.iter().enumerate() {
            let start = indices.len() as u32;
            indices.extend_from_slice(l);
            ranges[n + 1] = if l.is_empty() { ranges[n].clone() } else { start..indices.len() as u32 };
        }
        let sectors =
            if split && skin.is_none() { sectors::Sectors::build(g, &mut indices, &ranges) } else { None };
        // Walk the combined LOD stream once in draw order. This preserves
        // the exact index sequence within each range. Multi-stream meshes
        // need identical remaps in both bindings and keep their asset order.
        if skin.is_none() && attributes.len() >= 1024 && !indices.is_empty() {
            let used = meshopt::optimize_vertex_fetch_in_place(&mut indices, &mut attributes);
            attributes.truncate(used);
        }
        let vertex = gpu.buffer("Vertices", w::BufferUsages::VERTEX, &attributes);
        // Index width depends on the largest vertex index, independently
        // of the number of faces and the combined length of the LODs.
        let (index, format) = if attributes.len() <= usize::from(u16::MAX) + 1 {
            let narrow: Vec<_> = indices.into_iter().map(|i| i as u16).collect();
            (gpu.buffer("Triangles", w::BufferUsages::INDEX, &narrow), w::IndexFormat::Uint16)
        } else {
            (gpu.buffer("Triangles", w::BufferUsages::INDEX, &indices), w::IndexFormat::Uint32)
        };
        Self { vertex, skin, index, format, ranges, sectors, bounds: g.bounds() }
    }
    pub fn bytes(&self) -> u64 {
        self.vertex.size() + self.index.size() + self.skin.as_ref().map_or(0, w::Buffer::size)
    }
}
#[derive(Default)]
struct Debris {
    slots: HashMap<Fragment, Vec<(usize, usize)>>,
    vacant: Vec<usize>,
    placeholder: Option<GpuMesh>,
}
struct Loaded {
    model: Model,
    parts: Vec<(usize, usize)>,
}
struct SurfaceSource {
    parent: Id,
    contact: Contact,
    source: String,
    part: i32,
    matrix: Mat4,
    stand: Option<Scatter>,
    stats: SurfaceStats,
}
#[derive(Clone, Copy)]
pub struct SurfaceStats {
    pub area: f64,
    pub tested: u32,
    pub capped: bool,
}
struct Placed {
    surface: Option<SurfaceSource>,
    settings: Scatter,
    transform: Mat4,
    points: Vec<Placement>,
}
#[derive(Default)]
struct Patches {
    parts: Vec<usize>,
    material: usize,
    preview: Id,
    adaptive: landscape::TerrainMesh,
    ponds: Option<w::Buffer>,
}
// Static transforms and their surface parameters are uploaded once. Each pass
// references the same records through a compact visible-index stream.
#[derive(Default)]
struct Residents {
    slots: Arc<Vec<SlotRun>>,
    data: Arc<Vec<Instance>>,
    sets: HashMap<Id, Population>,
    dirty: bool,
}
// Sparse CPU-side runs map a rendered instance to its original glTF material
// without reserving any bits in the G-buffer or the GPU instance stream.
pub(super) type SlotRun = (Range<usize>, Arc<str>);
struct Population {
    mesh: Mesh,
    parts: Vec<Stand>,
}
struct Stand {
    slot: Arc<str>,
    flexible: bool,
    geo: usize,
    mat: usize,
    bounds: Vec<Footprint>,
    clusters: Vec<Cluster>,
    first: u32,
    path: Paths,
}
struct Cluster {
    bounds: Bounds,
    range: Range<usize>,
}
struct Footprint {
    center: Vec3,
    half: Vec3,
    origin: Vec3,
}

// Work in squared metres so the common, fully visible case only costs
// a comparison. Every part of a plant shrinks about its planting point.
// Keep the previous scale for motion vectors and the original placement
// for editing, physics, culling bounds and future frames.
struct DrawRange {
    end: f32,
    start: f32,
}
impl DrawRange {
    fn new(s: &Scatter, scale: f32) -> Self {
        let end = (s.distance * scale).powi(2);
        Self { end, start: end * (1. - s.taper).powi(2) }
    }
    fn scales(&self, list: &DrawList, origin: Vec3, distance2: f32) -> Option<[f32; 2]> {
        if self.start >= self.end {
            return None;
        }
        let old = list.previous_eye.distance_squared(origin);
        if distance2.max(old) <= self.start {
            return None;
        }
        Some([distance2, old].map(|d| (1. - terrain::smooth(self.start, self.end, d)).max(0.001)))
    }
}

impl Instance {
    fn taper(&mut self, origin: Vec3, scales: [f32; 2]) {
        for (matrix, scale) in [&mut self.model, &mut self.previous].into_iter().zip(scales) {
            for basis in &mut matrix[..3] {
                for x in &mut basis[..3] {
                    *x *= scale;
                }
            }
            let p = Vec3::from_slice(&matrix[3]);
            matrix[3][..3].copy_from_slice(&origin.lerp(p, scale).to_array());
        }
    }
}

impl Stand {
    fn draw(&self, list: &mut DrawList, s: &Scatter, mesh: &Mesh) {
        let range = DrawRange::new(s, list.range_scale);
        let bias2 = (list.lod_scale * mesh.lod_bias).powi(2);
        let shadows = mesh.cast_shadows && list.active_passes & !1 != 0;
        let start = list.dynamic.len();
        let full_range2 = list.detail_limit(mesh.full_detail);
        for cell in &self.clusters {
            let h = cell.bounds.half();
            let p = cell.bounds.center();
            let near = ((list.eye - p).abs() - h).max(Vec3::ZERO).length_squared();
            if near > range.end {
                list.stats.culled_cells += 1;
                continue;
            }
            let flex = self.flexible && list.may_bend(p, h);
            let passes = list.passes(p, if flex { h + Vec3::splat(0.42) } else { h }, shadows);
            if passes.any == 0 {
                list.stats.culled_cells += 1;
                continue;
            }
            for index in cell.range.clone() {
                let item = &self.bounds[index];
                let distance2 = list.eye.distance_squared(item.origin);
                if distance2 >= range.end {
                    continue;
                }
                let size = item.half.length_squared() * bias2;
                let mut id = self.first + index as u32;
                let mut half = item.half;
                let scale = range.scales(list, item.origin, distance2);
                if scale.is_some() || (flex && list.may_bend(item.center, half)) {
                    let mut value = list.resident[id as usize];
                    let bent = flex && list.bend(&mut value, half);
                    if bent {
                        half += Vec3::splat(0.42);
                    }
                    if let Some(scale) = scale {
                        value.taper(item.origin, scale);
                    }
                    if bent || scale.is_some() {
                        id = (list.resident.len() + list.dynamic.len()) as u32;
                        list.dynamic.push(value);
                    }
                }
                list.place(
                    self.geo,
                    self.mat,
                    item.center,
                    half,
                    size,
                    id,
                    shadows,
                    full_range2,
                    self.path,
                    passes,
                );
            }
        }
        if !self.slot.is_empty() && list.dynamic.len() > start {
            list.dynamic_slots.push((start..list.dynamic.len(), self.slot.clone()));
        }
    }
}

pub struct Resources {
    pub root: PathBuf,
    pub texture_costs: Vec<super::texture::TextureCost>,
    pub use_blocks: bool,
    pub shadows_dirty: bool,
    pub terrain_revision: u64,
    mounts: HashMap<Id, supports::Mounted>,
    pub(super) hide_scatter: bool,
    pub field: Option<Arc<Field>>,
    patches: Patches,
    models: HashMap<String, Loaded>,
    debris: Debris,
    pub(super) meshes: Vec<GpuMesh>,
    rigid: w::Buffer,
    groups: Vec<w::BindGroup>,
    textures: HashMap<Vec<Maps>, (usize, MaterialViews)>,
    grains: HashMap<(String, Grain), w::TextureView>,
    substrates: HashMap<(usize, String, Grain), usize>,
    overrides: HashMap<String, usize>,
    stamps: HashMap<String, (usize, u32)>,
    surfaces: HashMap<String, Surface>,
    placements: HashMap<Id, Placed>,
    stains: stains::Atlas,
    webs: photometry::Webs,
    residents: Residents,
    memory: u64,
    sampler: w::Sampler,
    layout: w::BindGroupLayout,
    max_edge: u32,
}
impl Resources {
    pub(super) fn ground_material(&self) -> &w::BindGroup {
        &self.groups[self.patches.material]
    }
    pub fn new(gpu: &Gpu, root: &Path, layout: &w::BindGroupLayout, max_edge: u32) -> Self {
        let sampler = gpu.device.create_sampler(&w::SamplerDescriptor {
            label: Some("Anisotropic material"),
            address_mode_u: w::AddressMode::Repeat,
            address_mode_v: w::AddressMode::Repeat,
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            mipmap_filter: w::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        Self {
            shadows_dirty: true,
            webs: Default::default(),
            hide_scatter: false,
            terrain_revision: 0,
            mounts: Default::default(),
            root: root.to_owned(),
            field: None,
            patches: Default::default(),
            models: HashMap::new(),
            debris: Default::default(),
            meshes: vec![],
            texture_costs: vec![],
            use_blocks: true,
            rigid: gpu.alloc("No joints", w::BufferUsages::VERTEX, size_of::<Weights>() as u64),
            groups: vec![],
            textures: HashMap::new(),
            grains: HashMap::new(),
            substrates: HashMap::new(),
            overrides: HashMap::new(),
            stamps: HashMap::new(),
            surfaces: HashMap::new(),
            placements: HashMap::new(),
            residents: Default::default(),
            stains: Default::default(),
            memory: 0,
            sampler,
            layout: layout.clone(),
            max_edge,
        }
    }
    pub fn model(&self, key: &str) -> Option<&Model> {
        self.models.get(key).map(|m| &m.model)
    }
    pub(crate) fn mesh_model<'a>(&'a self, mesh: &'a Mesh) -> Option<&'a Model> {
        match &mesh.fragment {
            Some(f) => Some(&f.0.model),
            None => self.model(&mesh.source),
        }
    }
    pub fn placements(&self, id: Id) -> Option<&[Placement]> {
        self.placements.get(&id).map(|p| p.points.as_slice())
    }
    pub fn surface_stats(&self, id: Id) -> Option<SurfaceStats> {
        Some(self.placements.get(&id)?.surface.as_ref()?.stats)
    }
    pub fn bounds(&self, mesh: &Mesh) -> Option<Bounds> {
        if let Some(piece) = &mesh.fragment {
            return Some(piece.0.model.bounds(-1));
        }
        let loaded = self.models.get(&mesh.source)?;
        let mut b = Bounds::default();
        let part = if loaded.model.variants { mesh.part.max(0) } else { mesh.part };
        for (sub, (geo, _)) in loaded.model.parts.iter().zip(&loaded.parts) {
            if part >= 0 && sub.mesh != part as usize {
                continue;
            }
            let offset = if part >= 0 { Mat4::IDENTITY } else { loaded.model.rest[sub.node] };
            let t = self.meshes[*geo].bounds.transform(offset);
            b.add(t.min);
            b.add(t.max);
        }
        b.min.is_finite().then_some(b)
    }
    fn material(&mut self, gpu: &Gpu, maps: Vec<Maps>, embedded: &HashMap<String, Vec<u8>>) -> Result<usize> {
        if let Some((id, _)) = self.textures.get(&maps) {
            return Ok(*id);
        }
        let bank = ImageBank { root: &self.root, embedded, max_edge: self.max_edge };
        let id = self.groups.len();
        let (views, memory) = bank.upload(gpu, &maps, self.use_blocks, &mut self.texture_costs)?;
        let group = views.group(gpu, &self.layout, &self.sampler, None);
        self.memory += memory;
        self.groups.push(group);
        self.textures.insert(maps, (id, views));
        Ok(id)
    }
    fn substrate(&mut self, gpu: &Gpu, maps: Vec<Maps>, grain: &str, kind: Grain) -> Result<usize> {
        let empty = HashMap::new();
        let base = self.material(gpu, maps.clone(), &empty)?;
        if grain.is_empty() {
            return Ok(base);
        }
        let key = (base, grain.to_owned(), kind);
        if let Some(&id) = self.substrates.get(&key) {
            return Ok(id);
        }
        let scan = (grain.to_owned(), kind);
        if !self.grains.contains_key(&scan) {
            let bank = ImageBank { root: &self.root, embedded: &empty, max_edge: self.max_edge };
            let (view, bytes) = bank.grain(gpu, grain, kind, &mut self.texture_costs)?;
            self.memory += bytes;
            self.grains.insert(scan.clone(), view);
        }
        let id = self.groups.len();
        let group = self.textures[&maps].1.group(gpu, &self.layout, &self.sampler, Some(&self.grains[&scan]));
        self.groups.push(group);
        self.substrates.insert(key, id);
        Ok(id)
    }
    fn sync_terrain(
        &mut self,
        gpu: &Gpu,
        t: &Terrain,
        anchors: Vec<crate::ecology::Stamp>,
        preview: Id,
    ) -> Result<()> {
        let maps = t.layers.iter().map(|path| Maps::from_path(&self.root, path)).collect::<Result<Vec<_>>>()?;
        let material = self.substrate(gpu, maps, &t.detail.micro.material, Grain::Soil)?;
        if self.patches.material != material {
            self.stamps.clear();
        }
        if let Some(current) = &mut self.field
            && current.anchors == anchors
            && self.patches.preview == preview
        {
            let mut changed = current.spec.clone();
            changed.tint = t.tint;
            changed.tile_size = t.tile_size;
            changed.relief = t.relief;
            changed.layers = t.layers.clone();
            let adaptive = changed.detail.geometry == t.detail.geometry;
            changed.detail = t.detail.clone();
            if adaptive && &changed == t {
                Arc::make_mut(current).spec = changed;
                self.patches.material = material;
                self.shadows_dirty = true;
                return Ok(());
            }
        }
        let n = t.resolution as usize;
        let span = n.min(64);
        let across = n / span;
        let mut dirty = vec![true; across * across];
        let can_append = self.field.as_ref().is_some_and(|f| {
            let mut original = f.spec.clone();
            original.strokes = t.strokes.clone();
            original.biomes = t.biomes.clone();
            &original == t
                && t.strokes.starts_with(&f.spec.strokes)
                && crate::canopy::paths(t).eq(crate::canopy::paths(&f.spec))
        });
        let changed = self.field.as_ref().is_none_or(|f| f.spec != *t || anchors != f.anchors);
        let mut new = vec![];
        for source in anchors.iter().filter_map(|a| a.mesh.as_ref()) {
            if !self.models.contains_key(&source.key) && !new.contains(&source.key) {
                new.push(source.key.clone());
            }
        }
        if !new.is_empty() {
            self.load_models(gpu, new)?;
        }
        let footprints = self.field.as_ref().map(|f| f.footprints.clone()).unwrap_or_default().resolve(
            &self.root,
            &anchors,
            |key| self.model(key),
        )?;
        let mut replace_sites = changed;
        if !changed {
            // Only the mask display selection changed.
        } else if can_append
            && (!t.biomes.is_empty() || self.field.as_ref().is_some_and(|f| !f.masks.is_empty()))
        {
            crate::ecology::validate(t)?;
            replace_sites = Arc::make_mut(self.field.as_mut().unwrap()).recompose(t, anchors, footprints);
        } else if can_append {
            let field = Arc::make_mut(self.field.as_mut().unwrap());
            dirty.fill(false);
            for s in &t.strokes[field.spec.strokes.len()..] {
                field.apply(s);
                let size = span as f32 * field.step;
                for (i, d) in dirty.iter_mut().enumerate() {
                    let p = glam::Vec2::new((i % across) as f32 + 0.5, (i / across) as f32 + 0.5) * size
                        - glam::Vec2::splat(t.size * 0.5);
                    *d |= (p - s.center).abs().max_element() <= size * 0.5 + s.radius + field.step * 2.;
                }
            }
        } else {
            self.field = Some(Arc::new(Field::build_resolved(t, &self.root, anchors, footprints)?));
        }
        if self.patches.preview != preview {
            dirty.fill(true);
            self.patches.preview = preview;
        }
        let f = self.field.as_ref().unwrap();
        if replace_sites {
            let water = landscape::strips(f);
            self.patches.ponds =
                (!water.is_empty()).then(|| gpu.buffer("Standing water", w::BufferUsages::VERTEX, &water));
        }
        if t.detail.geometry {
            self.patches.adaptive.sync(gpu, &mut self.meshes, f, preview);
        } else {
            let updated: Vec<_> = dirty
                .par_iter()
                .enumerate()
                .filter(|(_, d)| **d)
                .map(|(i, _)| {
                    (i, geometry::terrain_patch(f, (i % across) * span, (i / across) * span, span, preview))
                })
                .collect();
            for (i, g) in updated {
                let m = GpuMesh::upload(gpu, &g);
                if i >= self.patches.parts.len() {
                    self.patches.parts.push(self.meshes.len());
                    self.meshes.push(m);
                } else {
                    self.meshes[self.patches.parts[i]] = m;
                }
            }
        }
        self.patches.material = material;
        if changed {
            self.terrain_revision += 1;
        }
        if replace_sites {
            self.placements.clear();
            self.shadows_dirty = true;
        }
        Ok(())
    }
    fn update_residents(&mut self, scene: &Scene) {
        // Thumbnail draws use a separate frame buffer and never change this cache.
        let mut active = 0usize;
        for e in &scene.entities {
            let (Some(m), Some(_)) = (&e.mesh, &e.scatter) else { continue };
            if e.animation.is_some() {
                continue;
            }
            active += 1;
            if self.residents.sets.get(&e.id).is_none_or(|p| p.mesh != *m) {
                self.residents.dirty = true;
            }
        }
        if !self.residents.dirty && active == self.residents.sets.len() {
            return;
        }
        let mut sets = HashMap::new();
        let mut data = Vec::new();
        let mut slots = Vec::new();
        for e in &scene.entities {
            let (Some(m), Some(s)) = (&e.mesh, &e.scatter) else { continue };
            let Some(placed) = self.placements.get(&e.id) else { continue };
            let Some(loaded) = self.models.get(&m.source) else { continue };
            if e.animation.is_some() {
                continue;
            }
            let mut population = Population { mesh: m.clone(), parts: vec![] };
            let max = data.len()
                + placed.points.len().saturating_mul(loaded.parts.len() / s.variants.max(1) as usize + 1);
            // Reserve room for moving actors, with a dynamic fallback for oversized stands.
            if max > 460_000 || loaded.model.parts.iter().any(|p| p.skin.is_some()) {
                sets.insert(e.id, population);
                continue;
            }
            let mut all: Vec<_> = placed.points.iter().enumerate().collect();
            let cell = (s.distance * 0.23).clamp(2.8, 11.);
            let key = |p: &Placement| {
                let q = (p.model.w_axis.truncate() / cell).floor().as_ivec3();
                (q.x, q.z)
            };
            all.sort_by_cached_key(|(_, p)| key(p));
            for (part, &(geo, mat)) in loaded.model.parts.iter().zip(&loaded.parts) {
                let (link, local) = m.binding(&part.material.slot);
                let surf = self.surfaces.get(link).unwrap_or(local);
                let mat = self.overrides.get(&surf.maps).copied().unwrap_or(mat);
                let mut instance = Instance::new(e.id, &part.material, surf, 0);
                instance.contact(s.contact, s.offset + placed.transform.w_axis.y);
                let color = Vec4::from(instance.base);
                let bounds = self.meshes[geo].bounds;
                let wind = Vec3::splat(instance.detail[2].min(1.) * 0.16);
                let mut stand = Stand {
                    slot: part.material.slot.clone(),
                    flexible: instance.flexible(),
                    geo,
                    mat,
                    path: instance.paths(),
                    first: data.len() as u32,
                    clusters: vec![],
                    bounds: vec![],
                };
                let mut prev = None;
                for &(point_index, point) in &all {
                    instance.flags[1] = point_index as u32 + 2;
                    let variant = if s.variants > 1 { point.variant as i32 } else { m.part };
                    if (variant >= 0 && part.mesh != variant as usize)
                        || (variant < 0 && loaded.model.variants && part.mesh != 0)
                    {
                        continue;
                    }
                    let matrix =
                        if variant < 0 { point.model * loaded.model.rest[part.node] } else { point.model };
                    instance.model = matrix.to_cols_array_2d();
                    instance.previous = instance.model;
                    instance.base = (color * point.tint.extend(1.)).into();
                    let bound = bounds.transform(matrix);
                    let center = bound.center();
                    let half = bound.half() + wind;
                    let origin = point.model.w_axis.truncate();
                    let k = key(point);
                    if prev != Some(k) {
                        let i = stand.bounds.len();
                        stand.clusters.push(Cluster { bounds: Bounds::default(), range: i..i });
                        prev = Some(k);
                    }
                    let cluster = stand.clusters.last_mut().unwrap();
                    cluster.bounds.add(center - half);
                    cluster.bounds.add(center + half);
                    cluster.bounds.add(origin);
                    cluster.range.end += 1;
                    stand.bounds.push(Footprint { center, half, origin });
                    data.push(instance);
                }
                if !stand.bounds.is_empty() {
                    if !part.material.slot.is_empty() {
                        slots.push((stand.first as usize..data.len(), part.material.slot.clone()));
                    }
                    population.parts.push(stand);
                }
            }
            sets.insert(e.id, population);
        }
        self.residents = Residents { data: Arc::new(data), slots: Arc::new(slots), sets, dirty: false };
        self.shadows_dirty = true;
    }
    pub(super) fn ponds(&self) -> Option<&w::Buffer> {
        self.field.as_ref()?;
        self.patches.ponds.as_ref()
    }
    pub fn sync(&mut self, gpu: &Gpu, scene: &Scene, poses: &HashMap<Id, Pose>, preview: Id) -> Result<()> {
        if let Some(t) = scene.terrain.as_ref() {
            let stamps = crate::ecology::anchors(t, scene, poses);
            if self.patches.preview != preview
                || self.field.as_ref().is_none_or(|f| &f.spec != t || f.anchors != stamps)
            {
                self.sync_terrain(gpu, t, stamps, preview)?;
                self.mounts.clear();
            }
        } else if self.field.take().is_some() {
            self.stamps.clear();
            self.patches.ponds = None;
            self.placements.clear();
            self.shadows_dirty = true;
        }
        self.webs.sync(gpu, &self.root, scene)?;
        self.sync_objects(gpu, scene, poses)?;
        self.fit_stands(scene, poses)?;
        self.stains.sync(gpu, scene, poses, &self.placements, self.residents.dirty)?;
        self.update_residents(scene);
        Ok(())
    }
    pub fn fragment_count(&self) -> usize {
        self.debris.slots.len()
    }
    fn sync_fragments(
        &mut self,
        gpu: &Gpu,
        live: std::collections::HashSet<&Fragment>,
        scene: &Scene,
    ) -> Result<()> {
        let pool = &mut self.debris;
        // GPU indices in baked populations must never move. Release unused
        // buffers in place, then reuse their slots on the next break.
        pool.slots.retain(|piece, parts| {
            if live.contains(piece) {
                return true;
            }
            let empty = pool.placeholder.get_or_insert_with(|| {
                let b = gpu.alloc("Unused debris slot", w::BufferUsages::VERTEX | w::BufferUsages::INDEX, 4);
                GpuMesh {
                    vertex: b.clone(),
                    skin: None,
                    index: b,
                    format: w::IndexFormat::Uint16,
                    ranges: [0..0, 0..0, 0..0],
                    sectors: None,
                    bounds: Bounds::default(),
                }
            });
            for &(geo, _) in parts.iter() {
                self.meshes[geo] = empty.clone();
                pool.vacant.push(geo);
            }
            self.shadows_dirty = true;
            false
        });
        for piece in scene.entities.iter().filter_map(|e| e.mesh.as_ref()?.fragment.as_ref()) {
            if self.debris.slots.contains_key(piece) {
                continue;
            }
            let mut parts = Vec::with_capacity(piece.0.model.parts.len());
            // Orphaned exterior slots reuse textures registered by the intact
            // glTF. The procedural caps use the shared neutral map.
            for sub in &piece.0.model.parts {
                let mat = self.material(gpu, vec![sub.material.maps.clone()], &HashMap::new())?;
                let geometry = GpuMesh::upload(gpu, &sub.geometry);
                let slot = if let Some(slot) = self.debris.vacant.pop() {
                    self.meshes[slot] = geometry;
                    slot
                } else {
                    self.meshes.push(geometry);
                    self.meshes.len() - 1
                };
                parts.push((slot, mat));
            }
            self.debris.slots.insert(piece.clone(), parts);
            self.shadows_dirty = true;
        }
        Ok(())
    }
    pub(super) fn stamp(&self, key: &str) -> (usize, u32) {
        self.stamps[key]
    }
    pub(super) fn surface_maps(&self, id: usize) -> &w::BindGroup {
        &self.groups[id]
    }
    fn load_models(&mut self, gpu: &Gpu, new: Vec<String>) -> Result<()> {
        let cooked: Vec<_> = new.par_iter().map(|key| assets::load(&self.root, key)).collect::<Result<_>>()?;
        for (key, model) in new.into_iter().zip(cooked) {
            let mut parts = vec![];
            let mut shared = HashMap::new();
            for sub in &model.parts {
                let maps = vec![sub.material.maps.clone()];
                let mat = if sub.material.rind_map.is_empty() {
                    self.material(gpu, maps, &model.embedded)?
                } else {
                    self.substrate(gpu, maps, &sub.material.rind_map, Grain::Bark)?
                };
                let geo = *shared.entry(Arc::as_ptr(&sub.geometry)).or_insert_with(|| {
                    self.meshes.push(GpuMesh::upload_mesh(
                        gpu,
                        &sub.geometry,
                        sub.material.cutoff > 0. && sub.skin.is_none(),
                    ));
                    self.meshes.len() - 1
                });
                parts.push((geo, mat));
            }
            self.shadows_dirty = true;
            self.models.insert(key, Loaded { model, parts });
        }
        Ok(())
    }
    pub(super) fn sync_objects(&mut self, gpu: &Gpu, scene: &Scene, poses: &HashMap<Id, Pose>) -> Result<()> {
        let mut new = vec![];
        let mut fragments = std::collections::HashSet::new();
        let mut stands = Vec::new();
        for e in &scene.entities {
            if let Some(d) = &e.decal
                && !self.stamps.contains_key(&d.maps)
            {
                let maps = Maps::from_path(&self.root, &d.maps)?;
                let flags = u32::from(!maps.normal.is_empty())
                    | (u32::from(!maps.arm.is_empty()) << 1)
                    | (u32::from(!maps.ao.is_empty()) << 2)
                    | (u32::from(!maps.height.is_empty()) << 3);
                // Each terrain layer is already a complete material. Bind the
                // existing array and select its slice per instance.
                let shared = self
                    .field
                    .as_ref()
                    .and_then(|field| field.spec.layers.iter().position(|path| path == &d.maps));
                let binding = match shared {
                    Some(k) => (self.patches.material, flags | ((k as u32) << 8)),
                    None => (self.material(gpu, vec![maps], &HashMap::new())?, flags),
                };
                self.stamps.insert(d.maps.clone(), binding);
            }
            if (e.mesh.is_some() || e.decal.is_some())
                && let Some(s) = &e.scatter
                && s.on_mesh.is_none()
            {
                let Some(pose) = poses.get(&e.id) else { continue };
                let transform = pose.model;
                if self.placements.get(&e.id).is_none_or(|p| p.settings != *s || p.transform != transform) {
                    self.shadows_dirty |= e.mesh.is_some();
                    self.residents.dirty |= e.mesh.is_some();
                    stands.push((e.id, s, transform));
                }
            }
            let Some(m) = &e.mesh else { continue };
            if let Some(f) = &m.fragment {
                fragments.insert(f);
            }
            if !self.models.contains_key(&m.source) && !new.contains(&m.source) {
                new.push(m.source.clone());
            }
            for (link, local) in std::iter::once((&m.material, &m.surface))
                .chain(m.slots.values().map(|slot| (&slot.material, &slot.surface)))
            {
                if !link.is_empty() && !self.surfaces.contains_key(link) {
                    self.surfaces.insert(link.clone(), assets::read_binding(&self.root, link, local)?);
                }
                let surf = self.surfaces.get(link).unwrap_or(local);
                if surf.maps.is_empty() || self.overrides.contains_key(&surf.maps) {
                    continue;
                }
                let key = surf.maps.clone();
                let maps = Maps::from_path(&self.root, &key)?;
                let id = self.material(gpu, vec![maps], &HashMap::new())?;
                self.overrides.insert(key, id);
            }
        }
        if !new.is_empty() {
            self.load_models(gpu, new)?;
        }
        // Per-layer RNG and spacing are independent. Merge only after all
        // stands finish so mesh attachments see the current parent sites.
        if !stands.is_empty() {
            let field = self.field.as_deref();
            let updates: Vec<_> = stands
                .into_par_iter()
                .map(|(id, s, transform)| {
                    let points = terrain::scatter(s, transform, field);
                    (id, Placed { surface: None, settings: s.clone(), transform, points })
                })
                .collect();
            self.placements.extend(updates);
        }
        if !self.debris.slots.is_empty() || !fragments.is_empty() {
            self.sync_fragments(gpu, fragments, scene)?;
        }
        let capacity = self
            .meshes
            .iter()
            .filter(|m| m.skin.is_none())
            .map(|m| m.vertex.size() / size_of::<Attributes>() as u64)
            .max()
            .unwrap_or(0);
        let bytes = capacity * size_of::<Weights>() as u64;
        if bytes > self.rigid.size() {
            self.rigid = gpu.alloc("No joints", w::BufferUsages::VERTEX, bytes);
        }
        // Resolve mesh layers after all assets and ground populations. Entity order
        // in a file is unrelated to the scene hierarchy.
        let mut attachments = Vec::new();
        for e in &scene.entities {
            let Some(rule) = e.scatter.as_ref().filter(|s| s.on_mesh.is_some()) else { continue };
            let Some(pose) = poses.get(&e.id) else { continue };
            let transform = pose.model;
            let Some(parent) = scene.get(e.parent).filter(|p| p.can_host_scatter()) else {
                if self.placements.remove(&e.id).is_some() {
                    self.residents.dirty = true;
                    self.shadows_dirty = true;
                }
                continue;
            };
            let mesh = parent.mesh.as_ref().unwrap();
            let matrix = poses[&e.parent].model;
            if self.placements.get(&e.id).is_some_and(|p| {
                p.settings == *rule
                    && p.transform == transform
                    && p.surface.as_ref().is_some_and(|source| {
                        source.parent == e.parent
                            && source.source == mesh.source
                            && source.part == mesh.part
                            && source.contact == mesh.contact
                            && source.matrix == matrix
                            && source.stand == parent.scatter
                    })
            }) {
                continue;
            }
            attachments.push((e, rule, transform, parent, mesh, matrix));
        }
        if attachments.is_empty() {
            return Ok(());
        }
        let updates: Vec<_> = attachments
            .into_par_iter()
            .map(|(e, rule, transform, parent, mesh, matrix)| {
                let host = terrain::surface::Host {
                    model: &self.models[&mesh.source].model,
                    pose: matrix,
                    mesh,
                    stand: parent.scatter.as_ref().map(|s| (s, self.placements(e.parent).unwrap_or_default())),
                };
                let result = terrain::surface::scatter(rule, transform, self.field.as_deref(), host);
                let surface = SurfaceSource {
                    parent: e.parent,
                    contact: mesh.contact,
                    source: mesh.source.clone(),
                    part: mesh.part,
                    matrix,
                    stand: parent.scatter.clone(),
                    stats: SurfaceStats { area: result.area, tested: result.tested, capped: result.capped },
                };
                (
                    e.id,
                    Placed { surface: Some(surface), settings: rule.clone(), transform, points: result.points },
                )
            })
            .collect();
        self.placements.extend(updates);
        self.residents.dirty = true;
        self.shadows_dirty = true;
        Ok(())
    }

    /// Apply root travel before queueing attached lights, decals, particles
    /// and meshes. Game worlds supply an exact simulation frame, while
    /// Studio and sequence captures can evaluate any instant independently.
    pub(super) fn walkers(
        &self,
        scene: &Scene,
        time: f32,
        preview: Option<Id>,
        poses: &mut HashMap<Id, Pose>,
    ) -> HashMap<Id, Vec<Mat4>> {
        let mut globals = HashMap::new();
        if scene.entities.iter().any(|e| e.walker.is_some()) {
            *poses = scene.poses_with(|e, base| {
                let Some(walk) = &e.walker else { return base };
                let sample;
                let frame = if let Some(live) = &walk.live {
                    live
                } else {
                    let t = match preview {
                        Some(id) if id == e.id => time,
                        Some(_) => walk.offset,
                        None => walk.preview_time(time),
                    };
                    sample = walk.evaluate(base, self.field.as_deref(), t);
                    &sample
                };
                if let Some(model) = e.mesh.as_ref().and_then(|m| self.model(&m.source))
                    && let Ok(solution) = walk.solve(model, e.animation.as_ref(), time, frame)
                {
                    globals.insert(e.id, solution.globals);
                }
                frame.model
            });
        }
        globals
    }

    /// Bounds for the current pose of articulated rigid models. Unbounded
    /// skinning, material displacement and scatter keep full redraws.
    pub(super) fn walker_bounds(
        &self,
        scene: &Scene,
        poses: &HashMap<Id, Pose>,
        globals: &HashMap<Id, Vec<Mat4>>,
    ) -> HashMap<Id, Bounds> {
        let mut result = HashMap::new();
        for (&id, nodes) in globals {
            let Some(mesh) = scene.get(id).and_then(|e| e.mesh.as_ref()) else { continue };
            let Some(loaded) = self.models.get(&mesh.source) else { continue };
            if !mesh.cast_shadows
                || mesh.part >= 0
                || mesh.contact != Contact::Rigid
                || loaded.model.parts.iter().any(|p| p.skin.is_some())
            {
                continue;
            }
            let mut b = Bounds::default();
            for (part, (geo, _)) in loaded.model.parts.iter().zip(&loaded.parts) {
                let transform = poses[&id].model * nodes[part.node];
                let a = self.meshes[*geo].bounds.transform(transform);
                b.add(a.min);
                b.add(a.max);
            }
            if b.min.is_finite() && b.max.is_finite() {
                result.insert(id, b);
            }
        }
        result
    }

    pub(super) fn queue(
        &self,
        scene: &Scene,
        poses: &HashMap<Id, Pose>,
        walkers: &HashMap<Id, Vec<Mat4>>,
        list: &mut DrawList,
        time: f32,
        history: Option<&super::temporal::History>,
    ) {
        list.stats.textures = self.memory;
        self.webs.bind(list);
        self.lamps(scene, poses, list, time);
        if !self.hide_scatter
            && let Some(stains) = &self.stains.buffer
        {
            list.stats.stain_bytes = stains.size();
            list.stains = Some(stains.clone());
        }
        if scene.entities.iter().any(|e| e.scatter.is_some()) {
            list.resident = self.residents.data.clone();
            list.resident_slots = self.residents.slots.clone();
            list.stats.resident = list.resident.len() as u32;
        }
        list.stats.meshes = self.meshes.iter().map(GpuMesh::bytes).sum::<u64>() + self.rigid.size();
        if let (Some(f), Some(_)) = (&self.field, &scene.terrain) {
            let t = &f.spec;
            if t.detail.geometry {
                if (!walkers.is_empty() || !self.mounts.is_empty()) && scene.soil.footsteps {
                    list.detail_focus =
                        landscape::support_focus(scene, poses, walkers, &self.mounts, list.eye, f.step);
                }
                self.patches.adaptive.queue(list, f, self.patches.material);
            } else {
                let count = (t.resolution as usize / 64).max(1).pow(2);
                for &geo in self.patches.parts.iter().take(count) {
                    list.add(
                        geo,
                        self.patches.material,
                        self.meshes[geo].bounds,
                        Instance::land(t),
                        (1.35, 0.),
                        true,
                    );
                }
            }
        }
        for e in &scene.entities {
            let Some(&pose) = poses.get(&e.id) else { continue };
            if !pose.active || !pose.visible || (self.hide_scatter && e.scatter.is_some()) {
                continue;
            }
            let Some(m) = &e.mesh else { continue };
            if let Some(s) = &e.scatter
                && let Some(pop) = self.residents.sets.get(&e.id)
                && !pop.parts.is_empty()
            {
                for stand in &pop.parts {
                    stand.draw(list, s, m);
                }
                continue;
            }
            let (model, bindings) = if let Some(f) = &m.fragment {
                (&f.0.model, &self.debris.slots[f])
            } else {
                let Some(loaded) = self.models.get(&m.source) else { continue };
                (&loaded.model, &loaded.parts)
            };
            let walked = walkers.get(&e.id);
            let motion = e.animation.as_ref().filter(|_| walked.is_none() && !model.rig.clips.is_empty());
            let sampled = motion.map(|a| model.rig.evaluate(a, time));
            let previous = history.and_then(|h| h.poses.get(&e.id)).copied().unwrap_or(pose);
            let prior =
                history.filter(|h| h.time != time).and_then(|h| motion.map(|a| model.rig.evaluate(a, h.time)));
            let globals = walked
                .or(sampled.as_ref())
                .or_else(|| e.mount.as_ref().and_then(|_| self.stand(e.id)).map(|fit| &fit.globals))
                .unwrap_or(&model.rest);
            let old = history
                .and_then(|h| h.walkers.get(&e.id))
                .filter(|v| walked.is_some() && v.len() == globals.len())
                .or(prior.as_ref());
            let old_globals = old.unwrap_or(globals);
            for (part, &(geo, mat)) in model.parts.iter().zip(bindings) {
                let start = list.dynamic.len();
                let (link, local) = m.binding(&part.material.slot);
                let surf = self.surfaces.get(link).unwrap_or(local);
                let material = self.overrides.get(&surf.maps).copied().unwrap_or(mat);
                let skin = if let Some(s) = part.skin {
                    let index = list.joints.len() as u32;
                    list.joints.extend(
                        model.rig.palette(s, part.node, globals).into_iter().map(|m| m.to_cols_array_2d()),
                    );
                    index
                } else {
                    0
                };
                let mut instance = Instance::new(e.id, &part.material, surf, skin);
                if let Some(s) = part.skin {
                    instance.detail[3] = if old.is_some() {
                        let old_start = list.joints.len();
                        list.joints.extend(
                            model
                                .rig
                                .palette(s, part.node, old_globals)
                                .into_iter()
                                .map(|m| m.to_cols_array_2d()),
                        );
                        old_start as f32
                    } else {
                        skin as f32
                    };
                }
                let bounds = self.meshes[geo].bounds;
                if let Some(s) = &e.scatter {
                    if let Some(placed) = self.placements.get(&e.id) {
                        if part.skin.is_none() {
                            instance.contact(s.contact, s.offset + placed.transform.w_axis.y);
                        }
                        let color = Vec4::from(instance.base);
                        let range = DrawRange::new(s, list.range_scale);
                        for (point_index, point) in placed.points.iter().enumerate() {
                            instance.flags[1] = point_index as u32 + 2;
                            let variant = if s.variants > 1 { point.variant as i32 } else { m.part };
                            if (variant >= 0 && part.mesh != variant as usize)
                                || (variant < 0 && model.variants && part.mesh != 0)
                            {
                                continue;
                            }
                            let center = point.model.w_axis.truncate();
                            let distance2 = list.eye.distance_squared(center);
                            if distance2 >= range.end {
                                continue;
                            }
                            let matrix =
                                if variant < 0 { point.model * globals[part.node] } else { point.model };
                            instance.model = matrix.to_cols_array_2d();
                            instance.previous = if variant < 0 && old.is_some() {
                                (point.model * old_globals[part.node]).to_cols_array_2d()
                            } else {
                                instance.model
                            };
                            if let Some(scale) = range.scales(list, center, distance2) {
                                instance.taper(center, scale);
                            }
                            instance.base = (color * point.tint.extend(1.)).into();
                            list.add(
                                geo,
                                material,
                                bounds.transform(matrix),
                                instance,
                                (m.lod_bias, m.full_detail),
                                m.cast_shadows,
                            );
                        }
                    }
                } else {
                    let variant = if model.variants { m.part.max(0) } else { m.part };
                    if variant >= 0 && part.mesh != variant as usize {
                        continue;
                    }
                    let matrix = if variant >= 0 { pose.model } else { pose.model * globals[part.node] };
                    instance.model = matrix.to_cols_array_2d();
                    instance.previous =
                        if variant >= 0 { previous.model } else { previous.model * old_globals[part.node] }
                            .to_cols_array_2d();
                    if m.contact != Contact::Rigid
                        && part.skin.is_none()
                        && let Some(field) = &self.field
                    {
                        let origin = matrix.w_axis.truncate();
                        let offset = origin.y - field.height(glam::Vec2::new(origin.x, origin.z));
                        instance.contact(m.contact, offset);
                    }
                    let mut b = bounds.transform(matrix);
                    if part.skin.is_some() {
                        let extent = Vec3::splat(b.radius() * 1.3);
                        b.min -= extent;
                        b.max += extent;
                    }
                    list.add(geo, material, b, instance, (m.lod_bias, m.full_detail), m.cast_shadows);
                }
                if !part.material.slot.is_empty() && list.dynamic.len() > start {
                    list.dynamic_slots.push((start..list.dynamic.len(), part.material.slot.clone()));
                }
            }
        }
    }
    pub fn draw(&self, pass: &mut w::RenderPass<'_>, set: &[Batch], pipes: &[w::RenderPipeline]) {
        self.submit(pass, set, pipes, None)
    }
    pub(super) fn submit(
        &self,
        pass: &mut w::RenderPass<'_>,
        set: &[Batch],
        pipes: &[w::RenderPipeline],
        visible: Option<&super::visibility::Visibility>,
    ) {
        let Some(first) = set.first() else { return };
        // Rebind the terrain's existing material as a second read-only set.
        // All objects share its exact layers, mip chains and sampler.
        let surface = if self.field.is_some() { self.patches.material } else { first.mat };
        pass.set_bind_group(2, &self.groups[surface], &[]);
        let mut last = None;
        let mut bound = None;
        let mut pipeline = None;
        let mut skinned = false;
        pass.set_vertex_buffer(1, self.rigid.slice(..));
        for (i, b) in set.iter().enumerate() {
            if pipeline != Some(b.path) {
                pass.set_pipeline(&pipes[b.path]);
                pipeline = Some(b.path);
            }
            let m = &self.meshes[b.geo];
            if last != Some(b.mat) {
                pass.set_bind_group(1, &self.groups[b.mat], &[]);
                last = Some(b.mat);
            }
            if bound != Some(b.geo) {
                pass.set_vertex_buffer(0, m.vertex.slice(..));
                if skinned || m.skin.is_some() {
                    pass.set_vertex_buffer(1, m.skin.as_ref().unwrap_or(&self.rigid).slice(..));
                    skinned = m.skin.is_some();
                }
                pass.set_index_buffer(m.index.slice(..), m.format);
                bound = Some(b.geo);
            }
            if let Some(schedule) = visible {
                let (args, offset) = schedule.indirect(i);
                pass.draw_indexed_indirect(args, offset);
            } else {
                pass.draw_indexed(b.range.as_ref().unwrap_or(&m.ranges[b.lod]).clone(), 0, b.instances.clone());
            }
        }
    }
}
/// Select small entry points for common objects so every leaf and opaque
/// depth vertex does not need the full displacement and skinning path.
#[derive(Clone, Copy)]
struct Paths {
    geometry: usize,
    shadow: usize,
}
// Opaque finishes and transmissive sheets are disjoint. Store four wear
// controls and a substrate in the otherwise unused filter bytes.
fn coating_bits(c: &Coating) -> u32 {
    let pack = |v: f32, range: f32| (v.clamp(0., 1.) * range).round() as u32;
    let weights = pack(c.chips, 63.)
        | (pack(c.scratches, 31.) << 6)
        | (pack(c.grime, 63.) << 11)
        | (pack(c.dust, 31.) << 17);
    if weights == 0 { 0 } else { weights | ((c.substrate as u32) << 22) }
}
impl Instance {
    fn flexible(&self) -> bool {
        self.flags[1] != 1 && self.flags[3] & 512 == 0 && (self.flags[3] >> 10) & 255 != 0
    }
    fn paths(&self) -> Paths {
        if self.flags[1] == 1 {
            // Path zero wins depth ties for both direct and depth-first terrain.
            return Paths { geometry: 0, shadow: 3 };
        }
        if self.surface[3] < 0. {
            return Paths { geometry: 6, shadow: 0 };
        }
        let draped = (self.flags[3] & (3 << 18)) != 0;
        let coated = self.flags[3] >> 25 != 0;
        let cutout = self.surface[3] > 0.;
        Paths {
            geometry: match (cutout, draped, coated) {
                (false, false, false) => 1,
                (false, false, true) => 2,
                (false, true, _) => 3,
                (true, false, false) => 5,
                (true, _, _) => 4,
            },
            shadow: if draped {
                1
            } else if cutout {
                2
            } else {
                0
            },
        }
    }
    fn contact(&mut self, mode: Contact, offset: f32) {
        // Rooted trees use the embedded ground sample on bark only. Keep
        // branch and needle batches on the cheaper rigid path.
        let mode = if mode == Contact::Rooted {
            if self.flags[3] & 512 == 0 {
                return;
            }
            Contact::Embed
        } else {
            mode
        };
        self.flags[3] |= (mode as u32) << 18;
        if matches!(mode, Contact::Drape | Contact::Embed) {
            self.detail[3] = offset;
        }
    }
    fn new(id: Id, mat: &Material, s: &Surface, skin: u32) -> Self {
        let mapped = !s.maps.is_empty();
        let metal = if s.metallic >= 0. {
            s.metallic
        } else if mapped {
            0.
        } else {
            mat.metal
        };
        let rough = if s.roughness >= 0. {
            s.roughness
        } else if mapped {
            1.
        } else {
            mat.rough
        };
        // Positive thresholds clip silhouettes. Negative values identify the
        // transparent draw path, leaving alpha free for texture coverage.
        let cutoff = match s.coverage {
            Coverage::Auto if s.cutoff >= 0. => s.cutoff,
            Coverage::Auto if mat.blend => -1.,
            Coverage::Auto => mat.cutoff,
            Coverage::Opaque => 0.,
            Coverage::Cutout if s.cutoff < 0. => 0.5,
            Coverage::Cutout => s.cutoff.max(0.0001),
            Coverage::Blend => -1.,
            Coverage::Glass => -2.,
        };
        let transmission = if let Some(t) = s.thin.as_ref().or(mat.thin.as_ref()) {
            let [r, g, b] = t.filter.to_array().map(|x| (x.clamp(0., 1.).sqrt() * 255.).round() as u32);
            r | (g << 8) | (b << 16) | (((t.amount.clamp(0., 1.) * 127.).round() as u32) << 24) | 0x8000_0000
        } else if let Some(coat) = &s.coating
            && s.transmission.max(mat.transmission) <= 0.
            && cutoff == 0.
            && !s.unlit
            && !mat.unlit
            && (s.emission + mat.emission).max_element() < 0.015
        {
            coating_bits(coat)
        } else {
            ((s.transmission.max(mat.transmission).clamp(0., 1.) * 127.).round() as u32) << 24
        };
        let wind = s.wind.max(mat.wind);
        let mut base = if mapped { Vec4::ONE } else { mat.base };
        if cutoff < 0. {
            base.w = if s.opacity >= 0. {
                s.opacity.min(1.)
            } else if mat.blend {
                mat.base.w
            } else if s.coverage == Coverage::Glass {
                0.25
            } else {
                base.w
            };
        }
        let wear = (s.weathering.clamp(0., 1.) * 255.).round() as u32;
        // Rigid bark shares the flexibility byte. Seven bits encode moss cover
        // and the low bit selects the secondary scan in the unused glow slot.
        // A custom material overrides the complete set of texture bindings.
        let response = mat.bark.map_or_else(
            || ((s.flexibility.clamp(0., 1.) * 255.).round() as u32) << 10,
            |a| {
                let relief = !mat.rind_map.is_empty() && !mapped;
                512 | ((relief as u32) << 10) | (((a.clamp(0., 1.) * 127.).round() as u32) << 11)
            },
        );
        let surface_class = match (mat.core, mat.debris) {
            (Some(core), _) => 12 + core as u32,
            (_, Some(litter)) => 1 + litter as u32,
            _ => 0,
        };
        // Square-law encoding spends most of seven bits on the first few
        // centimetres, without increasing the stride of every grass instance.
        let seam = ((s.ground_blend.clamp(0., 1.5) / 1.5).sqrt() * 127.).round() as u32;
        let flags = ((mat.unlit || s.unlit) as u32)
            | (wear << 1)
            | response
            | (surface_class << 20)
            | ((mapped as u32) << 24)
            | (seam << 25);
        Self {
            base: (base * s.tint.extend(1.)).into(),
            emission: (mat.emission + s.emission).into(),
            transmission,
            surface: [rough, metal, s.normal * mat.normal, cutoff],
            detail: [s.uv_scale.x, s.uv_scale.y, wind, 0.],
            flags: [id, 0, skin, flags],
            ..Default::default()
        }
    }
}

#[derive(Clone)]
pub struct Batch {
    range: Option<Range<u32>>,
    continuation: bool,
    pub(super) path: usize,
    pub(super) geo: usize,
    mat: usize,
    pub(super) lod: usize,
    pub(super) instances: Range<u32>,
}
#[derive(Default)]
pub struct Submission {
    pub update: [bool; 3],
    pub(super) patches: [Option<super::shadow_window::Window>; 3],
    pub indices: Vec<u32>,
    pub batches: [Vec<Batch>; VIEWS],
    pub(super) tiles: Vec<Option<[u32; 3]>>,
    pub prepass: usize,
    pub transparent: Vec<Batch>,
}
type BatchKey = (usize, usize, usize);
// Each stand emits long runs of one mesh and material. Keep the three
// LOD queues together so a change in distance never causes a tree lookup.
#[derive(Default)]
pub(super) struct Buckets {
    slots: BTreeMap<BatchKey, usize>,
    bins: Vec<[Vec<u32>; 3]>,
    last: Option<(BatchKey, usize)>,
    count: usize,
}
impl Buckets {
    #[inline]
    fn push(&mut self, key: BatchKey, level: usize, id: u32) {
        let index = match self.last {
            Some((k, i)) if k == key => i,
            _ => self.select(key),
        };
        self.bins[index][level].push(id);
        self.count += 1;
    }
    fn select(&mut self, key: BatchKey) -> usize {
        let index = *self.slots.entry(key).or_insert_with(|| {
            self.bins.push(Default::default());
            self.bins.len() - 1
        });
        self.last = Some((key, index));
        index
    }
}
pub struct DrawList {
    pub(super) plants: super::plants::Field,
    pub(super) previous_plants: super::plants::Field,
    pub(super) previous_eye: Vec3,
    pub(super) buckets: [Buckets; VIEWS],
    // Distance, material, geometry, LOD and visible object index.
    transparent: Vec<(f32, usize, usize, usize, u32)>,
    pub(super) shade_transparency: bool,
    pub(super) preview_lods: Option<[Id; 3]>,
    frusta: [Frustum; VIEWS],
    update: [bool; 3],
    pub(super) patches: [Option<super::shadow_window::Window>; 3],
    active_passes: u16,
    pub(super) atlas: Atlas,
    pub(super) lamp_pixels: u32,
    pub(super) solo_light: Option<Id>,
    pub(super) local: Vec<Face>,
    eye: Vec3,
    lod_scale: f32,
    range_scale: f32,
    pub zoom: f32,
    pub shadow_texel: [f32; 3],
    pub lights: Vec<Lamp>,
    pub profiles: Option<w::TextureView>,
    pub dynamic: Vec<Instance>,
    pub(super) dynamic_slots: Vec<SlotRun>,
    pub(super) resident_slots: Arc<Vec<SlotRun>>,
    pub resident: Arc<Vec<Instance>>,
    pub volume: Option<Arc<super::volume::Volume>>,
    pub impressions: Option<(w::TextureView, glam::IVec2, [[u32; 4]; 16])>,
    pub bearing: Option<w::TextureView>,
    pub ground: Option<w::Buffer>,
    pub stains: Option<w::Buffer>,
    pub ground_index: u32,
    pub(super) detail_focus: Vec4,
    pub joints: Vec<[[f32; 4]; 4]>,
    pub stats: RenderStats,
}
impl DrawList {
    pub fn new(eye: Vec3, matrices: [Mat4; 4], q: Quality, size: [u32; 2], update: [bool; 3]) -> Self {
        let (lod_scale, range_scale) = match q {
            Quality::Low => (0.56, 0.6),
            Quality::Balanced => (0.80, 0.8),
            Quality::High => (1., 1.),
            Quality::Ultra => (1.55, 1.25),
        };
        Self {
            zoom: 1.,
            plants: Default::default(),
            previous_plants: Default::default(),
            previous_eye: eye,
            shadow_texel: [0.; 3],
            atlas: Default::default(),
            lamp_pixels: 0,
            solo_light: None,
            local: vec![],
            active_passes: 1
                | (u16::from(update[0]) << 1)
                | (u16::from(update[1]) << 2)
                | (u16::from(update[2]) << 3),
            update,
            patches: [None; 3],
            buckets: Default::default(),
            transparent: vec![],
            shade_transparency: true,
            preview_lods: None,
            frusta: std::array::from_fn(|i| matrices.get(i).copied().map(Frustum::new).unwrap_or_default()),
            eye,
            lod_scale,
            range_scale,
            lights: vec![],
            profiles: None,
            resident: Default::default(),
            volume: None,
            impressions: None,
            bearing: None,
            ground: None,
            stains: None,
            ground_index: 0,
            detail_focus: Vec4::ZERO,
            dynamic: Vec::new(),
            dynamic_slots: vec![],
            resident_slots: Default::default(),
            joints: vec![Mat4::IDENTITY.to_cols_array_2d()],
            stats: RenderStats { size, ..Default::default() },
        }
    }
    pub(super) fn for_bake(&mut self) {
        self.lod_scale = 0.18;
        self.range_scale = 0.65;
    }
    fn may_bend(&self, center: Vec3, half: Vec3) -> bool {
        let half = half + Vec3::splat(0.26);
        self.plants.overlaps(center, half) || self.previous_plants.overlaps(center, half)
    }
    fn bend(&mut self, value: &mut Instance, half: Vec3) -> bool {
        let flex = ((value.flags[3] >> 10) & 255) as f32 / 255.;
        let radius = (0.32 * half.x.max(half.z)).min(0.26);
        let response =
            |m: &[[f32; 4]; 4], field: &super::plants::Field| field.lean(Vec3::from_slice(&m[3]), radius, flex);
        let lean = response(&value.model, &self.plants);
        let prev = response(&value.previous, &self.previous_plants);
        if lean == Vec3::ZERO && prev == Vec3::ZERO {
            return false;
        }
        // The bottom row of an affine transform is implicit. World XYZ
        // and the original material and picking IDs are preserved.
        for axis in 0..3 {
            value.model[axis][3] = lean[axis];
            value.previous[axis][3] = prev[axis];
        }
        self.stats.bent += 1;
        true
    }
    fn detail_limit(&self, range: f32) -> f32 {
        (range * self.lod_scale * self.zoom).powi(2)
    }
    fn add(
        &mut self,
        geo: usize,
        mat: usize,
        b: Bounds,
        instance: Instance,
        (bias, range): (f32, f32),
        cast: bool,
    ) {
        let center = b.center();
        let half = b.half() + Vec3::splat(instance.detail[2].min(1.) * 0.16);
        let size = half.length_squared() * self.lod_scale.powi(2) * bias.powi(2);
        let mut instance = instance;
        let half =
            if instance.flexible() && self.bend(&mut instance, half) { half + Vec3::splat(0.42) } else { half };
        let idx = (self.resident.len() + self.dynamic.len()) as u32;
        self.dynamic.push(instance);
        self.place(
            geo,
            mat,
            center,
            half,
            size,
            idx,
            cast,
            self.detail_limit(range),
            instance.paths(),
            Passes::ALL,
        );
    }
    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        geo: usize,
        mat: usize,
        center: Vec3,
        half: Vec3,
        size: f32,
        idx: u32,
        cast: bool,
        limit2: f32,
        paths: Paths,
        passes: Passes,
    ) {
        self.stats.submitted += 1;
        let d = center.distance_squared(self.eye);
        if size * 1_000_000. < d {
            return;
        }
        let mut level = if d < 100. * size {
            0
        } else if d < 760. * size {
            1
        } else {
            2
        };
        if limit2 > 0. && 100. * size > limit2 {
            // The nearest point on the vertical axis avoids demoting a
            // trunk at arm's length because its crown is 50 metres above.
            let delta = center - self.eye;
            let y = (delta.y.abs() - half.y).max(0.);
            let distance = delta.x * delta.x + delta.z * delta.z + y * y;
            level = level.max(if distance < limit2 {
                0
            } else if distance < limit2 * 10.24 {
                1
            } else {
                2
            });
        }
        if let Some(ids) = self.preview_lods {
            let index = idx as usize;
            let subject =
                self.resident.get(index).unwrap_or_else(|| &self.dynamic[index - self.resident.len()]);
            if let Some(lod) = ids.iter().position(|&id| id != 0 && id == subject.flags[0]) {
                level = lod;
            }
        }
        // The inspection stand is scaled to a single subject. A five
        // millimetre chip there can fill the screen and must cast the
        // same silhouette as the explicitly selected detail level.
        let inspecting = self.preview_lods.is_some();
        let mut mask = passes.any
            & if cast && inspecting {
                self.active_passes
            } else if cast && size >= 0.0025 {
                let cascades = if size < 0.1024 {
                    3
                } else if size < 0.95 {
                    7
                } else {
                    15
                };
                (cascades | 0xfff0) & self.active_passes
            } else if cast {
                (1 | 0xfff0) & self.active_passes
            } else {
                1
            };
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let bit = 1 << i;
            if passes.full & bit == 0 && !self.visible_in(i, center, half) {
                continue;
            }
            let lod = if i == 0 || inspecting {
                level
            } else if i >= 4 {
                let face = &self.local[i - 4];
                let footprint = center.distance_squared(face.origin) * face.pitch * face.pitch;
                if size < 0.32 * footprint {
                    continue;
                }
                level.max(if size < footprint * 9. { 2 } else { usize::from(size < footprint * 100.) })
            } else if i == 1 {
                level.max(usize::from(d > size * 36.))
            } else {
                (level + 1).clamp(i - 1, 2)
            };
            if i == 0 {
                self.stats.visible += 1;
                self.stats.objects[lod] += 1;
            }
            if paths.geometry == 6 {
                if i == 0 {
                    if self.shade_transparency {
                        self.transparent.push((d, mat, geo, lod, idx));
                    } else {
                        self.buckets[0].push((3, mat, geo), lod, idx);
                    }
                }
                break;
            }
            let path = if i == 0 { paths.geometry } else { paths.shadow };
            self.buckets[i].push((path, mat, geo), lod, idx);
        }
    }
    pub fn flatten(&mut self, res: &Resources) -> Result<Submission> {
        let count = self.transparent.len() + self.buckets.iter().map(|b| b.count).sum::<usize>();
        ensure!(count <= 3_400_000, "Exceeded visible instance budget");
        let mut sub = Submission {
            update: self.update,
            patches: self.patches,
            tiles: self
                .local
                .iter()
                .enumerate()
                .map(|(i, face)| (self.active_passes & (1 << (4 + i)) != 0).then_some(face.tile))
                .collect(),
            indices: Vec::with_capacity(count),
            ..Default::default()
        };
        for (i, set) in self.buckets.iter_mut().enumerate() {
            if set.count == 0 {
                continue;
            }
            set.count = 0;
            for (&(path, mat, geo), &index) in &set.slots {
                for (lod, batch) in set.bins[index].iter_mut().enumerate() {
                    if batch.is_empty() {
                        continue;
                    }
                    let start = sub.indices.len() as u32;
                    let tris = res.meshes[geo].ranges[lod].len() as u64 / 3 * batch.len() as u64;
                    if i == 0 {
                        self.stats.draws += 1;
                        self.stats.triangles += tris;
                    } else {
                        self.stats.shadow_draws += 1;
                        self.stats.shadow_triangles += tris;
                        if i >= 4 {
                            self.stats.local_triangles += tris;
                        }
                    }
                    sub.indices.append(batch);
                    sub.batches[i].push(Batch {
                        range: None,
                        continuation: false,
                        path,
                        mat,
                        geo,
                        lod,
                        instances: start..sub.indices.len() as u32,
                    });
                }
            }
        }
        // Do not batch equal materials across shells. The inside and outside
        // of a distant shell must both be blended before either near surface.
        self.transparent.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, mat, geo, lod, index) in self.transparent.drain(..) {
            let start = sub.indices.len() as u32;
            sub.indices.push(index);
            self.stats.triangles += res.meshes[geo].ranges[lod].len() as u64;
            sub.transparent.push(Batch {
                range: None,
                continuation: false,
                path: 0,
                mat,
                geo,
                lod,
                instances: start..start + 1,
            });
            self.stats.draws += 3;
        }
        self.stats.frame_bytes = (sub.indices.len() * 4 + self.dynamic.len() * size_of::<Instance>()) as u64;
        Ok(sub)
    }
}

/// Per-object geometry actually submitted in one frame. A batch may contain
/// many objects and an object can have several material parts.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct GeometryCost {
    pub id: Id,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    pub name: String,
    pub instances: u32,
    pub lod: [u64; 3],
    pub shadows: [u64; 3],
    #[serde(default)]
    pub local: u64,
}
impl GeometryCost {
    /// Screen tiles are shared by many decal volumes, so belong to a single report row.
    pub const DECALS: Id = Id::MAX;
    pub fn triangles(&self) -> u64 {
        self.lod.iter().sum()
    }
    pub fn casters(&self) -> u64 {
        self.shadows.iter().sum::<u64>() + self.local
    }
}

impl Submission {
    // Camera batches are sorted by path. The first run already names all
    // visible terrain tiles, so both phases can share one instance range.
    pub(super) fn depth_first(&mut self, res: &Resources, stats: &mut RenderStats) {
        let batches = &self.batches[0];
        let n = batches.partition_point(|b| b.path == 0);
        if n == 0 || n == batches.len() {
            return;
        }
        self.prepass = n;
        stats.terrain_prepass_triangles = batches[..n]
            .iter()
            .map(|b| (res.meshes[b.geo].ranges[b.lod].len() / 3) as u64 * b.instances.len() as u64)
            .sum();
        stats.draws += n as u32;
        stats.triangles += stats.terrain_prepass_triangles;
    }
    pub(super) fn breakdown(&self, res: &Resources, queue: &DrawList, scene: &Scene) -> Vec<GeometryCost> {
        let mut index = HashMap::<Id, GeometryCost>::new();
        for (pass, batches) in
            self.batches.iter().enumerate().chain(std::iter::once((VIEWS, &self.transparent)))
        {
            for b in batches {
                let count = b.range.as_ref().unwrap_or(&res.meshes[b.geo].ranges[b.lod]).len() as u64 / 3;
                for &i in &self.indices[b.instances.start as usize..b.instances.end as usize] {
                    let i = i as usize;
                    let instance =
                        queue.resident.get(i).unwrap_or_else(|| &queue.dynamic[i - queue.resident.len()]);
                    let id = instance.flags[0];
                    let row = index.entry(id).or_insert_with(|| {
                        let entity = scene.get(id);
                        GeometryCost {
                            id,
                            name: entity.map_or_else(|| "Terrain".into(), |e| e.name.clone()),
                            source: entity
                                .and_then(|e| e.mesh.as_ref())
                                .map_or_else(String::new, |m| m.source.clone()),
                            ..Default::default()
                        }
                    });
                    if pass == 0 || pass == VIEWS {
                        row.instances += u32::from(!b.continuation);
                        let passes = if pass == VIEWS {
                            3
                        } else if b.path == 0 && self.prepass > 0 {
                            2
                        } else {
                            1
                        };
                        row.lod[b.lod] += count * passes;
                    } else if pass >= 4 {
                        row.local += count;
                    } else {
                        row.shadows[pass - 1] += count;
                    }
                }
            }
        }
        if queue.stats.decal_triangles > 0 {
            index.insert(
                GeometryCost::DECALS,
                GeometryCost {
                    id: GeometryCost::DECALS,
                    name: "Shared decal tiles".into(),
                    instances: queue.stats.decals,
                    lod: [queue.stats.decal_triangles, 0, 0],
                    ..Default::default()
                },
            );
        }
        let mut costs: Vec<_> = index.into_values().collect();
        costs.sort_by_key(|r| (std::cmp::Reverse(r.triangles()), std::cmp::Reverse(r.casters()), r.id));
        costs
    }
}

#[cfg(test)]
mod coating_tests {
    use super::*;
    #[test]
    fn opaque_finish_never_overwrites_transmission_or_emission() {
        let mut s = Surface {
            coating: Some(Coating {
                chips: 1.,
                scratches: 1.,
                grime: 1.,
                dust: 1.,
                substrate: Substrate::Rubber,
            }),
            ..Default::default()
        };
        let word = |m: &Material, s: &Surface| Instance::new(1, m, s, 0).transmission;
        let mut m = Material::default();
        assert_eq!(word(&m, &s), 0x00ff_ffff);
        s.coating.as_mut().unwrap().chips = 0.;
        assert_eq!(word(&m, &s), 0x00ff_ffc0);
        m.emission = Vec3::ONE;
        assert_eq!(word(&m, &s), 0);
        m.emission = Vec3::ZERO;
        m.transmission = 0.4;
        assert_eq!(word(&m, &s), 51 << 24);
        m.thin = Some(ThinLayer { amount: 0., filter: Vec3::Z });
        assert_eq!(word(&m, &s), 0x80ff_0000);
        m = Material { blend: true, ..Default::default() };
        assert_eq!(word(&m, &s), 0);
        m = Material { cutoff: 0.5, ..Default::default() };
        assert_eq!(word(&m, &s), 0);
        assert!(!Coating { chips: f32::NAN, ..Default::default() }.valid());
    }
}
