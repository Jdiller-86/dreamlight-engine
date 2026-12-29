//! Box-projected radiance. Bake once per capture position, then edit the blend
//! distances, bounds and intensities without resampling any HDR faces.
use super::{Gpu, Options, Renderer, gpu, texture::Sky, volume::Progress};
use crate::{project::root_of, scene::*};
use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3, Vec3Swizzles};
use half::f16;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, sync::atomic::Ordering};
use wgpu::{self as w, util::DeviceExt};

// GPU cube face order. The cameras look down -Z at rest. Flip each image
// horizontally once when converting from that basis into sampler coordinates.
const FACES: [(f32, f32); 6] = [(90., 0.), (-90., 0.), (180., 89.999), (180., -89.999), (180., 0.), (0., 0.)];
fn direction(face: usize, q: Vec2) -> Vec3 {
    let (a, b) = (q.x, q.y);
    match face {
        0 => Vec3::new(1., -b, -a),
        1 => Vec3::new(-1., -b, a),
        2 => Vec3::new(a, 1., b),
        3 => Vec3::new(a, -1., -b),
        4 => Vec3::new(a, -b, 1.),
        _ => Vec3::new(-a, -b, -1.),
    }
}

fn project(p: Vec3) -> (usize, Vec2) {
    let a = p.abs();
    if a.x >= a.y && a.x >= a.z {
        if p.x > 0. { (0, -p.zy() / a.x) } else { (1, Vec2::new(p.z, -p.y) / a.x) }
    } else if a.y >= a.z {
        if p.y > 0. { (2, p.xz() / a.y) } else { (3, Vec2::new(p.x, -p.z) / a.y) }
    } else if p.z > 0. {
        (4, Vec2::new(p.x, -p.y) / a.z)
    } else {
        (5, -p.xy() / a.z)
    }
}

struct Cube {
    n: usize,
    colors: Vec<Vec3>,
}
impl Cube {
    fn at(&self, face: usize, x: usize, y: usize) -> Vec3 {
        self.colors[(face * self.n + y) * self.n + x]
    }
    fn down(&self) -> Self {
        let n = self.n / 2;
        let colors = (0..6 * n * n)
            .map(|i| {
                let (f, x, y) = (i / (n * n), 2 * (i % n), 2 * (i / n % n));
                (self.at(f, x, y) + self.at(f, x + 1, y) + self.at(f, x, y + 1) + self.at(f, x + 1, y + 1))
                    * 0.25
            })
            .collect();
        Self { n, colors }
    }
    fn texel(&self, face: usize, x: i32, y: i32) -> Vec3 {
        let n = self.n as i32;
        if x >= 0 && x < n && y >= 0 && y < n {
            return self.at(face, x as usize, y as usize);
        }
        // Bilinear taps straddling an edge belong to a neighbouring face.
        let dir = direction(face, (Vec2::new(x as f32, y as f32) + 0.5) * (2. / n as f32) - 1.);
        let (f, q) = project(dir);
        let t = ((q + 1.) * (0.5 * n as f32)).as_uvec2();
        self.at(f, (t.x as usize).min(self.n - 1), (t.y as usize).min(self.n - 1))
    }
    fn sample(&self, p: Vec3) -> Vec3 {
        let (face, q) = project(p);
        let t = (q + 1.) * (self.n as f32 * 0.5) - 0.5;
        let a = t.floor();
        let (x, y) = (a.x as i32, a.y as i32);
        let top = self.texel(face, x, y).lerp(self.texel(face, x + 1, y), t.x - a.x);
        let bottom = self.texel(face, x, y + 1).lerp(self.texel(face, x + 1, y + 1), t.x - a.x);
        top.lerp(bottom, t.y - a.y)
    }
}

struct Tap {
    local: Vec3,
    level: usize,
    weight: f32,
}

// Split-sum approximation, N=V. Generate the GGX half-vector distribution
// once per mip. The solid angle represented by a sample selects its source LOD.
pub(super) fn ggx_lobe(rough: f32, samples: u32) -> impl Iterator<Item = (Vec3, f32)> {
    let a2 = rough.powi(4);
    (0..samples).filter_map(move |i| {
        let u = (i as f32 + 0.5) / samples as f32;
        let phi = std::f32::consts::TAU * (i.reverse_bits() as f32 * 2.328_306_4e-10);
        let nh2 = (1. - u) / (1. + (a2 - 1.) * u);
        let nl = 2. * nh2 - 1.;
        if nl <= 0. {
            return None;
        }
        let sin = (1. - nl * nl).max(0.).sqrt();
        let local = Vec3::new(phi.cos() * sin, phi.sin() * sin, nl);
        let d = 1. + (a2 - 1.) * nh2;
        let pdf = a2 / (4. * std::f32::consts::PI * d * d);
        Some((local, pdf))
    })
}
fn kernel(rough: f32, edge: usize, samples: u32) -> Vec<Tap> {
    let mut taps = Vec::new();
    let mut weight = 0.;
    for (local, pdf) in ggx_lobe(rough, samples) {
        let nl = local.z;
        let ratio = 6. * (edge * edge) as f32 / (4. * std::f32::consts::PI * pdf * samples as f32);
        let level = (ratio.log2() * 0.5).round().clamp(0., edge.ilog2() as f32) as usize;
        taps.push(Tap { local, level, weight: nl });
        weight += nl;
    }
    for tap in &mut taps {
        tap.weight /= weight;
    }
    taps
}

fn encode(c: Vec3) -> [u16; 4] {
    c.clamp(Vec3::ZERO, Vec3::splat(2048.)).extend(1.).to_array().map(|v| f16::from_f32(v).to_bits())
}
fn filter(base: Cube, progress: &Progress) -> Result<Vec<u8>> {
    let edge = base.n;
    let levels = edge.ilog2() as usize;
    let mut mip = vec![base];
    for i in 0..levels {
        mip.push(mip[i].down());
    }
    let kernels: Vec<_> = (1..=levels)
        .map(|i| {
            kernel(
                i as f32 / levels as f32,
                edge,
                match i {
                    1 => 48,
                    2 => 96,
                    3 => 160,
                    _ => 256,
                },
            )
        })
        .collect();
    let mut bytes = Vec::with_capacity(byte_count(edge));
    for f in 0..6 {
        for (level, image) in mip.iter().enumerate() {
            ensure!(!progress.cancel.load(Ordering::Relaxed), "Lighting bake cancelled");
            let n = image.n;
            let start = bytes.len();
            bytes.resize(start + 8 * n * n, 0u8);
            bytes[start..].par_chunks_exact_mut(8).enumerate().for_each(|(i, pixel)| {
                let c = if level == 0 {
                    image.at(f, i % n, i / n)
                } else {
                    let q = (Vec2::new((i % n) as f32, (i / n) as f32) + 0.5) * (2. / n as f32) - 1.;
                    let normal = direction(f, q).normalize();
                    let (x, y) = normal.any_orthonormal_pair();
                    let mut radiance = Vec3::ZERO;
                    for tap in &kernels[level - 1] {
                        let l = tap.local;
                        let dir = x * l.x + y * l.y + normal * l.z;
                        radiance += mip[tap.level].sample(dir) * tap.weight;
                    }
                    radiance
                };
                pixel.copy_from_slice(bytemuck::bytes_of(&encode(c)));
            });
        }
    }
    Ok(bytes)
}
fn byte_count(n: usize) -> usize {
    6 * 8 * ((4 * n * n - 1) / 3)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Atlas {
    pub file: String,
    pub centers: Vec<Vec3>,
    pub size: u32,
}
impl Atlas {
    pub fn validate(&self, root: &Path) -> Result<()> {
        ensure!(
            (1..=MAX_REFLECTIONS).contains(&self.centers.len())
                && self.centers.iter().all(|p| p.is_finite())
                && matches!(self.size, 32 | 64 | 128 | 256 | 512),
            "Invalid reflection header"
        );
        let size = byte_count(self.size as usize) * self.centers.len();
        ensure!(
            fs::metadata(resolve(root, &self.file)?)?.len() == size as u64,
            "Invalid reflection atlas length"
        );
        Ok(())
    }
    fn read(&self, root: &Path) -> Result<Vec<u8>> {
        self.validate(root)?;
        let data = fs::read(resolve(root, &self.file)?)?;
        ensure!(
            data.len() == byte_count(self.size as usize) * self.centers.len(),
            "Incomplete reflection cache"
        );
        ensure!(
            data.as_chunks::<2>().0.iter().all(|&s| u16::from_le_bytes(s) & 0x7c00 != 0x7c00),
            "Non-finite reflection texel"
        );
        Ok(data)
    }
}

pub(super) fn bake(
    world: &Scene,
    root: &Path,
    progress: &Progress,
    renderer: &mut Renderer,
) -> Result<Option<Atlas>> {
    let light = &world.illumination;
    if light.reflections.is_empty() {
        return Ok(None);
    }
    let size = light.face_size;
    let n = size as usize;
    let mut data = Vec::with_capacity(byte_count(n) * light.reflections.len());
    let options = Options { quality: Quality::Balanced, capture: true, ..Default::default() };
    renderer.resize([size; 2], options.quality, &world.environment.sky)?;
    for (i, c) in light.reflections.iter().enumerate() {
        let mut colors = Vec::with_capacity(6 * n * n);
        for (yaw, pitch) in FACES {
            ensure!(!progress.cancel.load(Ordering::Relaxed), "Lighting bake cancelled");
            let camera = Camera {
                position: c.position,
                yaw,
                pitch,
                near: 0.045,
                far: 256.,
                fov: 90.,
                ..Default::default()
            };
            renderer.render(world, &camera, &options)?;
            let raw = renderer.gpu.read_texels(&renderer.targets.lit.tex, [0, 0], [size; 2], 8)?;
            for row in raw.chunks_exact(n * 8) {
                for rgba in row.as_chunks::<8>().0.iter().rev() {
                    let p: [u16; 4] = bytemuck::pod_read_unaligned(rgba);
                    let rgb = Vec3::from_array([p[0], p[1], p[2]].map(|b| f16::from_bits(b).to_f32()));
                    colors.push(if rgb.is_finite() { rgb.min(Vec3::splat(2048.)) } else { Vec3::ZERO });
                }
            }
        }
        data.extend(filter(Cube { n, colors }, progress)?);
        progress.done.store(light.grid.count() + i + 1, Ordering::Relaxed);
    }
    let key = format!("assets/lighting/{}.dlref", &blake3::hash(&data).to_hex()[..20]);
    let path = root.join(&key);
    fs::create_dir_all(root_of(&path))?;
    ensure!(
        root_of(&path).canonicalize()?.starts_with(root.canonicalize()?),
        "Invalid reflection cache directory"
    );
    if path.exists() {
        ensure!(fs::read(resolve(root, &key)?)? == data, "Reflection cache collision");
    } else {
        atomic_write(&path, &data)?;
    }
    Ok(Some(Atlas { file: key, size, centers: light.reflections.iter().map(|v| v.position).collect() }))
}

#[derive(Clone, Copy, Zeroable, Pod, PartialEq)]
#[repr(C)]
struct Settings {
    dims: [u32; 4],
    boxes: [[[f32; 4]; 2]; MAX_REFLECTIONS],
}
pub(super) struct Bindings {
    pub group: w::BindGroup,
    uniform: w::Buffer,
    atlas: Option<Atlas>,
    grid: w::TextureView,
    view: w::TextureView,
    sampler: w::Sampler,
    current: Settings,
}
impl Bindings {
    fn upload(
        gpu: &Gpu,
        layout: &w::BindGroupLayout,
        sky: &Sky,
        grid: &w::TextureView,
        atlas: Option<&Atlas>,
        bytes: &[u8],
    ) -> Self {
        let size = atlas.map_or(1, |a| a.size);
        let count = atlas.map_or(1, |a| a.centers.len() as u32);
        let texture = gpu.device.create_texture_with_data(
            &gpu.queue,
            &w::TextureDescriptor {
                label: Some("Prefiltered local reflections"),
                size: w::Extent3d { width: size, height: size, depth_or_array_layers: count * 6 },
                mip_level_count: size.ilog2() + 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: w::TextureFormat::Rgba16Float,
                usage: w::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            w::util::TextureDataOrder::LayerMajor,
            bytes,
        );
        let view = texture.create_view(&w::TextureViewDescriptor {
            dimension: Some(w::TextureViewDimension::CubeArray),
            ..Default::default()
        });
        let sampler = gpu.device.create_sampler(&w::SamplerDescriptor {
            label: Some("Reflection filter"),
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            mipmap_filter: w::MipmapFilterMode::Linear,
            address_mode_u: w::AddressMode::Repeat,
            ..Default::default()
        });
        let current = Settings::zeroed();
        let uniform =
            gpu.buffer("Reflection volumes", w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST, &[current]);
        let group = Self::bind(gpu, layout, sky, grid, &uniform, &view, &sampler);
        Self { group, uniform, grid: grid.clone(), atlas: atlas.cloned(), current, view, sampler }
    }
    pub fn set_air(&mut self, gpu: &Gpu, layout: &w::BindGroupLayout, sky: &Sky, grid: &w::TextureView) {
        self.grid = grid.clone();
        self.group = Self::bind(gpu, layout, sky, grid, &self.uniform, &self.view, &self.sampler);
    }
    fn bind(
        gpu: &Gpu,
        layout: &w::BindGroupLayout,
        sky: &Sky,
        grid: &w::TextureView,
        uniform: &w::Buffer,
        view: &w::TextureView,
        sampler: &w::Sampler,
    ) -> w::BindGroup {
        gpu::bind(
            gpu,
            "Reflections",
            layout,
            &[
                uniform.as_entire_binding(),
                w::BindingResource::TextureView(view),
                w::BindingResource::Sampler(sampler),
                w::BindingResource::TextureView(&sky.view),
                w::BindingResource::TextureView(grid),
            ],
        )
    }
    pub fn empty(gpu: &Gpu, layout: &w::BindGroupLayout, sky: &Sky, grid: &w::TextureView) -> Self {
        Self::upload(gpu, layout, sky, grid, None, &[0; 48])
    }
    pub fn update(
        &mut self,
        gpu: &Gpu,
        layout: &w::BindGroupLayout,
        sky: &Sky,
        root: &Path,
        next: Option<&Atlas>,
        boxes: &[ReflectionProbe],
    ) -> Result<bool> {
        let changed = next != self.atlas.as_ref();
        if changed {
            *self = if let Some(atlas) = next {
                let bytes = atlas.read(root)?;
                Self::upload(gpu, layout, sky, &self.grid, Some(atlas), &bytes)
            } else {
                Self::empty(gpu, layout, sky, &self.grid)
            };
        }
        let Some(atlas) = &self.atlas else { return Ok(changed) };
        let mut settings = Settings::zeroed();
        settings.dims[1] = atlas.size.ilog2();
        for (i, &center) in atlas.centers.iter().enumerate() {
            // A moved capture drops out until rebaked. Resizing a box still
            // works live. Preserve cube indices when deleting a middle box.
            if let Some(c) = boxes.iter().find(|b| b.position == center && b.gain > 0.) {
                settings.boxes[i] = [center.extend(c.gain).into(), c.half_size.extend(c.fade.max(0.01)).into()];
                settings.dims[0] = (i + 1) as u32;
            }
        }
        if settings == self.current {
            return Ok(changed);
        }
        gpu.queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&settings));
        self.current = settings;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn faces_and_filter_match_the_gpu_convention() {
        let n = 8;
        let mut colors = vec![];
        for (face, (yaw, pitch)) in FACES.into_iter().enumerate() {
            let c = Camera { yaw, pitch, ..Default::default() };
            for i in 0..n * n {
                let q = (Vec2::new((i % n) as f32, (i / n) as f32) + 0.5) * (2. / n as f32) - 1.;
                let ray = direction(face, q);
                let captured = c.forward() - c.right() * q.x - c.up() * q.y;
                assert!(captured.abs_diff_eq(ray, 0.0001), "{face} {q:?} {ray:?} {captured:?}");
                let (f, p) = project(ray);
                assert_eq!(f, face);
                assert!(p.abs_diff_eq(q, 0.0001));
                colors.push(Vec3::new(0.125, 0.625, 4.5));
            }
        }
        let raw = filter(Cube { n, colors }, &Progress::default()).unwrap();
        assert_eq!(raw.len(), byte_count(n));
        for px in raw.as_chunks::<8>().0 {
            assert_eq!(bytemuck::pod_read_unaligned::<[u16; 4]>(px), encode(Vec3::new(0.125, 0.625, 4.5)));
        }
    }
    #[test]
    fn smoothness_selects_directional_radiance() {
        let n = 16;
        let mut colors = vec![Vec3::ZERO; 6 * n * n];
        colors[..n * n].fill(Vec3::X);
        let raw = filter(Cube { n, colors }, &Progress::default()).unwrap();
        let sample = |offset: usize| f16::from_le_bytes(raw[offset..offset + 2].try_into().unwrap()).to_f32();
        let stride = byte_count(n) / 6;
        assert_eq!(sample(0), 1.);
        assert_eq!(sample(stride), 0.);
        assert!((0.2..0.99).contains(&sample(stride - 8)));
        assert!(sample(stride * 2 - 8) < 0.015);
        assert!(sample(stride * 3 - 8) > 0.01);
    }
}
