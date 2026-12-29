//! Batch inspection of the actual adaptive ground between vertices.
//! No extra pipeline, dispatch or readback during normal play.
use super::{
    Renderer, gpu,
    shaders::{GEOMETRY, ShaderSet},
};
use anyhow::{Context, Result, ensure};
use glam::Vec2;
use std::sync::OnceLock;
use wgpu as w;

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct GroundSample {
    pub height: f32,
    pub texture_height: f32,
    pub landform: f32,
    pub pressure: f32,
}
pub(super) struct Probe {
    sources: ShaderSet,
    kernel: OnceLock<Result<w::ComputePipeline, String>>,
}
impl Probe {
    pub fn new(sources: &ShaderSet) -> Self {
        Self { sources: sources.clone(), kernel: OnceLock::new() }
    }
    fn pipeline(&self, r: &Renderer) -> Result<&w::ComputePipeline> {
        self.kernel
            .get_or_init(|| {
                let device = &r.gpu.device;
                let errors = device.push_error_scope(w::ErrorFilter::Validation);
                let mut source = self.sources.join(GEOMETRY);
                source.push('\n');
                source.push_str(include_str!("../../shaders/ground_probe.wgsl"));
                let module = gpu::module(&r.gpu, "Landscape probe", source);
                let label = Some("Sample terrain triangles");
                let storage = device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
                    label,
                    entries: &[w::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: w::ShaderStages::COMPUTE,
                        ty: w::BindingType::Buffer {
                            ty: w::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    }],
                });
                let layout = device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
                    label,
                    bind_group_layouts: &[
                        Some(&r.pipes.frame),
                        Some(&r.pipes.material),
                        Some(&r.pipes.material),
                        Some(&storage),
                    ],
                    immediate_size: 0,
                });
                let kernel = device.create_compute_pipeline(&w::ComputePipelineDescriptor {
                    label,
                    layout: Some(&layout),
                    module: &module,
                    entry_point: Some("ground_read"),
                    compilation_options: Default::default(),
                    cache: None,
                });
                if let Some(e) = pollster::block_on(errors.pop()) { Err(e.to_string()) } else { Ok(kernel) }
            })
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))
    }
}
impl Renderer {
    /// World-space XZ coordinates. Uses the most recently submitted frame,
    /// including its camera, resident pressure pages and material mip chains.
    /// Points outside the view use the tessellation they would get if visible.
    pub fn ground_samples(&self, points: &[Vec2]) -> Result<Vec<GroundSample>> {
        if points.is_empty() {
            return Ok(vec![]);
        }
        ensure!(points.len() <= 262144, "At most 262144 ground samples per readback");
        let field = self.resources.field.as_ref().context("No terrain in the current scene")?;
        let extent = field.spec.size * 0.5;
        ensure!(
            points.iter().all(|p| p.is_finite() && p.abs().max_element() <= extent),
            "Sample outside the terrain"
        );
        if !field.spec.detail.geometry {
            return Ok(points
                .iter()
                .map(|&p| GroundSample {
                    height: field.height(p),
                    texture_height: 0.,
                    landform: 0.,
                    pressure: 0.,
                })
                .collect());
        }
        ensure!(self.stats.visible > 0, "Render a visible terrain frame before sampling");
        let kernel = self.pipes.ground_probe.pipeline(self)?;
        let input: Vec<_> = points.iter().map(|p| [p.x, p.y, 0., 0.]).collect();
        let buffer =
            self.gpu.buffer("Ground samples", w::BufferUsages::COPY_SRC | w::BufferUsages::STORAGE, &input);
        let read = self.gpu.alloc(
            "Ground readback",
            w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            buffer.size(),
        );
        let group = self.gpu.device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("Ground samples"),
            layout: &kernel.get_bind_group_layout(3),
            entries: &[w::BindGroupEntry { binding: 5, resource: buffer.as_entire_binding() }],
        });
        let material = self.resources.ground_material();
        let mut encoder = self.gpu.encoder();
        {
            let mut pass = encoder.begin_compute_pass(&w::ComputePassDescriptor::default());
            pass.set_pipeline(kernel);
            pass.set_bind_group(0, &self.frame.group, &[]);
            pass.set_bind_group(1, material, &[]);
            pass.set_bind_group(2, material, &[]);
            pass.set_bind_group(3, &group, &[]);
            pass.dispatch_workgroups((points.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&buffer, 0, &read, 0, buffer.size());
        self.gpu.queue.submit([encoder.finish()]);
        let raw = self.gpu.read_buffer(&read)?;
        raw.as_chunks::<16>()
            .0
            .iter()
            .zip(points)
            .map(|(bytes, p)| {
                let [height, texture_height, landform, pressure]: [f32; 4] =
                    bytemuck::pod_read_unaligned(bytes);
                ensure!(
                    pressure >= -0.00025 && height.is_finite(),
                    "No terrain triangle under {p} (height {height}, pressure {pressure})"
                );
                let pressure = pressure.clamp(0., 1.);
                Ok(GroundSample { height, texture_height, landform, pressure })
            })
            .collect()
    }
}
