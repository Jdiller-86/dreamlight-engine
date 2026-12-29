//! One scene-independent display pipeline, one resident half-float grade.
//! It replaces the reflection set only during the last color transform,
//! leaving texture slots free on devices with 16 sampled images per stage.
use super::Gpu;
use crate::{
    grade::{Cube, EDGE},
    scene::ColorGrade,
};
use anyhow::Result;
use half::f16;
use std::path::Path;
use wgpu as w;

pub(super) fn layout(gpu: &Gpu) -> w::BindGroupLayout {
    gpu.device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
        label: Some("Display color table"),
        entries: &[5, 6].map(|binding| w::BindGroupLayoutEntry {
            binding,
            visibility: w::ShaderStages::FRAGMENT,
            ty: w::BindingType::Texture {
                sample_type: w::TextureSampleType::Float { filterable: true },
                view_dimension: w::TextureViewDimension::D3,
                multisampled: false,
            },
            count: None,
        }),
    })
}
pub(super) struct Bindings {
    texture: w::Texture,
    pub group: w::BindGroup,
    source: Option<Cube>,
    previous: ColorGrade,
    split: bool,
}
impl Bindings {
    pub fn new(gpu: &Gpu, layout: &w::BindGroupLayout, meter: &w::TextureView) -> Self {
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: Some("Creative grade"),
            size: w::Extent3d { width: EDGE as u32, height: EDGE as u32, depth_or_array_layers: EDGE as u32 },
            format: w::TextureFormat::Rgba16Float,
            dimension: w::TextureDimension::D3,
            mip_level_count: 1,
            sample_count: 1,
            usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let group = gpu.device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("Creative grade"),
            layout,
            entries: &[
                w::BindGroupEntry { binding: 5, resource: w::BindingResource::TextureView(&view) },
                w::BindGroupEntry { binding: 6, resource: w::BindingResource::TextureView(meter) },
            ],
        });
        Self { texture, group, source: None, previous: ColorGrade::default(), split: false }
    }
    pub fn update(&mut self, gpu: &Gpu, root: &Path, grade: &ColorGrade, split: bool) -> Result<bool> {
        if *grade == self.previous && split == self.split {
            return Ok(false);
        }
        grade.validate()?;
        let load = grade.lut != self.previous.lut;
        if load {
            self.source = if grade.lut.is_empty() { None } else { Some(Cube::load(root, &grade.lut)?) };
        }
        if grade.active() && (load || !self.previous.active() || self.previous.curves != grade.curves) {
            let data: Vec<_> = grade
                .table(self.source.as_ref())
                .into_iter()
                .map(|c| c.extend(1.).to_array().map(|v| f16::from_f32(v).to_bits()))
                .collect();
            gpu.queue.write_texture(
                self.texture.as_image_copy(),
                bytemuck::cast_slice(&data),
                w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(8 * EDGE as u32),
                    rows_per_image: Some(EDGE as u32),
                },
                self.texture.size(),
            );
        }
        self.previous.clone_from(grade);
        self.split = split;
        Ok(true)
    }
}
