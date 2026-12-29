//! Perspective-aligned lighting volume shared by opaque surfaces, sky,
//! water and glass. Each pixel traces its column only once per frame.
use super::gpu::{self, Gpu};
use crate::scene::{Id, Pose, Quality, Scene};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use wgpu::{
    self as w,
    BindingResource::{Sampler as S, TextureView as T},
    util::DeviceExt,
};

const LIMIT: usize = 32;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Medium {
    local: [[f32; 4]; 4],
    tint: [f32; 4],
    detail: [f32; 4],
    velocity: [f32; 4],
}
#[derive(Clone, Copy, Zeroable, Pod)]
#[repr(C)]
struct Layers {
    controls: [f32; 4],
    volumes: [Medium; LIMIT],
}
pub(super) struct Pipelines {
    layout: w::BindGroupLayout,
    scatter: w::ComputePipeline,
    integrate: w::ComputePipeline,
    noise: w::TextureView,
    linear: w::Sampler,
    repeat: w::Sampler,
}
impl Pipelines {
    pub fn new(g: &Gpu, frame: &w::BindGroupLayout) -> Self {
        use gpu::Slot::*;
        let mut entries = Vec::new();
        for slot in [Uniform, Shadow, Comparison, Volume, Sampler, Volume, Sampler] {
            entries.push(w::BindGroupLayoutEntry {
                binding: entries.len() as u32,
                visibility: w::ShaderStages::COMPUTE,
                ty: slot.binding(),
                count: None,
            });
        }
        entries.push(w::BindGroupLayoutEntry {
            binding: 7,
            visibility: w::ShaderStages::COMPUTE,
            count: None,
            ty: w::BindingType::StorageTexture {
                access: w::StorageTextureAccess::WriteOnly,
                format: w::TextureFormat::Rgba16Float,
                view_dimension: w::TextureViewDimension::D3,
            },
        });
        let layout = g.device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some("Air samples"),
            entries: &entries,
        });
        let descriptors = g.device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: Some("Volumetric lighting"),
            bind_group_layouts: &[Some(frame), Some(&layout)],
            immediate_size: 0,
        });
        let src =
            concat!(include_str!("../../shaders/common.wgsl"), "\n", include_str!("../../shaders/air.wgsl"));
        let module = gpu::module(g, "Air scattering", src.into());
        let kernel = |name: &str| {
            g.device.create_compute_pipeline(&w::ComputePipelineDescriptor {
                label: Some(name),
                module: &module,
                entry_point: Some(name),
                layout: Some(&descriptors),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let scatter = kernel("scatter_air");
        let integrate = kernel("integrate_air");
        let data: Vec<_> = (0..64 * 64 * 64).map(|i| (crate::terrain::hash(i ^ 17365) >> 24) as u8).collect();
        let noise = g
            .device
            .create_texture_with_data(
                &g.queue,
                &w::TextureDescriptor {
                    label: Some("Tiling density noise"),
                    size: w::Extent3d { width: 64, height: 64, depth_or_array_layers: 64 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: w::TextureDimension::D3,
                    format: w::TextureFormat::R8Unorm,
                    usage: w::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                w::util::TextureDataOrder::LayerMajor,
                &data,
            )
            .create_view(&Default::default());
        let filter = |mode| {
            g.device.create_sampler(&w::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                address_mode_w: mode,
                mag_filter: w::FilterMode::Linear,
                min_filter: w::FilterMode::Linear,
                ..Default::default()
            })
        };
        Self {
            layout,
            scatter,
            integrate,
            noise,
            linear: filter(w::AddressMode::ClampToEdge),
            repeat: filter(w::AddressMode::Repeat),
        }
    }
}

struct History {
    uniform: w::Buffer,
    scatter: [w::BindGroup; 2],
    integrate: [w::BindGroup; 2],
    current: usize,
    signature: blake3::Hash,
}
pub(super) struct Grid {
    pub integral: w::TextureView,
    shadow: w::TextureView,
    comparison: w::Sampler,
    size: [u32; 3],
    history: Option<History>,
}

fn texture(g: &Gpu, label: &str, [width, height, depth]: [u32; 3]) -> w::TextureView {
    g.device
        .create_texture(&w::TextureDescriptor {
            label: Some(label),
            size: w::Extent3d { width, height, depth_or_array_layers: depth },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D3,
            format: w::TextureFormat::Rgba16Float,
            usage: w::TextureUsages::STORAGE_BINDING | w::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}
impl Grid {
    pub fn new(
        g: &Gpu,
        size: [u32; 2],
        quality: Quality,
        shadow: w::TextureView,
        comparison: w::Sampler,
    ) -> Self {
        let (mut tile, z) = match quality {
            Quality::Ultra => (5, 96),
            Quality::High => (8, 72),
            Quality::Balanced => (11, 56),
            Quality::Low => (15, 40),
        };
        // Bound transient storage for large offline renders.
        tile = tile.max(size[0].div_ceil(464)).max(size[1].div_ceil(264));
        let [x, y] = size.map(|d| d.div_ceil(tile).max(1));
        let integral = texture(g, "Clear air", [1; 3]);
        Self { integral, shadow, comparison, size: [x, y, z], history: None }
    }
    fn allocate(&self, g: &Gpu, p: &Pipelines) -> History {
        let uniform = g.alloc(
            "Fog volumes",
            w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
            size_of::<Layers>() as u64,
        );
        let pair = [texture(g, "Air A", self.size), texture(g, "Air B", self.size)];
        let bind = |input: &w::TextureView, output: &w::TextureView| {
            gpu::bind(
                g,
                "Fog grid",
                &p.layout,
                &[
                    uniform.as_entire_binding(),
                    T(&self.shadow),
                    S(&self.comparison),
                    T(input),
                    S(&p.linear),
                    T(&p.noise),
                    S(&p.repeat),
                    T(output),
                ],
            )
        };
        let scatter = [bind(&pair[1], &pair[0]), bind(&pair[0], &pair[1])];
        let integrate = [bind(&pair[0], &self.integral), bind(&pair[1], &self.integral)];
        History { uniform, scatter, integrate, current: 0, signature: blake3::hash(&[]) }
    }
    pub fn bytes(&self) -> u64 {
        if self.history.is_none() {
            return 0;
        }
        let [x, y, z] = self.size.map(u64::from);
        x * y * (3 * z + 1) * 8
    }
    pub fn update(
        &mut self,
        g: &Gpu,
        p: &Pipelines,
        scene: &Scene,
        eye: Vec3,
        poses: &HashMap<Id, Pose>,
        active: bool,
    ) -> (usize, bool) {
        if !active && self.history.is_none() {
            return (0, false);
        }
        let env = &scene.environment;
        let air = &env.air;
        let mut parts = vec![];
        for e in scene.entities.iter().filter(|_| active) {
            let Some(m) = &e.mist else { continue };
            let Some(pose) = poses.get(&e.id).filter(|p| p.visible && p.active) else { continue };
            let bound =
                (pose.model.x_axis.length() + pose.model.y_axis.length() + pose.model.z_axis.length()) * 0.5;
            let distance = eye.distance(pose.position()) - bound;
            if distance > air.range * 3. || (m.clear <= 0. && m.density <= 0.) {
                continue;
            }
            let local = Mat4::from_scale(Vec3::splat(2.)) * pose.model.inverse();
            if !local.is_finite() {
                continue;
            }
            let settings = Medium {
                local: local.to_cols_array_2d(),
                tint: m.tint.extend(m.density).into(),
                detail: [
                    m.feather.max(0.001),
                    (m.shape == crate::scene::FogShape::Ellipsoid) as u8 as f32,
                    m.detail,
                    1. / m.scale.max(0.01),
                ],
                velocity: m.velocity.extend(m.clear).into(),
            };
            parts.push((distance, e.id, settings));
        }
        if !active || (!air.enabled && parts.is_empty()) {
            let changed = self.history.take().is_some();
            if changed {
                self.integral = texture(g, "Clear air", [1; 3]);
            }
            return (0, changed);
        }
        // A stable order prevents history resets as the camera passes two
        // adjacent volumes. Prefer those whose bounds are near the eye.
        if parts.len() > LIMIT {
            parts.sort_by(|a, b| a.0.total_cmp(&b.0));
            parts.truncate(LIMIT);
            parts.sort_by_key(|p| p.1);
        }
        let mut data = Layers::zeroed();
        data.controls = [parts.len() as f32, air.history, air.drift.x, air.drift.y];
        for (slot, (_, _, m)) in data.volumes.iter_mut().zip(&parts) {
            *slot = *m;
        }
        let changed = self.history.is_none();
        if changed {
            let [x, y, z] = self.size;
            self.integral = texture(g, "Integrated air", [x, y, z + 1]);
            self.history = Some(self.allocate(g, p));
        }
        let history = self.history.as_mut().unwrap();
        let mut h = blake3::Hasher::new();
        h.update(bytemuck::bytes_of(&data));
        h.update(bytemuck::cast_slice(&[
            air.range,
            air.detail,
            air.scale,
            air.lights,
            env.sun_strength,
            env.fog_density,
            env.fog_falloff,
            env.fog_start,
            env.anisotropy,
            env.shafts,
            env.sky_light,
            env.sun_azimuth,
            env.sun_altitude,
        ]));
        h.update(bytemuck::bytes_of(&env.fog_color));
        h.update(bytemuck::bytes_of(&env.sun_color));
        let signature = h.finalize();
        if signature != history.signature {
            history.signature = signature;
            data.controls[1] = 0.;
        }
        g.queue.write_buffer(&history.uniform, 0, bytemuck::bytes_of(&data));
        (parts.len(), changed)
    }
    pub fn dispatch(&mut self, encoder: &mut w::CommandEncoder, p: &Pipelines, frame: &w::BindGroup) {
        let Some(history) = &mut self.history else { return };
        let [x, y, z] = self.size;
        let i = history.current;
        for (label, pipeline, group, work) in [
            ("Air scattering", &p.scatter, &history.scatter[i], [x.div_ceil(4), y.div_ceil(4), z.div_ceil(4)]),
            ("Air integration", &p.integrate, &history.integrate[i], [x.div_ceil(8), y.div_ceil(8), 1]),
        ] {
            let mut pass = encoder
                .begin_compute_pass(&w::ComputePassDescriptor { label: Some(label), ..Default::default() });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, frame, &[]);
            pass.set_bind_group(1, group, &[]);
            pass.dispatch_workgroups(work[0], work[1], work[2]);
        }
        history.current = 1 - i;
    }
}
