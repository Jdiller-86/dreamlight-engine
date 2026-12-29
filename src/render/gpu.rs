use anyhow::{Context, Result, ensure};
use wgpu::{self as w, util::DeviceExt};

#[derive(Clone)]
pub struct Gpu {
    pub device: w::Device,
    pub queue: w::Queue,
    pub info: w::AdapterInfo,
    pub adapter: w::Adapter,
}
impl Gpu {
    pub fn instance() -> w::Instance {
        // Require a native storage-buffer backend by default. In particular,
        // don't load a second, unused GL driver into headless render jobs.
        let mut desc = w::InstanceDescriptor::new_without_display_handle_from_env();
        desc.backends = w::Backends::PRIMARY.with_env();
        w::Instance::new(desc)
    }
    pub async fn new(instance: &w::Instance, surface: Option<&w::Surface<'_>>) -> Result<Self> {
        let adapter = instance
            .request_adapter(&w::RequestAdapterOptions {
                compatible_surface: surface,
                power_preference: w::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .context("No supported graphics adapter. Update your GPU driver.")?;
        let info = adapter.get_info();
        let features = adapter.features()
            & (w::Features::TIMESTAMP_QUERY
                | w::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS
                | w::Features::TEXTURE_COMPRESSION_BC
                | w::Features::INDIRECT_FIRST_INSTANCE);
        let limits = w::Limits::default().using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(&w::DeviceDescriptor {
                label: Some("Dreamlight"),
                required_features: features,
                required_limits: limits,
                ..Default::default()
            })
            .await?;
        Ok(Self { device, queue, info, adapter })
    }
    pub fn headless() -> Result<Self> {
        pollster::block_on(Self::new(&Self::instance(), None))
    }
    pub fn wait(&self) -> Result<()> {
        self.device.poll(w::PollType::wait_indefinitely())?;
        Ok(())
    }
    pub fn buffer<T: bytemuck::Pod>(&self, label: &str, usage: w::BufferUsages, data: &[T]) -> w::Buffer {
        self.device.create_buffer_init(&w::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(data),
            usage,
        })
    }
    pub fn alloc(&self, label: &str, usage: w::BufferUsages, size: u64) -> w::Buffer {
        self.device.create_buffer(&w::BufferDescriptor {
            label: Some(label),
            usage,
            size,
            mapped_at_creation: false,
        })
    }
    pub fn encoder(&self) -> w::CommandEncoder {
        self.device.create_command_encoder(&w::CommandEncoderDescriptor { label: Some("Dreamlight frame") })
    }
    pub fn read_buffer(&self, buffer: &w::Buffer) -> Result<Vec<u8>> {
        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        slice.map_async(w::MapMode::Read, move |status| {
            let _ = tx.send(status);
        });
        self.wait()?;
        rx.recv()??;
        let data = slice.get_mapped_range()?.to_vec();
        buffer.unmap();
        Ok(data)
    }
    pub fn read_rgba(&self, src: &w::Texture, origin: [u32; 2], size: [u32; 2]) -> Result<Vec<u8>> {
        self.read_texels(src, origin, size, 4)
    }
    pub fn read_texels(
        &self,
        src: &w::Texture,
        origin: [u32; 2],
        size: [u32; 2],
        bytes: u32,
    ) -> Result<Vec<u8>> {
        let [width, height] = size;
        ensure!(
            width > 0 && height > 0 && origin[0] + width <= src.width() && origin[1] + height <= src.height(),
            "Capture outside target"
        );
        let pitch = (width * bytes).next_multiple_of(w::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buf = self.alloc(
            "Readback",
            w::BufferUsages::COPY_DST | w::BufferUsages::MAP_READ,
            pitch as u64 * height as u64,
        );
        let mut encoder = self.encoder();
        encoder.copy_texture_to_buffer(
            w::TexelCopyTextureInfo {
                texture: src,
                mip_level: 0,
                origin: w::Origin3d { x: origin[0], y: origin[1], z: 0 },
                aspect: w::TextureAspect::All,
            },
            w::TexelCopyBufferInfo {
                buffer: &buf,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(pitch),
                    rows_per_image: None,
                },
            },
            w::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let padded = self.read_buffer(&buf)?;
        let mut packed = Vec::with_capacity((width * height * bytes) as usize);
        for row in padded.chunks_exact(pitch as usize) {
            packed.extend_from_slice(&row[..(width * bytes) as usize]);
        }
        Ok(packed)
    }
}
pub struct Target {
    pub tex: w::Texture,
    pub view: w::TextureView,
}
impl Target {
    pub fn new(gpu: &Gpu, name: &str, size: [u32; 2], format: w::TextureFormat) -> Self {
        let tex = gpu.device.create_texture(&w::TextureDescriptor {
            label: Some(name),
            size: w::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format,
            usage: w::TextureUsages::RENDER_ATTACHMENT
                | w::TextureUsages::TEXTURE_BINDING
                | w::TextureUsages::COPY_SRC
                | if matches!(format, w::TextureFormat::Rgba16Float | w::TextureFormat::Rgba8Unorm) {
                    w::TextureUsages::COPY_DST
                } else {
                    w::TextureUsages::empty()
                },
            view_formats: if format == w::TextureFormat::Rgba8Unorm {
                &[w::TextureFormat::Rgba8UnormSrgb]
            } else {
                &[]
            },
        });
        let view = tex.create_view(&Default::default());
        Self { tex, view }
    }
    pub fn color(&self, clear: bool) -> Option<w::RenderPassColorAttachment<'_>> {
        Some(w::RenderPassColorAttachment {
            view: &self.view,
            depth_slice: None,
            resolve_target: None,
            ops: w::Operations {
                load: if clear { w::LoadOp::Clear(w::Color::TRANSPARENT) } else { w::LoadOp::Load },
                store: w::StoreOp::Store,
            },
        })
    }
}
pub fn depth(view: &w::TextureView, clear: bool) -> w::RenderPassDepthStencilAttachment<'_> {
    w::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(w::Operations {
            load: if clear { w::LoadOp::Clear(1.) } else { w::LoadOp::Load },
            store: w::StoreOp::Store,
        }),
        stencil_ops: None,
    }
}

#[derive(Clone, Copy)]
pub enum Slot {
    Uniform,
    Storage,
    Float,
    Uint,
    Depth,
    Array,
    Cubes,
    Volume,
    Shadow,
    Sampler,
    Comparison,
}
impl Slot {
    pub(super) fn binding(self) -> w::BindingType {
        use w::{BindingType as B, TextureSampleType as Sample, TextureViewDimension as View};
        let tex = |sample_type, view_dimension| B::Texture { sample_type, view_dimension, multisampled: false };
        let buffer = |ty| B::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
        match self {
            Self::Uniform => buffer(w::BufferBindingType::Uniform),
            Self::Storage => buffer(w::BufferBindingType::Storage { read_only: true }),
            Self::Float => tex(Sample::Float { filterable: true }, View::D2),
            Self::Uint => tex(Sample::Uint, View::D2),
            Self::Depth => tex(Sample::Depth, View::D2),
            Self::Array => tex(Sample::Float { filterable: true }, View::D2Array),
            Self::Volume => tex(Sample::Float { filterable: true }, View::D3),
            Self::Cubes => tex(Sample::Float { filterable: true }, View::CubeArray),
            Self::Shadow => tex(Sample::Depth, View::D2Array),
            Self::Sampler => B::Sampler(w::SamplerBindingType::Filtering),
            Self::Comparison => B::Sampler(w::SamplerBindingType::Comparison),
        }
    }
}
pub fn layout(gpu: &Gpu, name: &str, slots: &[Slot]) -> w::BindGroupLayout {
    let entries: Vec<_> = slots
        .iter()
        .enumerate()
        .map(|(i, &slot)| w::BindGroupLayoutEntry {
            binding: i as u32,
            visibility: w::ShaderStages::VERTEX_FRAGMENT | w::ShaderStages::COMPUTE,
            ty: slot.binding(),
            count: None,
        })
        .collect();
    gpu.device.create_bind_group_layout(&w::BindGroupLayoutDescriptor { label: Some(name), entries: &entries })
}
pub fn bind(
    gpu: &Gpu,
    name: &str,
    layout: &w::BindGroupLayout,
    resources: &[w::BindingResource<'_>],
) -> w::BindGroup {
    let entries: Vec<_> = resources
        .iter()
        .enumerate()
        .map(|(i, r)| w::BindGroupEntry { binding: i as u32, resource: r.clone() })
        .collect();
    gpu.device.create_bind_group(&w::BindGroupDescriptor { label: Some(name), layout, entries: &entries })
}
pub fn module(gpu: &Gpu, name: &str, source: String) -> w::ShaderModule {
    gpu.device.create_shader_module(w::ShaderModuleDescriptor {
        label: Some(name),
        source: w::ShaderSource::Wgsl(source.into()),
    })
}

pub struct Pipeline<'a> {
    pub module: &'a w::ShaderModule,
    pub layouts: &'a [&'a w::BindGroupLayout],
    pub vertices: &'a [Option<w::VertexBufferLayout<'a>>],
    pub colors: &'a [w::TextureFormat],
    pub depth: Option<w::DepthStencilState>,
    pub blend: Option<w::BlendState>,
}
impl Pipeline<'_> {
    pub fn build(&self, gpu: &Gpu, vs: &str, fs: Option<&str>) -> w::RenderPipeline {
        self.build_culled(gpu, vs, fs, None)
    }
    pub fn build_culled(
        &self,
        gpu: &Gpu,
        vs: &str,
        fs: Option<&str>,
        cull_mode: Option<w::Face>,
    ) -> w::RenderPipeline {
        let name = fs.unwrap_or(vs);
        let groups: Vec<_> = self.layouts.iter().copied().map(Some).collect();
        let layout = gpu.device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: Some(name),
            bind_group_layouts: &groups,
            immediate_size: 0,
        });
        let targets: Vec<_> = self
            .colors
            .iter()
            .map(|&format| {
                Some(w::ColorTargetState { format, blend: self.blend, write_mask: w::ColorWrites::ALL })
            })
            .collect();
        gpu.device.create_render_pipeline(&w::RenderPipelineDescriptor {
            label: Some(name),
            layout: Some(&layout),
            vertex: w::VertexState {
                module: self.module,
                entry_point: Some(vs),
                buffers: self.vertices,
                compilation_options: Default::default(),
            },
            primitive: w::PrimitiveState { cull_mode, ..Default::default() },
            fragment: fs.map(|entry| w::FragmentState {
                module: self.module,
                entry_point: Some(entry),
                targets: &targets,
                compilation_options: Default::default(),
            }),
            depth_stencil: self.depth.clone(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
    }
}
