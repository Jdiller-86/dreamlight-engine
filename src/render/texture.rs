pub(super) mod cache;
use super::gpu::{Gpu, bind};
use crate::{assets::Maps, scene::resolve};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use half::f16;
use image::{Rgba, RgbaImage, imageops};
use rayon::prelude::*;
use std::{collections::HashMap, path::Path};
use wgpu::{self as w, util::DeviceExt};

#[derive(Clone, Copy, Debug)]
enum Channel {
    Base,
    Normal,
    Surface,
    Emissive,
    Transmission,
}
impl Channel {
    fn source(self, m: &Maps) -> &str {
        match self {
            Self::Base => &m.base,
            Self::Normal => &m.normal,
            Self::Surface => &m.arm,
            Self::Emissive => &m.emissive,
            Self::Transmission => &m.translucency,
        }
    }
    fn fallback(self) -> [u8; 4] {
        match self {
            Self::Normal => [128, 128, 255, 255],
            _ => [255; 4],
        }
    }
    fn srgb(self) -> bool {
        matches!(self, Self::Base | Self::Emissive | Self::Transmission)
    }
}
pub struct ImageBank<'a> {
    pub root: &'a Path,
    pub embedded: &'a HashMap<String, Vec<u8>>,
    pub max_edge: u32,
}
fn size_limit(original: [u32; 2], max: u32) -> [u32; 2] {
    let longest = original[0].max(original[1]);
    if longest <= max {
        original
    } else {
        original.map(|v| ((v as u64 * max as u64 / longest as u64) as u32).max(1))
    }
}
fn resize(img: RgbaImage, wh: [u32; 2]) -> RgbaImage {
    if img.dimensions() == (wh[0], wh[1]) {
        img
    } else {
        imageops::resize(&img, wh[0], wh[1], imageops::FilterType::Triangle)
    }
}
impl ImageBank<'_> {
    fn open(&self, key: &str) -> Result<RgbaImage> {
        let data = if let Some(data) = self.embedded.get(key) {
            image::load_from_memory(data)?
        } else {
            image::open(resolve(self.root, key)?).with_context(|| format!("Decoding {key}"))?
        };
        let dimensions = size_limit([data.width(), data.height()], self.max_edge);
        Ok(resize(data.into_rgba8(), dimensions))
    }
    fn prepare(&self, m: &Maps, ch: Channel) -> Result<RgbaImage> {
        let key = ch.source(m);
        let mut img =
            if key.is_empty() { RgbaImage::from_pixel(1, 1, Rgba(ch.fallback())) } else { self.open(key)? };
        if matches!(ch, Channel::Transmission) {
            if m.transmission_mask.is_empty() {
                for p in img.pixels_mut() {
                    p[3] = 255;
                }
            } else {
                let mask = self.open(&m.transmission_mask)?;
                let dims = [img.width().max(mask.width()), img.height().max(mask.height())];
                img = resize(img, dims);
                let mask = resize(mask, dims);
                for (p, f) in img.pixels_mut().zip(mask.pixels()) {
                    p[3] = f[3];
                }
            }
        }
        if matches!(ch, Channel::Base) && !m.opacity.is_empty() {
            let alpha = self.open(&m.opacity)?;
            if key.is_empty() {
                img = resize(img, [alpha.width(), alpha.height()]);
            }
            let alpha = resize(alpha, [img.width(), img.height()]);
            for (p, a) in img.pixels_mut().zip(alpha.pixels()) {
                p[3] = a[0];
            }
        }
        if matches!(ch, Channel::Surface) {
            if m.height.is_empty() {
                for pixel in img.pixels_mut() {
                    pixel[3] = 128;
                }
            } else {
                let h = self.open(&m.height)?;
                if key.is_empty() {
                    img = resize(img, [h.width(), h.height()]);
                }
                let h = resize(h, [img.width(), img.height()]);
                for (px, src) in img.pixels_mut().zip(h.pixels()) {
                    px[3] = src[0];
                }
            }
            if m.ao.is_empty() {
                for p in img.pixels_mut() {
                    p[0] = 255;
                }
            } else if m.ao != *key {
                let ao = self.open(&m.ao)?;
                if key.is_empty() {
                    img = resize(img, [ao.width(), ao.height()]);
                }
                let ao = resize(ao, [img.width(), img.height()]);
                for (p, a) in img.pixels_mut().zip(ao.pixels()) {
                    p[0] = a[0];
                }
            }
            if m.occlusion_lift > 0 {
                let lift = m.occlusion_lift as u32;
                for p in img.pixels_mut() {
                    p[0] = (lift + (p[0] as u32 * (255 - lift) + 127) / 255) as u8;
                }
            }
        }
        Ok(img)
    }
    fn prepare_array(&self, maps: &[Maps], ch: Channel) -> Result<Prepared> {
        let images: Vec<RgbaImage> = maps.par_iter().map(|m| self.prepare(m, ch)).collect::<Result<_>>()?;
        let width = images.iter().map(|im| im.width()).max().unwrap_or(1);
        let height = images.iter().map(|im| im.height()).max().unwrap_or(1);
        let levels = width.max(height).ilog2() + 1;
        let chunks: Vec<Vec<u8>> = images
            .into_par_iter()
            .zip(maps)
            .map(|(im, m)| -> Result<Vec<u8>> {
                let base = resize(im, [width, height]);
                let area = if matches!(ch, Channel::Surface | Channel::Normal | Channel::Transmission)
                    && !m.opacity.is_empty()
                    && width * height > 1
                {
                    let mask = resize(self.open(&m.opacity)?, [width, height]);
                    Some(mask.pixels().map(|p| p[0]).collect())
                } else {
                    None
                };
                Ok(mip_chain(base, ch.srgb(), matches!(ch, Channel::Base), area))
            })
            .collect::<Result<_>>()?;
        Ok(Prepared {
            size: [width, height],
            levels,
            chunks,
            format: if ch.srgb() { w::TextureFormat::Rgba8UnormSrgb } else { w::TextureFormat::Rgba8Unorm },
        })
    }
    fn prepare_grain(&self, maps: &Maps) -> Result<Prepared> {
        // The detail scan carries shape and local contrast. Its absolute
        // color and exposure belong to the paint layers underneath.
        let (color, (normal, surface)) = rayon::join(
            || self.prepare(maps, Channel::Base),
            || rayon::join(|| self.prepare(maps, Channel::Normal), || self.prepare(maps, Channel::Surface)),
        );
        let (color, normal, surface) = (color?, normal?, surface?);
        let size = size_limit([color.width(), color.height()], self.max_edge.min(1024));
        let color = resize(color, size);
        let mut packed = resize(normal, size);
        let surface = resize(surface, size);
        let luminance = |p: &Rgba<u8>, arm: &Rgba<u8>| {
            let [r, g, b, _] = p.0.map(f32::from);
            // Approximate linear luminance, with a subtle cavity accent.
            (0.2126 * r * r + 0.7152 * g * g + 0.0722 * b * b) * (0.57 + 0.43 * arm[0] as f32 / 255.)
        };
        let light = color.pixels().zip(surface.pixels()).map(|(p, a)| luminance(p, a) as f64).sum::<f64>();
        let avg = (light / (size[0] * size[1]) as f64).max(1.) as f32;
        for ((pixel, p), arm) in packed.pixels_mut().zip(color.pixels()).zip(surface.pixels()) {
            let contrast = (luminance(p, arm) + 1.) / (avg + 1.);
            pixel[2] = (128. + 96. * (contrast - 1.)).round() as u8;
            pixel[3] = arm[1];
        }
        Ok(Prepared {
            size,
            levels: size[0].max(size[1]).ilog2() + 1,
            format: w::TextureFormat::Rgba8Unorm,
            chunks: vec![mip_chain(packed, false, false, None)],
        })
    }
    pub fn grain(&self, gpu: &Gpu, key: &str, costs: &mut Vec<TextureCost>) -> Result<(w::TextureView, u64)> {
        let maps = Maps::from_path(self.root, key)?;
        let data = self.prepare_grain(&maps)?;
        costs.push(data.cost(key, "Grain"));
        Ok(data.upload(gpu))
    }
    pub fn upload(
        &self,
        gpu: &Gpu,
        maps: &[Maps],
        use_cache: bool,
        costs: &mut Vec<TextureCost>,
    ) -> Result<(MaterialViews, u64)> {
        let blocks = use_cache
            && gpu.device.features().contains(w::Features::TEXTURE_COMPRESSION_BC)
            && cache::exists(self.root);
        let prepared: Vec<_> = cache::CHANNELS
            .par_iter()
            .map(|&ch| {
                if blocks && let Some(data) = cache::get(self, maps, ch) {
                    return Ok(data);
                }
                self.prepare_array(maps, ch)
            })
            .collect::<Result<_>>()?;
        for (ch, data) in cache::CHANNELS.into_iter().zip(&prepared) {
            if data.size == [1, 1] {
                continue;
            }
            let kind = match ch {
                Channel::Base => "Albedo",
                Channel::Normal => "Normal",
                Channel::Surface => "Surface",
                Channel::Emissive => "Emission",
                Channel::Transmission => "Transmission",
            };
            let label = maps
                .iter()
                .map(|m| {
                    let source = ch.source(m);
                    if !source.is_empty() {
                        return source;
                    }
                    match ch {
                        Channel::Base => &m.opacity,
                        Channel::Transmission => &m.transmission_mask,
                        Channel::Surface if !m.height.is_empty() => &m.height,
                        _ => &m.ao,
                    }
                })
                .collect::<Vec<_>>()
                .join("  ·  ");
            costs.push(data.cost(&label, kind));
        }
        let (views, memory): (Vec<_>, Vec<_>) = prepared.into_iter().map(|data| data.upload(gpu)).unzip();
        Ok((MaterialViews(views), memory.into_iter().sum()))
    }
}
pub struct MaterialViews(Vec<w::TextureView>);
impl MaterialViews {
    pub fn group(
        &self,
        gpu: &Gpu,
        layout: &w::BindGroupLayout,
        sampler: &w::Sampler,
        grain: Option<&w::TextureView>,
    ) -> w::BindGroup {
        use w::BindingResource::{Sampler as S, TextureView as T};
        // The terrain shader uses the fourth material slot for the detail
        // scan. Switching it in Studio leaves all three layer arrays resident.
        let v = &self.0;
        bind(
            gpu,
            "Material",
            layout,
            &[T(&v[0]), T(&v[1]), T(&v[2]), T(grain.unwrap_or(&v[3])), S(sampler), T(&v[4])],
        )
    }
}
/// Payload size includes all array slices and mip levels, excluding driver padding.
#[derive(Clone, Debug, serde::Serialize)]
pub struct TextureCost {
    pub source: String,
    pub kind: &'static str,
    pub size: [u32; 2],
    pub layers: usize,
    pub levels: u32,
    pub bytes: u64,
    pub original: u64,
    pub compressed: bool,
}
impl Prepared {
    fn cost(&self, source: &str, kind: &'static str) -> TextureCost {
        let layers = self.chunks.len();
        TextureCost {
            source: source.into(),
            kind,
            size: self.size,
            layers,
            levels: self.levels,
            bytes: self.chunks.iter().map(|c| c.len() as u64).sum(),
            original: cache::total_bytes(self.size, 4) as u64 * layers as u64,
            compressed: self.format.is_compressed(),
        }
    }
    fn upload(self, gpu: &Gpu) -> (w::TextureView, u64) {
        let data = self;
        let memory = data.chunks.iter().map(|x| x.len() as u64).sum::<u64>();
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: Some("PBR array"),
            size: w::Extent3d {
                width: data.size[0],
                height: data.size[1],
                depth_or_array_layers: data.chunks.len() as u32,
            },
            mip_level_count: data.levels,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: data.format,
            usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let (bw, bh) = data.format.block_dimensions();
        let stride = data.format.block_copy_size(None).unwrap();
        for (layer, chunk) in data.chunks.iter().enumerate() {
            let [mut width, mut height] = data.size;
            let mut offset = 0;
            for mip_level in 0..data.levels {
                let pitch = width.div_ceil(bw) * stride;
                let size = (pitch * height.div_ceil(bh)) as usize;
                gpu.queue.write_texture(
                    w::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level,
                        origin: w::Origin3d { x: 0, y: 0, z: layer as u32 },
                        aspect: w::TextureAspect::All,
                    },
                    &chunk[offset..offset + size],
                    w::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(pitch), rows_per_image: None },
                    w::Extent3d {
                        width: width.next_multiple_of(bw),
                        height: height.next_multiple_of(bh),
                        depth_or_array_layers: 1,
                    },
                );
                offset += size;
                width = (width / 2).max(1);
                height = (height / 2).max(1);
            }
        }
        let view = texture.create_view(&w::TextureViewDescriptor {
            dimension: Some(w::TextureViewDimension::D2Array),
            ..Default::default()
        });
        (view, memory)
    }
}
struct Prepared {
    size: [u32; 2],
    levels: u32,
    format: w::TextureFormat,
    chunks: Vec<Vec<u8>>,
}

/// Filter straight-alpha plants by visible area. A level stores its original
/// area independently of the coverage correction applied to cutout alpha.
/// This lets each parent combine its four children without double counting.
fn mip_chain(img: RgbaImage, srgb: bool, coverage: bool, aux: Option<Vec<u8>>) -> Vec<u8> {
    let (mut w, mut h) = img.dimensions();
    let mut bytes = img.into_raw();
    let base_count = if coverage { bytes.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128).count() } else { 0 };
    let frac = base_count as f32 / (w * h) as f32;
    let mut opacity = if coverage && base_count < (w * h) as usize {
        Some(bytes.as_chunks::<4>().0.iter().map(|p| p[3]).collect::<Vec<_>>())
    } else {
        aux
    };
    let mut levels = vec![];
    if let Some(mask) = &mut opacity {
        debug_assert_eq!(mask.len(), (w * h) as usize);
        mask.reserve(mask.len() / 2 + 64);
    }
    bytes.reserve(bytes.len() / 2 + 64);
    let mut begin = 0;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let start = bytes.len();
        bytes.resize(start + (nw * nh * 4) as usize, 0);
        let (old, new) = bytes.split_at_mut(start);
        let prev = &old[begin..];
        if let Some(area) = &mut opacity {
            levels.push((begin / 4, w, h, start / 4, nw, nh));
            area.resize(start / 4 + (nw * nh) as usize, 0);
        }
        for y in 0..nh {
            for x in 0..nw {
                let i = ((y * 2 * w + x * 2) * 4) as usize;
                let j = if w == 1 { i } else { i + 4 };
                let row = if h == 1 { 0 } else { w as usize * 4 };
                let o = ((y * nw + x) * 4) as usize;
                if let Some(mask) = &mut opacity {
                    let inputs = [i, j, i + row, j + row];
                    let weights = inputs.map(|k| u32::from(mask[(begin + k) / 4]));
                    let total = weights.iter().sum::<u32>();
                    let alpha = ((total + 2) / 4) as u8;
                    mask[(start + o) / 4] = alpha;
                    if total > 0 {
                        for c in 0..4 {
                            if c == 3 && coverage {
                                new[o + c] = alpha;
                                continue;
                            }
                            let samples = inputs.map(|k| u32::from(prev[k + c]));
                            let v: u32 = samples
                                .into_iter()
                                .zip(weights)
                                .map(|(v, k)| if srgb && c < 3 { v * v * k } else { v * k })
                                .sum();
                            new[o + c] = if srgb && c < 3 {
                                ((v as f32 / total as f32).sqrt() + 0.5) as u8
                            } else {
                                ((v + total / 2) / total) as u8
                            };
                        }
                    }
                } else {
                    for c in 0..4 {
                        let a = prev[i + c] as u32;
                        let b = prev[j + c] as u32;
                        let d = prev[i + c + row] as u32;
                        let e = prev[j + c + row] as u32;
                        new[o + c] = if srgb && c < 3 {
                            (((a * a + b * b + d * d + e * e) as f32 * 0.25).sqrt() + 0.5) as u8
                        } else {
                            ((a + b + d + e + 2) / 4) as u8
                        };
                    }
                }
            }
        }
        if frac > 0. && frac < 0.999 && nw * nh >= 64 {
            let mut hist = [0usize; 256];
            for p in new.as_chunks::<4>().0 {
                hist[p[3] as usize] += 1;
            }
            let mut n = 0;
            let target = (nw as f32 * nh as f32 * frac).round() as usize;
            let mut cutoff = 127;
            for i in (1..256).rev() {
                n += hist[i];
                if n >= target {
                    cutoff = i;
                    break;
                }
            }
            let k = (128. / cutoff as f32).clamp(1., 1.3);
            for p in new.as_chunks_mut::<4>().0 {
                p[3] = (p[3] as f32 * k) as u8;
            }
        }
        w = nw;
        h = nh;
        begin = start;
    }
    // Push the nearest populated ancestor back into empty texels so bilinear
    // taps and block compression see leaf color rather than the empty canvas.
    // The opacity itself is untouched, including on a transparent base level.
    if let Some(mask) = opacity {
        for (offset, w, h, parent, nw, nh) in levels.into_iter().rev() {
            for y in 0..h {
                let start = offset + (w * y) as usize;
                let src = parent + (nw * (y / 2).min(nh - 1)) as usize;
                for x in 0..w {
                    let index = start + x as usize;
                    if mask[index] != 0 {
                        continue;
                    }
                    let source = (src + (x / 2).min(nw - 1) as usize) * 4;
                    bytes.copy_within(source..source + if coverage { 3 } else { 4 }, index * 4);
                }
            }
        }
    }
    bytes
}

pub struct Sky {
    pub view: w::TextureView,
    pub sh: [[f32; 4]; 9],
    pub key: String,
    pub highest_mip: f32,
}
fn basis(d: Vec3) -> [f32; 9] {
    [
        0.282095,
        0.488603 * d.y,
        0.488603 * d.z,
        0.488603 * d.x,
        1.092548 * d.x * d.y,
        1.092548 * d.y * d.z,
        0.315392 * (3. * d.z * d.z - 1.),
        1.092548 * d.x * d.z,
        0.546274 * (d.x * d.x - d.y * d.y),
    ]
}
impl Sky {
    pub fn load(gpu: &Gpu, root: &Path, key: &str) -> Result<Self> {
        use std::f32::consts::{PI, TAU};
        let (mut w, mut h, mut pixels) = if key.is_empty() {
            let (w, h) = (256, 128);
            let pixels = (0..w * h)
                .map(|i| {
                    let y = (PI * ((i / w) as f32 + 0.5) / h as f32).cos();
                    if y < 0. {
                        Vec3::new(0.21, 0.18, 0.14)
                    } else {
                        Vec3::new(1.6, 1.72, 1.8).lerp(Vec3::new(0.17, 0.42, 0.83), y.powf(0.38))
                    }
                })
                .collect::<Vec<_>>();
            (w, h, pixels)
        } else {
            let img = image::open(resolve(root, key)?)?.into_rgb32f();
            ensure!(img.width() <= 8192 && img.height() <= 4096, "Sky exceeds 8192 × 4096");
            (
                img.width(),
                img.height(),
                img.pixels().map(|p| Vec3::from(p.0).clamp(Vec3::ZERO, Vec3::splat(65000.))).collect(),
            )
        };
        let size = w::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let levels = w.max(h).ilog2() + 1;
        let mut mean = 0.;
        let mut omega = 0.;
        for y in 0..h / 2 {
            let sin = (PI * (y as f32 + 0.5) / h as f32).sin();
            for x in 0..w {
                let c = pixels[(y * w + x) as usize];
                mean += c.dot(Vec3::new(0.2126, 0.7152, 0.0722)) * sin;
                omega += sin;
            }
        }
        let scale = omega / mean.max(0.001);
        let mut sh = [Vec3::ZERO; 9];
        for y in 0..h {
            let (sin, cos) = (PI * (y as f32 + 0.5) / h as f32).sin_cos();
            for x in 0..w {
                let c = &mut pixels[(y * w + x) as usize];
                *c = (*c * scale).min(Vec3::splat(96.));
                if x % 4 != 0 || y % 4 != 0 {
                    continue;
                }
                let (s, z) = (TAU * ((x as f32 + 0.5) / w as f32 - 0.5)).sin_cos();
                let d = Vec3::new(s * sin, cos, -z * sin);
                let l = c.min(Vec3::splat(4.)) * sin * (PI * TAU * 16. / (w * h) as f32);
                for (k, v) in basis(d).into_iter().enumerate() {
                    let factor = if k == 0 {
                        1.
                    } else if k < 4 {
                        2. / 3.
                    } else {
                        0.25
                    };
                    sh[k] += l * v * factor;
                }
            }
        }
        let mut data = Vec::with_capacity(w as usize * h as usize * 6);
        for i in 0..levels {
            for p in &pixels {
                data.extend_from_slice(&[f16::from_f32(p.x), f16::from_f32(p.y), f16::from_f32(p.z), f16::ONE]);
            }
            if i + 1 == levels {
                break;
            }
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            for y in 0..nh {
                for x in 0..nw {
                    let j = (2 * y * w + 2 * x) as usize;
                    let k = if w == 1 { j } else { j + 1 };
                    let r = if h == 1 { 0 } else { w as usize };
                    pixels[(y * nw + x) as usize] =
                        (pixels[j] + pixels[k] + pixels[j + r] + pixels[k + r]) * 0.25;
                }
            }
            pixels.truncate((nw * nh) as usize);
            w = nw;
            h = nh;
        }
        let tex = gpu.device.create_texture_with_data(
            &gpu.queue,
            &w::TextureDescriptor {
                label: Some("Sky radiance"),
                size,
                mip_level_count: levels,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: w::TextureFormat::Rgba16Float,
                usage: w::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            w::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&data),
        );
        Ok(Self {
            view: tex.create_view(&Default::default()),
            sh: sh.map(|v| v.extend(0.).to_array()),
            key: key.into(),
            highest_mip: (levels - 1) as f32,
        })
    }
}

#[cfg(test)]
mod channel_tests {
    use super::*;
    #[test]
    fn transparent_neighbors_cannot_darken_leaf_edges() {
        let mut color = RgbaImage::from_pixel(4, 4, Rgba([4, 0, 201, 0]));
        color.put_pixel(1, 0, Rgba([188, 172, 7, 255]));
        let chain = mip_chain(color, true, true, None);
        for (i, pixel) in chain.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(&pixel[..3], &[188, 172, 7], "unexpected color at texel {i}");
            if i < 16 {
                assert_eq!(pixel[3], if i == 1 { 255 } else { 0 });
            }
        }
        assert_eq!(&chain[64..68], &[188, 172, 7, 64]);
        assert_eq!(&chain[80..84], &[188, 172, 7, 16]);
    }
    #[test]
    fn mask_filters_normals_and_surface_channels_without_overwriting_height() {
        let mut arm = RgbaImage::from_pixel(2, 2, Rgba([4, 0, 201, 0]));
        arm.put_pixel(0, 0, Rgba([17, 2, 7, 205]));
        arm.put_pixel(1, 0, Rgba([81, 66, 71, 141]));
        let chain = mip_chain(arm, false, false, Some(vec![192, 64, 0, 0]));
        assert_eq!(&chain[16..], &[33, 18, 23, 189]);
        assert_eq!(&chain[12..16], &[33, 18, 23, 189]);
    }
    #[test]
    fn gltf_uses_only_explicit_occlusion_and_obeys_strength() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let name = "surface_arm_2k.png";
        RgbaImage::from_pixel(2, 2, Rgba([0, 118, 210, 255])).save(root.join(name))?;
        let empty = HashMap::new();
        let bank = ImageBank { root, embedded: &empty, max_edge: 256 };
        let mut maps = Maps { arm: name.into(), ..Default::default() };
        let pixel =
            |maps: &Maps| -> Result<[u8; 4]> { Ok(bank.prepare(maps, Channel::Surface)?.get_pixel(0, 0).0) };
        assert_eq!(pixel(&maps)?, [255, 118, 210, 128]);
        maps.ao = name.into();
        assert_eq!(pixel(&maps)?, [0, 118, 210, 128]);
        maps.occlusion_lift = 128;
        assert_eq!(pixel(&maps)?, [128, 118, 210, 128]);
        let plant = crate::assets::load(
            Path::new("projects/Stillwater"),
            "assets/models/shrub_sorrel_01/shrub_sorrel_01.gltf",
        )?;
        assert!(plant.parts.iter().all(|p| p.material.maps.ao.is_empty()));
        Ok(())
    }
}
