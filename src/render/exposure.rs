//! Edge-aware local exposure. Binning and filtering stay on the GPU, using
//! the exposed log luminance already produced during the bloom downsample.
use super::gpu::{self, Gpu};
use wgpu::{self as w, BindingResource::TextureView as T};

pub(super) struct Kernels {
    layout: w::BindGroupLayout,
    passes: [w::ComputePipeline; 3],
}
impl Kernels {
    pub fn new(g: &Gpu) -> Self {
        let scratch = w::BindingType::Buffer {
            ty: w::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let slots = [
            w::BindingType::Texture {
                sample_type: w::TextureSampleType::Float { filterable: false },
                view_dimension: w::TextureViewDimension::D2,
                multisampled: false,
            },
            scratch,
            scratch,
            w::BindingType::StorageTexture {
                access: w::StorageTextureAccess::WriteOnly,
                format: w::TextureFormat::Rgba16Float,
                view_dimension: w::TextureViewDimension::D3,
            },
        ];
        let entries: Vec<_> = slots
            .iter()
            .enumerate()
            .map(|(i, &ty)| w::BindGroupLayoutEntry {
                binding: i as u32,
                visibility: w::ShaderStages::COMPUTE,
                ty,
                count: None,
            })
            .collect();
        let layout = g.device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some("Local exposure"),
            entries: &entries,
        });
        let descriptors = g.device.create_pipeline_layout(&w::PipelineLayoutDescriptor {
            label: Some("Local exposure"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = gpu::module(g, "Exposure meter", include_str!("../../shaders/exposure.wgsl").into());
        let passes = ["measure", "across", "vertical"].map(|name| {
            g.device.create_compute_pipeline(&w::ComputePipelineDescriptor {
                label: Some(name),
                module: &module,
                entry_point: Some(name),
                layout: Some(&descriptors),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        Self { layout, passes }
    }
}

pub(super) struct Grid {
    pub view: w::TextureView,
    group: w::BindGroup,
    size: [u32; 2],
}
impl Grid {
    pub fn new(g: &Gpu, k: &Kernels, input: &w::TextureView, size: [u32; 2]) -> Self {
        // About 34 tiles vertically at all resolutions. Cap scratch space
        // for very wide film captures. Each column holds 24 exposure stops.
        let step = (size[1] as f32 / 34.).max(8.);
        let size = size.map(|v| ((v as f32 / step).round() as u32).clamp(1, 96));
        let [width, height] = size;
        let texture = g.device.create_texture(&w::TextureDescriptor {
            label: Some("Local exposure"),
            size: w::Extent3d { width, height, depth_or_array_layers: 24 },
            dimension: w::TextureDimension::D3,
            format: w::TextureFormat::Rgba16Float,
            mip_level_count: 1,
            sample_count: 1,
            usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let temp = || g.alloc("Meter scratch", w::BufferUsages::STORAGE, u64::from(width * height * 24 * 16));
        let group = gpu::bind(
            g,
            "Exposure samples",
            &k.layout,
            &[T(input), temp().as_entire_binding(), temp().as_entire_binding(), T(&view)],
        );
        Self { view, group, size }
    }
    pub fn encode(&self, encoder: &mut w::CommandEncoder, k: &Kernels) {
        let [w, h] = self.size;
        let mut pass = encoder.begin_compute_pass(&w::ComputePassDescriptor {
            label: Some("Meter highlights and shadows"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_pipeline(&k.passes[0]);
        pass.dispatch_workgroups(w, h, 1);
        for kernel in &k.passes[1..] {
            pass.set_pipeline(kernel);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(4), 6);
        }
    }
}
