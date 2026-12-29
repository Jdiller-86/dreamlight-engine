//! GPU sample inspection for material debugging, focus picking and terrain rules.
use super::{Renderer, gpu};
use crate::scene::Id;
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3, Vec3Swizzles, Vec4};
use wgpu::{self as w, BindingResource::TextureView as T};

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct DecalHit {
    pub id: Id,
    pub site: Option<crate::scene::Site>,
    pub opacity: f32,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct LightTests {
    pub visible: u32,
    pub candidates: u32,
    /// ID and distance to the origin, before cone, IES and shadow tests.
    pub in_range: Vec<(Id, f32)>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Pixel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lights: Option<LightTests>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decal: Option<DecalHit>,
    pub id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    pub instance: Option<usize>,
    pub site: Option<crate::scene::Site>,
    pub world: Option<Vec3>,
    pub normal: Vec3,
    pub base: Vec3,
    pub roughness: f32,
    pub metal: f32,
    pub transmission: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transmission_color: Option<Vec3>,
    pub occlusion: f32,
    pub radiance: Vec3,
    pub emission: Vec3,
    pub unlit: bool,
    pub motion: Vec2,
    pub ground: Option<Soil>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Soil {
    pub height: f32,
    pub layers: Vec4,
    /// Final GPU weights, including height transitions, banks and coating.
    /// The sum is the fraction of the fragment covered by soil.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rendered: Option<Vec4>,
    pub wetness: f32,
    pub sediment: f32,
    pub water_depth: f32,
    pub biomes: Vec<(Id, String, f32)>,
}

// Hold just the resident Arc and two words per dynamic record. No per-frame
// readback, no second ID render and no extra G-buffer attachment are required.
#[derive(Default)]
pub(super) struct Hits {
    resident: std::sync::Arc<Vec<super::world::Instance>>,
    dynamic: Vec<(Id, u32)>,
    dynamic_slots: Vec<super::world::SlotRun>,
    resident_slots: std::sync::Arc<Vec<super::world::SlotRun>>,
    pub material_view: bool,
    pub decals: Vec<(Id, Option<crate::scene::Site>)>,
}
impl Hits {
    pub fn refresh(&mut self, list: &super::world::DrawList) {
        self.resident = list.resident.clone();
        self.resident_slots.clone_from(&list.resident_slots);
        self.dynamic_slots.clone_from(&list.dynamic_slots);
        self.dynamic.clear();
        self.dynamic.extend(list.dynamic.iter().map(|v| (v.flags[0], v.flags[1])));
    }
    fn slot(&self, one_based: u32) -> Option<String> {
        let i = one_based.checked_sub(1)? as usize;
        let (runs, k) = if i < self.resident.len() {
            (self.resident_slots.as_ref(), i)
        } else {
            (&self.dynamic_slots, i - self.resident.len())
        };
        let (range, name) = runs.get(runs.partition_point(|(range, _)| range.end <= k))?;
        range.contains(&k).then(|| name.to_string())
    }
    pub fn decode(&self, one_based: u32) -> (Id, Option<usize>) {
        let Some(i) = one_based.checked_sub(1).map(|k| k as usize) else {
            return (0, None);
        };
        let (id, point) = if let Some(v) = self.resident.get(i) {
            (v.flags[0], v.flags[1])
        } else {
            self.dynamic.get(i - self.resident.len()).copied().unwrap_or_default()
        };
        (id, point.checked_sub(2).map(|v| v as usize))
    }
}
impl Renderer {
    /// Uses the last submitted geometry pass. The positions include camera
    /// jitter and material displacement. The TerrainLayers view also returns the final shading weights.
    pub fn inspect(&self, uv: Vec2) -> Result<Pixel> {
        ensure!(
            uv.is_finite() && uv.min_element() >= 0. && uv.max_element() <= 1.,
            "Expected normalized coordinates"
        );
        let pipeline = self.inspector.get_or_init(|| {
            let module =
                gpu::module(&self.gpu, "Material probe", include_str!("../../shaders/inspect.wgsl").into());
            self.gpu.device.create_compute_pipeline(&w::ComputePipelineDescriptor {
                label: Some("Inspect pixel"),
                layout: None,
                module: &module,
                entry_point: Some("probe"),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        let res = Vec2::from(self.size().map(|v| v as f32));
        let pos = (uv * res).floor().min(res - 1.);
        let mut input = [[0f32; 4]; 6];
        input[0][..2].copy_from_slice(&pos.to_array());
        let flags = w::BufferUsages::COPY_SRC | w::BufferUsages::STORAGE;
        let buffer = self.gpu.buffer("Probe record", flags, &input);
        let read = self.gpu.alloc(
            "Probe readback",
            w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            buffer.size(),
        );
        let targets = &self.targets;
        let g = &targets.colors;
        let group = gpu::bind(
            &self.gpu,
            "Sample attachments",
            &pipeline.get_bind_group_layout(0),
            &[
                buffer.as_entire_binding(),
                T(&g[0].view),
                T(&g[1].view),
                T(&g[2].view),
                T(&g[3].view),
                T(&targets.depth.view),
                T(&targets.composite.view),
                T(&g[4].view),
            ],
        );
        let mut encoder = self.gpu.encoder();
        {
            let mut compute = encoder.begin_compute_pass(&w::ComputePassDescriptor::default());
            compute.set_pipeline(pipeline);
            compute.set_bind_group(0, &group, &[]);
            compute.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&buffer, 0, &read, 0, buffer.size());
        self.gpu.queue.submit([encoder.finish()]);
        let raw = self.gpu.read_buffer(&read)?;
        let data: [[f32; 4]; 6] = bytemuck::pod_read_unaligned(&raw);
        let [info, base, n, extra, lighting, velocity] = data.map(Vec4::from);
        let ndc = ((pos + 0.5) / res - 0.5) * Vec2::new(2., -2.);
        let world = (info.w < 1.).then(|| self.inverse_view.project_point3(ndc.extend(info.w)));
        let ground = world.and_then(|p| {
            let f = self.resources.field.as_ref()?;
            let q = p.xz();
            if q.abs().max_element() > f.spec.size * 0.5 {
                return None;
            }
            let sample = f.sample(q);
            let biomes = f
                .spec
                .biomes
                .iter()
                .filter_map(|layer| {
                    let a = f.coverage(layer.id, q);
                    (a > 0.0001).then(|| (layer.id, layer.name.clone(), a))
                })
                .collect();
            let rendered = self.hits.material_view.then(|| {
                let rgb = extra.truncate();
                rgb.extend((extra.w - rgb.element_sum()).max(0.))
            });
            Some(Soil {
                height: sample.height,
                layers: sample.weights,
                rendered,
                wetness: sample.wetness,
                sediment: sample.sediment,
                water_depth: f.depth(q),
                biomes,
            })
        });
        let (id, instance) = self.hits.decode(info.x as u32);
        let site = instance.and_then(|i| self.resources.placements(id)?.get(i).map(|p| p.site));
        // Match the three lighting encodings in shaders/common.wgsl.
        // In the coverage view RGB stores two 11-bit index limbs plus
        // pigment and opacity. The receiver retains its usual ID and AO.
        let decal = if self.hits.decals.is_empty() {
            None
        } else {
            let serial = (extra.x as usize) | ((extra.y as usize) << 11);
            serial.checked_sub(1).and_then(|i| self.hits.decals.get(i)).map(|&(id, site)| DecalHit {
                id,
                site,
                opacity: ((extra.z as u32) & 511) as f32 / 511.,
            })
        };
        let light = if decal.is_some() { Vec3::ZERO } else { extra.truncate() };
        let (emission, transmission_color) = if light.y >= 0. {
            (light.max(Vec3::ZERO), None)
        } else if light.x <= 0. {
            (Vec3::ZERO, Some((-light - Vec3::splat(1. / 16384.)).max(Vec3::ZERO)))
        } else {
            let code = light.abs().to_array().map(|v| half::f16::from_f32(v).to_bits().saturating_sub(1024));
            let color = Vec3::from(code.map(|v| ((v / 240) as f32 / 127.).powi(2)));
            let emission = Vec3::from(code.map(|v| (((v % 240) as f32 * (22. / 239.)).exp2() - 1.) / 64.));
            (emission, Some(color))
        };
        let lights = world.filter(|_| self.stats.lights > 0).map(|p| {
            let mut data = LightTests { visible: self.stats.lights, candidates: 0, in_range: Vec::new() };
            let uv = (pos + 0.5) / res;
            for (i, l) in self.stats.light_usage.iter().enumerate() {
                if !self.frame.clusters.includes(uv, p, i) {
                    continue;
                }
                data.candidates += 1;
                let distance = l.position.distance(p);
                if distance < l.range.max(0.001_f32.sqrt()) {
                    data.in_range.push((l.id, distance));
                }
            }
            data.in_range.sort_by(|a, b| a.1.total_cmp(&b.1));
            data
        });
        Ok(Pixel {
            lights,
            id,
            decal,
            slot: self.hits.slot(info.x as u32),
            instance,
            site,
            world,
            ground,
            normal: n.truncate(),
            base: base.truncate(),
            roughness: n.w,
            metal: base.w,
            emission,
            occlusion: extra.w,
            transmission: info.y,
            transmission_color,
            unlit: info.z > 0.,
            radiance: lighting.truncate(),
            motion: velocity.truncate().truncate(),
        })
    }
}
