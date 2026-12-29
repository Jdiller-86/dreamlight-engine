//! Two compute passes shared by the interactive swatch and the offline
//! texture cooker. The pipeline cache is local to a single graphics device.
use super::{Graph, Program};
use crate::{
    render::Gpu,
    scene::{Id, resolve},
};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    time::SystemTime,
};
use wgpu::{self as w, BindingResource::TextureView as T, TextureFormat as Format, TextureUsages as Use};

pub struct Images {
    pub nodes: Vec<(Id, RgbaImage)>,
    pub color: RgbaImage,
    pub normal: RgbaImage,
    /// Occlusion, roughness, metal, height.
    pub armh: RgbaImage,
}
struct Source {
    path: PathBuf,
    modified: Option<SystemTime>,
    view: w::TextureView,
}
pub struct Baker {
    gpu: Gpu,
    pipeline: Option<(String, w::ComputePipeline)>,
    finish: w::ComputePipeline,
    sampler: w::Sampler,
    sources: Vec<Source>,
}
fn create(g: &Gpu, src: &str, name: &str) -> Result<w::ComputePipeline> {
    let scope = g.device.push_error_scope(w::ErrorFilter::Validation);
    let module = g.device.create_shader_module(w::ShaderModuleDescriptor {
        label: Some(name),
        source: w::ShaderSource::Wgsl(Cow::Borrowed(src)),
    });
    let p = g.device.create_compute_pipeline(&w::ComputePipelineDescriptor {
        label: Some(name),
        module: &module,
        entry_point: Some(name),
        layout: None,
        compilation_options: Default::default(),
        cache: None,
    });
    if let Some(err) = pollster::block_on(scope.pop()) {
        anyhow::bail!("Surface {name} failed: {err}");
    }
    Ok(p)
}
fn texture(g: &Gpu, size: [u32; 2], format: Format, usage: Use) -> w::Texture {
    g.device.create_texture(&w::TextureDescriptor {
        label: Some("Surface map"),
        size: w::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        format,
        usage,
        dimension: w::TextureDimension::D2,
        mip_level_count: 1,
        sample_count: 1,
        view_formats: &[],
    })
}
fn group(
    g: &Gpu,
    p: &w::ComputePipeline,
    bindings: &[w::BindingResource<'_>],
    atlas: Option<&w::Buffer>,
) -> w::BindGroup {
    let mut entries: Vec<_> = bindings
        .iter()
        .enumerate()
        .map(|(i, r)| w::BindGroupEntry { binding: i as u32, resource: r.clone() })
        .collect();
    if let Some(a) = atlas {
        entries.push(w::BindGroupEntry { binding: 20, resource: a.as_entire_binding() });
    }
    g.device.create_bind_group(&w::BindGroupDescriptor {
        label: Some("Surface inputs"),
        layout: &p.get_bind_group_layout(0),
        entries: &entries,
    })
}
fn dispatch(
    encoder: &mut w::CommandEncoder,
    p: &w::ComputePipeline,
    group: &w::BindGroup,
    width: u32,
    height: u32,
) {
    let mut pass = encoder
        .begin_compute_pass(&w::ComputePassDescriptor { label: Some("Bake material"), timestamp_writes: None });
    pass.set_pipeline(p);
    pass.set_bind_group(0, group, &[]);
    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
}
impl Baker {
    pub fn new(g: &Gpu) -> Result<Self> {
        let finish = create(g, include_str!("../../shaders/surface_finish.wgsl"), "finish")?;
        let sampler = g.device.create_sampler(&w::SamplerDescriptor {
            label: Some("Tileable images"),
            address_mode_u: w::AddressMode::Repeat,
            address_mode_v: w::AddressMode::Repeat,
            min_filter: w::FilterMode::Linear,
            mag_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        Ok(Self { gpu: g.clone(), pipeline: None, finish, sampler, sources: vec![] })
    }
    pub(super) fn reset_inputs(&mut self) {
        self.sources.clear();
    }
    fn load(&mut self, root: &Path, program: &Program) -> Result<()> {
        let g = &self.gpu;
        let mut sources = Vec::new();
        for key in &program.textures {
            let path = resolve(root, key)?;
            let modified = path.metadata()?.modified().ok();
            if let Some(i) =
                self.sources.iter().position(|s| s.path == path && modified.is_some() && s.modified == modified)
            {
                sources.push(self.sources.swap_remove(i));
                continue;
            }
            let data = image::open(&path).with_context(|| format!("Decode {key}"))?.to_rgba8();
            let (w, h) = data.dimensions();
            ensure!(w.max(h) <= g.device.limits().max_texture_dimension_2d, "{key} is too large for this GPU");
            let tex = texture(g, [w, h], Format::Rgba8Unorm, Use::TEXTURE_BINDING | Use::COPY_DST);
            g.queue.write_texture(
                tex.as_image_copy(),
                data.as_raw(),
                w::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None },
                tex.size(),
            );
            sources.push(Source { path, modified, view: tex.create_view(&Default::default()) });
        }
        self.sources = sources;
        if self.pipeline.as_ref().is_none_or(|(source, _)| source != &program.source) {
            let next = create(g, &program.source, "build")?;
            self.pipeline = Some((program.source.clone(), next));
        }
        Ok(())
    }
    pub fn preview(
        &mut self,
        root: &Path,
        key: &str,
        graph: &Graph,
        solo: Option<Id>,
        side: u32,
    ) -> Result<Images> {
        let p = Program::compile(root, key, graph, solo)?;
        self.raster(root, graph, &p, side)
    }
    /// Collect 64² node swatches during the same dispatch as the final
    /// surface. The extra storage is absent from normal bakes.
    pub fn inspect(
        &mut self,
        root: &Path,
        key: &str,
        graph: &Graph,
        solo: Option<Id>,
        side: u32,
    ) -> Result<Images> {
        ensure!(side >= 64, "Use at least 64 pixels for swatch capture");
        let p = Program::build(root, key, graph, solo, true)?;
        self.raster(root, graph, &p, side)
    }
    pub(super) fn raster(
        &mut self,
        root: &Path,
        graph: &Graph,
        program: &Program,
        side: u32,
    ) -> Result<Images> {
        ensure!(side.is_power_of_two() && (32..=4096).contains(&side), "Invalid texture edge");
        self.load(root, program)?;
        let g = &self.gpu;
        let build = &self.pipeline.as_ref().unwrap().1;
        let size = [side; 2];
        let intermediate = || {
            texture(g, size, Format::Rgba16Float, Use::STORAGE_BINDING | Use::TEXTURE_BINDING)
                .create_view(&Default::default())
        };
        let (color, surface) = (intermediate(), intermediate());
        let output =
            [0, 1, 2].map(|_| texture(g, size, Format::Rgba8Unorm, Use::STORAGE_BINDING | Use::COPY_SRC));
        let views = output.each_ref().map(|t| t.create_view(&Default::default()));
        let length = program.swatches.len() as u64 * 64 * 64 * 4;
        let atlas = (length > 0)
            .then(|| g.alloc("Node samples", w::BufferUsages::STORAGE | w::BufferUsages::COPY_SRC, length));
        let mut settings = program.parameters.clone();
        let mut encoder = g.encoder();
        // Split expensive, high-resolution networks into bounded GPU jobs
        // so an interactive viewport can keep submitting work between them.
        let cost = program.weight;
        let strip = ((1 << 27) / side / cost).max(8).next_multiple_of(8).min(side);
        for y in (0..side).step_by(strip as usize) {
            settings[0][2] = y as f32;
            let data = g.buffer("Graph constants", w::BufferUsages::STORAGE, &settings);
            let mut inputs = vec![data.as_entire_binding(), T(&color), T(&surface)];
            if !self.sources.is_empty() {
                inputs.push(w::BindingResource::Sampler(&self.sampler));
                inputs.extend(self.sources.iter().map(|s| T(&s.view)));
            }
            let binding = group(g, build, &inputs, atlas.as_ref());
            dispatch(&mut encoder, build, &binding, side, strip.min(side - y));
            if y + strip < side {
                g.queue.submit([encoder.finish()]);
                g.wait()?;
                encoder = g.encoder();
            }
        }
        let scale = graph.depth_mm * 0.001 * side as f32 / graph.metres;
        let geometry = g.buffer("Relief scale", w::BufferUsages::UNIFORM, &[scale, graph.occlusion, 0., 0.]);
        let finish = group(
            g,
            &self.finish,
            &[T(&color), T(&surface), geometry.as_entire_binding(), T(&views[0]), T(&views[1]), T(&views[2])],
            None,
        );
        dispatch(&mut encoder, &self.finish, &finish, side, side);
        let samples = atlas.map(|atlas| {
            let dst = g.alloc("Read swatches", w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ, length);
            encoder.copy_buffer_to_buffer(&atlas, 0, &dst, 0, length);
            dst
        });
        g.queue.submit([encoder.finish()]);
        let mut nodes = Vec::new();
        if let Some(samples) = samples {
            let buffer = g.read_buffer(&samples)?;
            for (&id, data) in program.swatches.iter().zip(buffer.as_chunks::<{ 64 * 64 * 4 }>().0) {
                nodes.push((id, RgbaImage::from_raw(64, 64, data.to_vec()).unwrap()));
            }
        }
        let read = |t: &w::Texture| -> Result<RgbaImage> {
            RgbaImage::from_raw(side, side, g.read_rgba(t, [0; 2], size)?).context("Truncated surface result")
        };
        Ok(Images { nodes, color: read(&output[0])?, normal: read(&output[1])?, armh: read(&output[2])? })
    }
}
