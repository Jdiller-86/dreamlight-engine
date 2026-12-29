//! Specular environment lighting for the distant sky. The base mip remains
//! sharp for camera rays. Higher mips integrate a microfacet distribution in
//! angle space, independent of the latitude of the reflected direction.
use super::{Gpu, bind};
use crate::render::{gpu, reflections::ggx_lobe};
use glam::Vec3;
use half::f16;
use std::f32::consts::{PI, TAU};
use wgpu::{
    self as w,
    BindingResource::{Sampler as S, TextureView as T},
};

pub(super) fn filtered(gpu: &Gpu, size: w::Extent3d, colors: &[Vec3]) -> (w::TextureView, f32) {
    let full = size.max_mips(w::TextureDimension::D2);
    // The widest lobe still needs directional information. Do not squeeze
    // an entire hemisphere into the single coarsest texel of an ordinary mip chain.
    let last = full.saturating_sub(5).max(1).min(full - 1);
    let make = |name, count| {
        gpu.device.create_texture(&w::TextureDescriptor {
            label: Some(name),
            size,
            mip_level_count: count,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Rgba16Float,
            usage: w::TextureUsages::COPY_DST
                | w::TextureUsages::COPY_SRC
                | w::TextureUsages::STORAGE_BINDING
                | w::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
    };
    let source = make("Sky solid angle pyramid", full);
    let mut data = Vec::with_capacity(colors.len());
    for (y, row) in colors.chunks(size.width as usize).enumerate() {
        let elevation = (PI * (y as f32 + 0.5) / size.height as f32).cos();
        let amount = crate::terrain::smooth(-0.14, 0.01, elevation);
        for &c in row {
            data.push((c * amount).extend(amount).to_array().map(|x| f16::from_f32(x).to_bits()));
        }
    }
    gpu.queue.write_texture(
        source.as_image_copy(),
        bytemuck::cast_slice(&data),
        w::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.width * 8), rows_per_image: None },
        size,
    );
    let output = make("GGX filtered sky", last + 1);
    let module = gpu::module(gpu, "Sky integration", include_str!("../../../shaders/sky_filter.wgsl").into());
    let pipeline = |name| {
        gpu.device.create_compute_pipeline(&w::ComputePipelineDescriptor {
            label: Some(name),
            layout: None,
            module: &module,
            entry_point: Some(name),
            compilation_options: Default::default(),
            cache: None,
        })
    };
    let reduce = pipeline("reduce");
    let filter = pipeline("convolve");
    let sampler = gpu.device.create_sampler(&w::SamplerDescriptor {
        label: Some("Wrapped sky samples"),
        address_mode_u: w::AddressMode::Repeat,
        min_filter: w::FilterMode::Linear,
        mag_filter: w::FilterMode::Linear,
        mipmap_filter: w::MipmapFilterMode::Linear,
        ..Default::default()
    });
    let mut encoder = gpu.encoder();
    encoder.copy_texture_to_texture(source.as_image_copy(), output.as_image_copy(), size);
    let level = |texture: &w::Texture, i: u32| {
        texture.create_view(&w::TextureViewDescriptor {
            base_mip_level: i,
            mip_level_count: Some(1),
            ..Default::default()
        })
    };
    let mut run = |p: &w::ComputePipeline, i: u32, resources: &[w::BindingResource<'_>]| {
        let group = bind(gpu, "Sky integration", &p.get_bind_group_layout(0), resources);
        let mut pass = encoder.begin_compute_pass(&w::ComputePassDescriptor::default());
        pass.set_pipeline(p);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(
            (size.width >> i).max(1).div_ceil(8),
            (size.height >> i).max(1).div_ceil(8),
            1,
        );
    };
    for i in 1..full {
        run(&reduce, i, &[T(&level(&source, i - 1)), T(&level(&source, i))]);
    }
    let view = source.create_view(&Default::default());
    let density = (size.width * size.height) as f32 / (PI * TAU);
    for i in 1..=last {
        let count = match i {
            1 => 24,
            2 => 48,
            3 => 96,
            _ => 256,
        };
        let rough = (i as f32 / last as f32).powf(1.5);
        let taps: Vec<_> = ggx_lobe(rough, count)
            .map(|(dir, pdf)| {
                let lod = 0.5 * (density / (count as f32 * pdf)).log2();
                dir.extend(lod).to_array()
            })
            .collect();
        let samples = gpu.buffer("GGX directions", w::BufferUsages::STORAGE, &taps);
        run(&filter, i, &[T(&view), T(&level(&output, i)), S(&sampler), samples.as_entire_binding()]);
    }
    gpu.queue.submit([encoder.finish()]);
    (output.create_view(&Default::default()), last as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    #[test]
    #[ignore = "requires a graphics device"]
    fn hemispheres_preserve_radiance_across_the_horizon_and_wrap_longitude() -> Result<()> {
        let gpu = Gpu::headless()?;
        // Neither dimension is a power of two. Oxide blue on one side of
        // the wrap should still illuminate the other at high roughness.
        let size = w::Extent3d { width: 259, height: 131, depth_or_array_layers: 1 };
        let colors: Vec<_> = (0..size.width * size.height)
            .map(|i| Vec3::new(1., 0.25, if i % size.width < 15 { 4. } else { 0. }))
            .collect();
        let (view, last) = filtered(&gpu, size, &colors);
        for i in [0, last as u32] {
            let extent = size.mip_level_size(i, w::TextureDimension::D2);
            let tmp = gpu.device.create_texture(&w::TextureDescriptor {
                label: Some("Sky test readback"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: w::TextureFormat::Rgba16Float,
                usage: w::TextureUsages::COPY_DST | w::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let mut encoder = gpu.encoder();
            let mut image = view.texture().as_image_copy();
            image.mip_level = i;
            encoder.copy_texture_to_texture(image, tmp.as_image_copy(), extent);
            gpu.queue.submit([encoder.finish()]);
            let raw = gpu.read_texels(&tmp, [0, 0], [extent.width, extent.height], 8)?;
            let values: Vec<_> = raw
                .as_chunks::<8>()
                .0
                .iter()
                .map(|pixel| {
                    let rgba: [u16; 4] = bytemuck::pod_read_unaligned(pixel);
                    rgba.map(|v| f16::from_bits(v).to_f32())
                })
                .collect();
            assert!(values.iter().all(|[r, g, b, a]| *a >= 0.
                && *a <= 1.
                && b.is_finite()
                && (r - a).abs() < 0.002
                && (g - 0.25 * a).abs() < 0.002));
            let at = |x: u32, y: u32| values[(y * extent.width + x) as usize];
            let far = at(extent.width - 1, extent.height / 3);
            if i == 0 {
                assert_eq!(far[2], 0.);
            } else {
                assert!(far[2] > 0.06, "Lost reflected light across seam: {far:?}");
                let mut covered = 1.;
                for y in 0..extent.height {
                    let a = at(0, y)[3];
                    assert!(a <= covered + 0.015);
                    covered = a;
                }
                assert!(at(0, 0)[3] > 0.94 && covered < 0.07);
                assert!(at(0, extent.height / 2)[3] > 0.25);
                assert!(at(0, extent.height / 2 - 1)[3] < 0.79);
            }
        }
        Ok(())
    }
}
