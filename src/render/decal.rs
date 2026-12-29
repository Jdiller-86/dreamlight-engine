//! Tiled surface projections. A tile blends all layers that share a set
//! of maps in one pass, with a new pass at each material array change.
//! Reuse three scratch images before their usual use.
use super::{
    frame::{HDR, Targets},
    gpu::{self, Gpu},
    world::{RenderStats, Resources},
};
use crate::scene::*;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, UVec2, Vec2, Vec3, Vec4};
use std::{collections::HashMap, ops::Range};
use wgpu::{self as w, BindingResource::TextureView as T};

pub(super) struct Pipeline {
    layout: w::BindGroupLayout,
    frame: w::BindGroupLayout,
    table: w::BindGroupLayout,
    paint: w::RenderPipeline,
}
impl Pipeline {
    pub fn new(g: &Gpu, material: &w::BindGroupLayout, common: &str) -> Self {
        use gpu::Slot::*;
        let frame = gpu::layout(g, "Projector frame", &[Uniform, Storage]);
        let table = gpu::layout(g, "Tile lists", &[Storage, Storage]);
        let layout = gpu::layout(g, "Decal receivers", &[Float, Float, Float, Uint, Depth]);
        let module = gpu::module(
            g,
            "Decal projection",
            format!("{}\n{}", common, include_str!("../../shaders/decal.wgsl")),
        );
        let paint = gpu::Pipeline {
            module: &module,
            layouts: &[&frame, material, &layout, &table],
            vertices: &[Some(w::VertexBufferLayout {
                array_stride: size_of::<Quad>() as u64,
                step_mode: w::VertexStepMode::Instance,
                attributes: &w::vertex_attr_array![0=>Float32x4,1=>Uint32x2],
            })],
            colors: &[w::TextureFormat::Rgba8UnormSrgb, HDR, HDR],
            depth: None,
            blend: None,
        }
        .build(g, "stamp_vs", Some("stamp_fs"));
        Self { layout, frame, table, paint }
    }
    pub fn receivers(
        &self,
        g: &Gpu,
        c: &[gpu::Target; 5],
        depth: &gpu::Target,
        scratch: [&gpu::Target; 3],
    ) -> w::BindGroup {
        let view = scratch[0].tex.create_view(&w::TextureViewDescriptor {
            format: Some(w::TextureFormat::Rgba8UnormSrgb),
            ..Default::default()
        });
        gpu::bind(
            g,
            "Receiver material",
            &self.layout,
            &[T(&view), T(&scratch[1].view), T(&scratch[2].view), T(&c[3].view), T(&depth.view)],
        )
    }
}

#[derive(Clone, Copy)]
struct Rect {
    lo: UVec2,
    hi: UVec2,
}
impl Rect {
    fn project(matrix: Mat4, size: UVec2) -> Option<Self> {
        let corners: [Vec4; 8] = std::array::from_fn(|i| {
            let v = Vec3::new((i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32) - 0.5;
            matrix * v.extend(1.)
        });
        if corners.iter().all(|p| p.z < 0.) || corners.iter().all(|p| p.z > p.w) {
            return None;
        }
        let mut lo = Vec2::ONE;
        let mut hi = Vec2::ZERO;
        let mut include = |p: Vec4| {
            if p.w <= 0. {
                return;
            }
            let q = p.truncate().truncate() / p.w * Vec2::new(0.5, -0.5) + 0.5;
            lo = lo.min(q);
            hi = hi.max(q);
        };
        // Include the clipped near-plane polygon, even with the eye inside.
        for (i, &p) in corners.iter().enumerate() {
            if p.z < 0. {
                continue;
            }
            include(p);
            for bit in [1, 2, 4] {
                let q = corners[i ^ bit];
                if q.z < 0. {
                    include(p.lerp(q, p.z / (p.z - q.z)));
                }
            }
        }
        if lo.cmpge(hi).any() {
            return None;
        }
        let lo = (lo * size.as_vec2()).floor().as_uvec2();
        let hi = (hi * size.as_vec2()).ceil().as_uvec2().min(size);
        lo.cmplt(hi).all().then_some(Self { lo, hi })
    }
    fn union(self, r: Self) -> Self {
        Self { lo: self.lo.min(r.lo), hi: self.hi.max(r.hi) }
    }
    fn pixels(self) -> u64 {
        let d = self.hi - self.lo;
        u64::from(d.x) * u64::from(d.y)
    }
}

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Stamp {
    rows: [[f32; 4]; 3],
    tint: [f32; 4],
    edge: [f32; 4],
    material: [f32; 4],
    pattern: [f32; 4],
    flags: [u32; 4],
}
impl Stamp {
    fn new(d: &Decal, parent: Id, inverse: Mat4, maps: u32, key: u32) -> Self {
        let seed = crate::terrain::hash(d.seed ^ key);
        Self {
            rows: std::array::from_fn(|i| inverse.row(i).to_array()),
            tint: d.tint.extend(d.opacity).into(),
            edge: [
                d.feather,
                d.weathering,
                d.angle.to_radians().cos(),
                (d.angle - 12.).max(0.).to_radians().cos(),
            ],
            material: [d.normal, d.roughness, d.metallic, d.settle],
            pattern: [d.tiles.x, d.tiles.y, (seed & 65535) as f32 / 289., (seed >> 16) as f32 / 263.],
            flags: [d.receiver as u32, parent, (d.shape as u32) | ((d.pigment as u32) << 2), maps],
        }
    }
}

// Index each projector only in screen tiles it actually covers. A run of
// layers from the same texture array can be evaluated in order by a single
// fragment invocation, retaining full precision between layers.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Quad {
    rect: [f32; 4],
    span: [u32; 2],
}
struct Run {
    material: usize,
    area: Rect,
    list: Vec<u32>,
}
#[derive(Default)]
struct Tile(Vec<Run>);
impl Tile {
    fn add(&mut self, material: usize, area: Rect, id: u32) {
        if let Some(run) = self.0.last_mut().filter(|r| r.material == material) {
            run.area = run.area.union(area);
            run.list.push(id);
        } else {
            self.0.push(Run { material, area, list: vec![id] });
        }
    }
}
struct Grid {
    side: u32,
    width: u32,
    tiles: Vec<Tile>,
}
impl Grid {
    fn new(size: UVec2, entries: &[(Rect, usize)]) -> Self {
        let mut side = 48u32;
        // Bound reference duplication in unusually dense views. The
        // original draw order is unchanged when increasing the tile size.
        while side < size.max_element()
            && entries
                .iter()
                .map(|(r, _)| {
                    let d = (r.hi - 1) / side - r.lo / side + 1;
                    u64::from(d.x) * u64::from(d.y)
                })
                .sum::<u64>()
                > 1_048_576
        {
            side *= 2;
        }
        let width = size.x.div_ceil(side);
        let height = size.y.div_ceil(side);
        let tiles = (0..width * height).map(|_| Tile::default()).collect();
        Self { width, side, tiles }
    }
    fn add(&mut self, rect: Rect, mat: usize, index: u32) {
        let lo = rect.lo / self.side;
        let hi = (rect.hi - 1) / self.side;
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let p = UVec2::new(x, y) * self.side;
                let area = Rect { lo: p.max(rect.lo), hi: (p + self.side).min(rect.hi) };
                self.tiles[(y * self.width + x) as usize].add(mat, area, index);
            }
        }
    }
    fn batches(self, indices: &mut Vec<u32>) -> Vec<Bin> {
        let mut bins = vec![];
        for tile in self.tiles {
            for (i, run) in tile.0.into_iter().enumerate() {
                if bins.len() == i {
                    bins.push(Bin::default());
                }
                let bin = &mut bins[i];
                let area = run.area;
                bin.regions.add(area);
                let start = indices.len() as u32;
                indices.extend_from_slice(&run.list);
                let [x, y] = area.lo.as_vec2().to_array();
                let [u, v] = area.hi.as_vec2().to_array();
                bin.items
                    .push((run.material, Quad { rect: [x, y, u, v], span: [start, indices.len() as u32] }));
            }
        }
        bins
    }
}

// Combine close copies. Large gaps are cheaper to skip than to transfer
// twenty bytes per untouched pixel. Bound the number of commands per pass.
#[derive(Default)]
struct Regions(Vec<Rect>);
impl Regions {
    fn add(&mut self, mut r: Rect) {
        const MAX_COPIES: usize = 12;
        const GAP: i64 = 4096;
        loop {
            let best = self
                .0
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    let new = b.union(r).pixels() as i64 - b.pixels() as i64 - r.pixels() as i64;
                    (new, i)
                })
                .min();
            let Some((cost, i)) = best else { break };
            if cost > GAP && self.0.len() < MAX_COPIES {
                break;
            }
            r = r.union(self.0.swap_remove(i));
        }
        self.0.push(r);
    }
}
#[derive(Default)]
struct Bin {
    regions: Regions,
    items: Vec<(usize, Quad)>,
}
struct Batch {
    regions: Regions,
    runs: Vec<(usize, Range<u32>)>,
}
pub(super) struct Plan {
    pub hits: Vec<(Id, Option<Site>)>,
    batches: Vec<Batch>,
    buffer: w::Buffer,
    stamps: w::Buffer,
    refs: w::Buffer,
}
impl Plan {
    pub fn prepare(
        g: &Gpu,
        resources: &Resources,
        scene: &Scene,
        poses: &HashMap<Id, Pose>,
        uniform: &super::frame::Uniform,
        eye: Vec3,
        stats: &mut RenderStats,
    ) -> anyhow::Result<Option<Self>> {
        let size = UVec2::new(uniform.resolution[0] as u32, uniform.resolution[1] as u32);
        let vp = Mat4::from_cols_array_2d(&uniform.vp);
        let mut objects: Vec<_> = scene
            .entities
            .iter()
            .filter_map(|e| {
                let d = e.decal.as_ref()?;
                let p = poses.get(&e.id)?;
                if !p.visible
                    || !p.active
                    || d.opacity <= 0.
                    || (d.receiver == Receiver::Parent && e.parent == 0)
                    || (e.scatter.is_some() && resources.hide_scatter)
                {
                    return None;
                }
                Some((e, d, p))
            })
            .collect();
        if objects.is_empty() {
            return Ok(None);
        }
        objects.sort_by_key(|t| t.1.order);
        let mut records = Vec::new();
        let mut hits = Vec::new();
        let diagnostic = uniform.modes[0] == ViewMode::Decals as u32;
        let mut entries = Vec::new();
        for (e, d, p) in objects {
            let (mat, channels) = resources.stamp(&d.maps);
            let projector = Mat4::from_scale(d.size);
            let mut emit = |pose: Mat4, tint: Vec3, fade: f32, site: Option<Site>| {
                let model = pose * projector;
                let Some(r) = Rect::project(vp * model, size) else { return };
                let inverse = model.inverse();
                if !inverse.is_finite() {
                    return;
                }
                let key = site.map_or(0, Site::wear_key);
                let mut stamp = Stamp::new(d, e.parent, inverse, channels, key);
                if diagnostic {
                    hits.push((e.id, site));
                }
                stamp.tint = (d.tint * tint).extend(d.opacity * fade).to_array();
                records.push(stamp);
                entries.push((r, mat));
            };
            if let Some(s) = &e.scatter {
                let far = s.distance.max(0.01);
                let max_d2 = far * far;
                for q in resources.placements(e.id).unwrap_or_default() {
                    let d2 = q.model.w_axis.truncate().distance_squared(eye);
                    if d2 >= max_d2 {
                        continue;
                    }
                    // Fade over the last fifth of the culling distance.
                    let fade = ((1. - d2.sqrt() / far) * 5.).min(1.);
                    emit(q.model, q.tint, fade, Some(q.site));
                }
            } else {
                emit(p.model, Vec3::ONE, 1., None);
            }
        }
        if records.is_empty() {
            return Ok(None);
        }
        let bytes = std::mem::size_of_val(records.as_slice()) as u64;
        anyhow::ensure!(
            bytes <= g.device.limits().max_storage_buffer_binding_size && hits.len() < (1 << 22),
            "Too many visible decals for this GPU. Reduce density or cull distance."
        );
        let mut tiles = Grid::new(size, &entries);
        for (i, (rect, mat)) in entries.into_iter().enumerate() {
            tiles.add(rect, mat, i as u32);
        }
        let mut indices = Vec::new();
        let bins = tiles.batches(&mut indices);
        let mut batches = vec![];
        let mut quads = Vec::new();
        for Bin { regions, mut items } in bins {
            items.sort_unstable_by_key(|t| t.0);
            let mut runs = vec![];
            for chunk in items.chunk_by(|a, b| a.0 == b.0) {
                let start = quads.len() as u32;
                quads.extend(chunk.iter().map(|t| t.1));
                runs.push((chunk[0].0, start..quads.len() as u32));
                stats.draws += 1;
            }
            stats.decal_pixels += regions.0.iter().map(|r| r.pixels()).sum::<u64>();
            batches.push(Batch { regions, runs });
        }
        stats.decals = records.len() as u32;
        stats.decal_passes = batches.len() as u32;
        stats.frame_bytes += bytes
            + std::mem::size_of_val(indices.as_slice()) as u64
            + std::mem::size_of_val(quads.as_slice()) as u64;
        stats.decal_triangles = quads.len() as u64 * 2;
        stats.triangles += stats.decal_triangles;
        let stamps = g.buffer("Projected materials", w::BufferUsages::STORAGE, &records);
        let refs = g.buffer("Tile projectors", w::BufferUsages::STORAGE, &indices);
        let buffer = g.buffer("Projected tiles", w::BufferUsages::VERTEX, &quads);
        Ok(Some(Self { stamps, refs, buffer, batches, hits }))
    }
    pub fn encode(
        &self,
        g: &Gpu,
        encoder: &mut w::CommandEncoder,
        p: &Pipeline,
        t: &Targets,
        f: &super::frame::FrameBuffers,
        r: &Resources,
    ) {
        let frame = gpu::bind(
            g,
            "Projector frame",
            &p.frame,
            &[f.uniform.as_entire_binding(), f.instances.as_entire_binding()],
        );
        let table = gpu::bind(
            g,
            "Projector references",
            &p.table,
            &[self.stamps.as_entire_binding(), self.refs.as_entire_binding()],
        );
        for layer in &self.batches {
            for &Rect { lo, hi } in &layer.regions.0 {
                let origin = w::Origin3d { x: lo.x, y: lo.y, z: 0 };
                let area = w::Extent3d { width: hi.x - lo.x, height: hi.y - lo.y, depth_or_array_layers: 1 };
                for (src, dst) in t.colors.iter().zip([&t.output, &t.lit, &t.composite]) {
                    let mut a = src.tex.as_image_copy();
                    let mut b = dst.tex.as_image_copy();
                    a.origin = origin;
                    b.origin = origin;
                    encoder.copy_texture_to_texture(a, b, area);
                }
            }
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Project material decals"),
                color_attachments: &[
                    t.colors[0].color(false),
                    t.colors[1].color(false),
                    t.colors[2].color(false),
                ],
                ..Default::default()
            });
            pass.set_pipeline(&p.paint);
            pass.set_bind_group(0, &frame, &[]);
            pass.set_bind_group(3, &table, &[]);
            pass.set_bind_group(2, &t.receivers, &[]);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            for (mat, range) in &layer.runs {
                pass.set_bind_group(1, r.surface_maps(*mat), &[]);
                pass.draw(0..6, range.clone());
            }
        }
    }
}
