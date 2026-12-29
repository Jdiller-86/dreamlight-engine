//! The offline pass samples six HDR views at each probe. It separates
//! reflected radiance from a directional sky visibility function, so ambient
//! sky intensity can still change without scaling the baked light bounce.
use super::{Gpu, Options, Renderer};
use crate::{project::root_of, scene::*};
use anyhow::{Context, Result, ensure};
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3, Vec4};
use half::f16;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, Zeroable, Pod)]
#[repr(C)]
pub struct Probe {
    pub position: [f32; 4],
    // RGB is first-order radiance with Lambert convolution applied. Alpha
    // represents unobstructed sky in the same basis.
    pub sh: [[f32; 4]; 4],
    pub positive: [f32; 4],
    pub negative: [f32; 4],
}

#[derive(Serialize, Deserialize)]
pub struct Volume {
    pub version: u32,
    pub grid: ProbeGrid,
    pub probes: Vec<Probe>,
    pub signature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflections: Option<super::reflections::Atlas>,
}
impl Volume {
    pub fn load(root: &Path, key: &str) -> Result<Self> {
        let p = resolve(root, key)?;
        ensure!(fs::metadata(&p)?.len() < 64 * 1024 * 1024, "Probe table too large");
        let v: Self = serde_json::from_slice(&fs::read(p)?).context("Reading probe lighting")?;
        v.grid.validate()?;
        ensure!(v.version == 1 && v.probes.len() == v.grid.count(), "Invalid probe table");
        ensure!(
            bytemuck::cast_slice::<Probe, f32>(&v.probes).iter().all(|x| x.is_finite()),
            "Invalid probe coefficients"
        );
        if let Some(atlas) = &v.reflections {
            atlas.validate(root)?;
        }
        Ok(v)
    }
    pub fn save(&self, root: &Path) -> Result<String> {
        let bytes = serde_json::to_vec(self)?;
        let hash = blake3::hash(&bytes).to_hex();
        let key = format!("assets/lighting/{}.dlgi", &hash[..20]);
        let p = root.join(&key);
        fs::create_dir_all(root_of(&p))?;
        ensure!(root_of(&p).canonicalize()?.starts_with(root.canonicalize()?), "Invalid light cache directory");
        if p.exists() {
            ensure!(fs::read(resolve(root, &key)?)? == bytes, "Light cache collision");
        } else {
            atomic_write(&p, &bytes)?;
        }
        Ok(key)
    }
}

/// Fingerprint the static scene inputs, excluding the view and the bake output.
/// Changes to external texture bytes require an explicit rebake.
pub fn signature(s: &Scene) -> String {
    let mut w = s.clone();
    w.entities.retain(|e| !e.body.as_ref().is_some_and(|b| b.motion != MotionType::Static));
    let data = serde_json::to_vec(&(&w.illumination.grid, &w.entities, &w.terrain, &w.environment))
        .unwrap_or_default();
    let mut hash = blake3::Hasher::new();
    hash.update(&data);
    if !s.illumination.reflections.is_empty() {
        hash.update(&s.illumination.face_size.to_le_bytes());
        for c in &s.illumination.reflections {
            hash.update(bytemuck::bytes_of(&c.position.to_array()));
        }
    }
    hash.finalize().to_hex().to_string()
}
#[derive(Clone, Default)]
pub struct Progress {
    pub done: Arc<AtomicUsize>,
    pub cancel: Arc<AtomicBool>,
}
impl Progress {
    pub fn current(&self) -> usize {
        self.done.load(Ordering::Relaxed)
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

const FACES: [(f32, f32); 6] = [(90., 0.), (0., 89.999), (180., 0.), (-90., 0.), (0., -89.999), (0., 0.)];

fn directions(res: u32) -> [Vec<(Vec3, f32)>; 6] {
    FACES.map(|(yaw, pitch)| {
        let c = Camera { fov: 90., pitch, yaw, ..Default::default() };
        (0..res * res)
            .map(|i| {
                let uv = (Vec2::new((i % res) as f32, (i / res) as f32) + Vec2::splat(0.5)) / res as f32;
                let q = uv * 2. - Vec2::ONE;
                let solid = (1. + q.length_squared()).powf(-1.5);
                ((c.forward() + c.right() * q.x - c.up() * q.y).normalize(), solid)
            })
            .collect()
    })
}

#[derive(Default)]
struct Integral {
    sh: [Vec4; 4],
    weight: f32,
    depth: [f32; 6],
    close: f32,
}
impl Integral {
    fn face(&mut self, pixels: &[u8], dirs: &[(Vec3, f32)], face: usize, grid: &ProbeGrid) {
        let mut w = 0.;
        for (texel, &(d, f)) in pixels.as_chunks::<8>().0.iter().zip(dirs) {
            let channel = |i: usize| f16::from_le_bytes([texel[i * 2], texel[i * 2 + 1]]).to_f32();
            let depth = channel(3);
            if !depth.is_finite() {
                continue;
            }
            let sky = depth < 0.;
            let mut light = if sky {
                Vec4::W
            } else {
                let c = Vec3::new(channel(0), channel(1), channel(2)).max(Vec3::ZERO);
                (c * (grid.clamp / c.max_element().max(grid.clamp))).extend(0.)
            };
            if !light.is_finite() {
                light = Vec4::ZERO;
            }
            light *= f;
            self.sh[0] += light;
            self.sh[1] += light * (2. * d.x);
            self.sh[2] += light * (2. * d.y);
            self.sh[3] += light * (2. * d.z);
            self.weight += f;
            let reach = if sky { grid.range } else { depth };
            let strong = f.powi(5);
            self.depth[face] += strong * reach.min(grid.step.max_element() * 3.);
            w += strong;
            if reach < 0.18 {
                self.close += f;
            }
        }
        self.depth[face] /= w.max(0.0001);
    }
    fn finish(self, p: Vec3) -> Probe {
        let quality = (1. - self.close / self.weight.max(0.0001) * 2.5).clamp(0.05, 1.);
        Probe {
            position: p.extend(quality).into(),
            sh: self.sh.map(|a| (a / self.weight.max(0.0001)).to_array()),
            positive: [self.depth[0], self.depth[1], self.depth[2], 0.],
            negative: [self.depth[3], self.depth[4], self.depth[5], 0.],
        }
    }
}

/// One diffuse bounce from the static scene. A separate renderer keeps the
/// editor interactive and prevents editor overlays from contaminating a bake.
pub fn bake(scene: &Scene, root: &Path, progress: &Progress) -> Result<Volume> {
    scene.validate()?;
    let grid = scene.illumination.grid.clone();
    let mut world = scene.clone();
    world.illumination.file.clear();
    world.illumination.enabled = false;
    world.post.temporal = false;
    world.post.ao = 0.;
    world.environment.fog_density = 0.;
    world.environment.wind = 0.;
    world.environment.shafts = 0.;
    world.environment.shadow_distance = grid.range.clamp(20., 95.);
    for e in &mut world.entities {
        e.emitter = None;
        if e.body.as_ref().is_some_and(|b| b.motion != MotionType::Static) {
            e.active = false;
        }
        if let Some(l) = &mut e.light {
            l.flicker = 0.;
        }
    }
    let size = [grid.resolution; 2];
    let options = Options { quality: Quality::Balanced, baking: true, ..Default::default() };
    let mut renderer = Renderer::new(Gpu::headless()?, root, size, options.quality, &world.environment.sky)?;
    // Local performance caches must not change a saved light field.
    renderer.resources.use_blocks = false;
    renderer.prepare(&world)?;
    let dirs = directions(grid.resolution);
    let mut probes = Vec::with_capacity(grid.count());
    for index in 0..grid.count() {
        let position = grid.position(index, renderer.resources.field.as_deref());
        let mut integral = Integral::default();
        for (face, (yaw, pitch)) in FACES.into_iter().enumerate() {
            ensure!(!progress.cancel.load(Ordering::Relaxed), "Lighting bake cancelled");
            let camera =
                Camera { position, pitch, yaw, near: 0.045, far: grid.range, fov: 90., ..Default::default() };
            renderer.render(&world, &camera, &options)?;
            let texels = renderer.gpu.read_texels(&renderer.targets.lit.tex, [0, 0], size, 8)?;
            integral.face(&texels, &dirs[face], face, &grid);
        }
        probes.push(integral.finish(position));
        progress.done.store(index + 1, Ordering::Relaxed);
    }
    let reflections = super::reflections::bake(&world, root, progress, &mut renderer)?;
    Ok(Volume { version: 1, grid, probes, signature: signature(scene), reflections })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn constant_radiance_and_directional_lobes() {
        let n = 16;
        let grid = ProbeGrid::default();
        let mut sky = Integral::default();
        let mut emitter = Integral::default();
        let mut wall = Integral::default();
        let pixel =
            |x: f32, d: f32| [x, 0., 0., d].map(|v| f16::from_f32(v).to_le_bytes()).concat().repeat(n * n);
        for (i, dirs) in directions(n as u32).iter().enumerate() {
            sky.face(&pixel(0., -1.), dirs, i, &grid);
            emitter.face(&pixel(0.75, 5.), dirs, i, &grid);
            wall.face(&pixel(if i == 0 { 1. } else { 0. }, 2.), dirs, i, &grid);
        }
        let a = sky.finish(Vec3::ZERO);
        let b = emitter.finish(Vec3::ZERO);
        let c = wall.finish(Vec3::ZERO);
        assert!((a.sh[0][3] - 1.).abs() < 1e-4 && a.sh[2][3].abs() < 1e-4);
        assert!((b.sh[0][0] - 0.75).abs() < 1e-4 && b.sh[3][0].abs() < 1e-4);
        assert!(c.sh[1][0] > 0.23 && c.sh[2][0].abs() < 1e-4);
    }
}
