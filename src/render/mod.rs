//! Native deferred rendering, shared by editor, game and offline capture.
mod air;
mod decal;
mod effects;
mod exposure;
mod gpu;
mod grade;
mod ground_probe;
pub use ground_probe::GroundSample;
mod impressions;
pub mod inspect;
mod plants;
pub mod reflections;
pub mod shaders;
mod shadow_window;
mod temporal;
mod thumbnail;
mod timing;
mod visibility;
pub mod volume;
pub use timing::GpuTimes;
pub(crate) use timing::LiveTimers;
mod frame;
mod texture;
mod world;
use crate::scene::*;
use anyhow::{Result, ensure};
pub use frame::Options;
use frame::{FrameBuffers, Pipelines, Targets, Uniform};
pub use gpu::Gpu;
use std::{path::Path, time::Instant};
use texture::Sky;
pub use texture::TextureCost;
pub use texture::cache::{CookReport, cook, cook_progress};
pub use volume::Progress;
pub use world::{GeometryCost, LightUse, RenderStats, Resources};

pub struct Renderer {
    pub resources: Resources,
    pub stats: RenderStats,
    pub geometry_costs: Option<Vec<GeometryCost>>,
    pub effects: effects::Effects,
    pub generation: u64,
    pipes: Pipelines,
    frame: FrameBuffers,
    visibility: visibility::Visibility,
    batches: [world::Buckets; world::VIEWS],
    sky: Sky,
    targets: Targets,
    mini: Option<thumbnail::Stage>,
    volume: Option<(String, std::sync::Arc<volume::Volume>)>,
    timer: Option<timing::Timer>,
    inspector: std::sync::OnceLock<wgpu::ComputePipeline>,
    inverse_view: glam::Mat4,
    hits: inspect::Hits,
    soil: impressions::SoilCache,
    shadows: frame::ShadowCache,
    history: temporal::History,
    // Drop device and queue handles after all resources that use them.
    pub gpu: Gpu,
}
impl Drop for Renderer {
    fn drop(&mut self) {
        // Window shutdown can happen directly after a non-blocking present.
        let _ = self.gpu.wait();
    }
}
impl Renderer {
    pub fn new(gpu: Gpu, root: &Path, size: [u32; 2], quality: Quality, sky: &str) -> Result<Self> {
        let pipes = Pipelines::new(&gpu);
        let effects = effects::Effects::new(&gpu, &pipes);
        let frame = FrameBuffers::new(&gpu, &pipes.frame, 4 * 1024 * 1024);
        let resources = Resources::new(&gpu, root, &pipes.material, quality.texture_size());
        let sky = Sky::load(&gpu, root, sky)?;
        let targets = Targets::new(&gpu, &pipes, &sky, size, quality);
        Ok(Self {
            gpu,
            resources,
            effects,
            pipes,
            frame,
            visibility: Default::default(),
            batches: Default::default(),
            sky,
            targets,
            geometry_costs: None,
            stats: RenderStats::default(),
            generation: 1,
            mini: None,
            volume: None,
            timer: None,
            inspector: Default::default(),
            inverse_view: glam::Mat4::IDENTITY,
            hits: Default::default(),
            soil: Default::default(),
            shadows: Default::default(),
            history: Default::default(),
        })
    }
    pub fn probes(&self, file: &str) -> Option<&volume::Volume> {
        self.volume.as_ref().filter(|(key, _)| key == file).map(|(_, v)| v.as_ref())
    }
    pub fn reload(&mut self, root: &Path) {
        self.mini = None;
        self.soil = Default::default();
        self.batches = Default::default();
        let blocks = self.resources.use_blocks;
        self.resources =
            Resources::new(&self.gpu, root, &self.pipes.material, self.targets.quality.texture_size());
        self.resources.use_blocks = blocks;
        self.shadows.invalidate();
        self.history.reset();
        self.effects.clear();
        self.visibility = Default::default();
        self.sky.key = "*".into();
        self.volume = None;
    }
    pub fn resize(&mut self, size: [u32; 2], quality: Quality, sky: &str) -> Result<()> {
        ensure!(size.iter().all(|&v| (1..=8192).contains(&v)), "Invalid render size");
        let new_sky = self.sky.key != sky;
        if new_sky {
            self.sky = Sky::load(&self.gpu, &self.resources.root, sky)?;
        }
        if self.targets.quality != quality {
            self.soil = Default::default();
            self.batches = Default::default();
            let blocks = self.resources.use_blocks;
            self.resources =
                Resources::new(&self.gpu, &self.resources.root, &self.pipes.material, quality.texture_size());
            self.resources.use_blocks = blocks;
        }
        if new_sky || self.targets.size != size || self.targets.quality != quality {
            self.visibility = Default::default();
            self.targets = Targets::new(&self.gpu, &self.pipes, &self.sky, size, quality);
            self.shadows.invalidate();
            self.history.reset();
            self.generation += 1;
        }
        Ok(())
    }
    pub fn invalidate_shadows(&mut self) {
        self.shadows.invalidate();
        self.history.reset();
    }
    pub fn reset_history(&mut self) {
        self.history.reset();
    }
    pub fn profile(&mut self, enabled: bool) {
        self.timer = if enabled { timing::Timer::new(&self.gpu) } else { None };
    }
    pub fn read_profile(&self) -> Result<Option<GpuTimes>> {
        self.timer
            .as_ref()
            .map(|t| {
                let mut times = t.read(&self.gpu)?;
                self.visibility.counters(&self.gpu, &mut times)?;
                Ok(times)
            })
            .transpose()
    }
    pub fn size(&self) -> [u32; 2] {
        self.targets.size
    }
    pub fn view(&self) -> &wgpu::TextureView {
        &self.targets.output.view
    }
    pub fn prepare(&mut self, scene: &Scene) -> Result<()> {
        self.resources.sync(&self.gpu, scene, &scene.poses(), 0)
    }
    pub fn encode(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        options: &Options,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<()> {
        let start = Instant::now();
        self.resize(self.size(), options.quality, &scene.environment.sky)?;
        let mut poses = scene.poses();
        self.resources.sync(&self.gpu, scene, &poses, options.preview_mask)?;
        let local_depth = scene.entities.iter().any(|e| e.light.as_ref().is_some_and(|l| l.cast_shadows));
        if self.targets.local_depth(&self.gpu, &self.pipes, &self.sky, local_depth) {
            self.invalidate_shadows();
        }
        let walkers = self.resources.walkers(scene, options.time, options.preview_actor, &mut poses);
        if options.hide_scatter != self.resources.hide_scatter {
            self.resources.shadows_dirty = true;
        }
        self.resources.hide_scatter = options.hide_scatter;
        let mut walker_marks = Vec::new();
        let mut taps = vec![];
        self.resources.seat_stands(scene, &poses, &mut walker_marks);
        if scene.soil.footsteps && !options.baking && !options.capture {
            crate::walker::resting_prints(scene, &poses, self.resources.field.as_deref(), &mut walker_marks);
            crate::walker::preview_landings(
                scene,
                &poses,
                self.resources.field.as_deref(),
                0.0..options.time,
                options.preview_actor,
                512,
                |walk, hit| {
                    if walk.pressure > 0. && walker_marks.len() < 4096 {
                        if options.time - hit.time < Touch::SECONDS {
                            taps.push(Touch::new(&hit.mark, hit.time));
                        }
                        walker_marks.push(hit.mark);
                    }
                },
            );
        }
        let pressure =
            self.soil.update(&self.gpu, scene, camera.position, &self.resources, options.baking, &walker_marks);
        if self.resources.shadows_dirty {
            self.shadows.invalidate();
            self.resources.shadows_dirty = false;
        }
        let motion = self.resources.walker_bounds(scene, &poses, &walkers);
        self.shadows.begin(scene, camera, &poses, options, motion, pressure);
        let (mut uniform, mut queue) =
            Uniform::new(scene, camera, options, &self.sky, self.size(), &mut self.shadows);
        if !options.capture && !options.baking {
            let field = self.resources.field.as_deref();
            queue.stats.particles = self.effects.simulate(scene, &poses, camera.position, options.time, field);
            uniform.water_contacts(scene, field, options.time, &taps, self.effects.impulses());
        }
        let light = &scene.illumination;
        if light.enabled && !light.file.is_empty() && !options.baking {
            if self.volume.as_ref().is_none_or(|v| v.0 != light.file) {
                let volume = volume::Volume::load(&self.resources.root, &light.file)?;
                self.volume = Some((light.file.clone(), std::sync::Arc::new(volume)));
                self.history.reset();
            }
            let data = &self.volume.as_ref().unwrap().1;
            uniform.set_volume(light, &data.grid);
            queue.volume = Some(data.clone());
        }
        let captures = queue.volume.as_ref().and_then(|v| v.reflections.as_ref());
        if self.targets.reflections.update(
            &self.gpu,
            &self.pipes.reflections,
            &self.sky,
            &self.resources.root,
            captures,
            &light.reflections,
        )? {
            self.history.reset();
        }
        if !options.baking
            && !options.capture
            && self.targets.grade.update(
                &self.gpu,
                &self.resources.root,
                &scene.post.grade,
                options.grade_split,
            )?
        {
            self.history.reset();
        }
        let air = &scene.environment.air;
        let volumetric = !options.baking
            && !options.capture
            && (air.enabled || scene.entities.iter().any(|e| e.mist.is_some()));
        let (volumes, changed) =
            self.targets.air.update(&self.gpu, &self.pipes.air, scene, camera.position, &poses, volumetric);
        if changed {
            self.targets.reflections.set_air(
                &self.gpu,
                &self.pipes.reflections,
                &self.sky,
                &self.targets.air.integral,
            );
            self.history.reset();
        }
        queue.stats.mist = volumes as u32;
        queue.stats.voxel_bytes = self.targets.air.bytes();
        if queue.stats.voxel_bytes > 0 {
            uniform.air = [air.range, air.detail, 1. / air.scale.max(0.01), air.lights];
        }
        let phase = self.history.sample(scene, camera, options, &mut uniform);
        let motion = phase.is_some() && uniform.temporal[3] > 0.;
        if motion {
            queue.previous_eye = glam::Vec3::from_slice(&uniform.prev_eye);
        }
        queue.previous_plants = if motion { self.history.plants } else { queue.plants };
        self.inverse_view = glam::Mat4::from_cols_array_2d(&uniform.inv_vp);
        queue.buckets = std::mem::take(&mut self.batches);
        queue.solo_light = options.solo_light;
        if local_depth {
            queue.lamp_pixels = options.quality.shadow_size();
        }
        self.resources.queue(scene, &poses, &walkers, &mut queue, options.time, phase.map(|_| &self.history));
        self.soil.submit(&mut queue);
        let mut sub = queue.flatten(&self.resources)?;
        sub.cutouts(&self.resources, &mut queue, options, camera, scene.environment.wind);
        if options.terrain_prepass && !options.baking && !options.capture && options.quality != Quality::Low {
            sub.depth_first(&self.resources, &mut queue.stats);
        }
        self.batches = std::mem::take(&mut queue.buckets);
        if !options.baking {
            self.hits.refresh(&queue);
            self.hits.material_view = options.view == ViewMode::TerrainLayers;
        }
        let mut decals = decal::Plan::prepare(
            &self.gpu,
            &self.resources,
            scene,
            &poses,
            &uniform,
            camera.position,
            &mut queue.stats,
        )?;
        if let Some(costs) = &mut self.geometry_costs {
            *costs = sub.breakdown(&self.resources, &queue, scene);
        }
        if !options.baking {
            self.hits.decals = decals.as_mut().map(|p| std::mem::take(&mut p.hits)).unwrap_or_default();
        }
        self.frame.write(&self.gpu, &self.pipes, uniform, &queue, &sub)?;
        self.visibility.reset();
        if options.occlusion
            && !options.baking
            && !options.capture
            && let Some(k) = &self.pipes.visibility
        {
            self.visibility.prepare(
                &self.gpu,
                k,
                &self.frame,
                &self.targets.depth,
                &self.resources,
                &sub.batches[0],
            );
            if self.timer.is_some() {
                self.visibility.profile(&self.gpu);
            }
        }
        let group = &self.frame.group;
        if let Some(t) = &self.timer {
            t.mark(encoder, 0);
        }
        self.targets.geometry(
            encoder,
            &self.pipes,
            group,
            &self.resources,
            &sub,
            (self.timer.as_ref(), Some(&self.visibility)),
        );
        if let Some(plan) = decals {
            plan.encode(&self.gpu, encoder, &self.pipes.decals, &self.targets, &self.frame, &self.resources);
        }
        if let Some(t) = &self.timer {
            t.mark(encoder, 2);
        }
        if options.baking {
            self.targets.bake(encoder, &self.pipes, group);
            return Ok(());
        }
        self.targets.air.dispatch(encoder, &self.pipes.air, group);
        if let Some(t) = &self.timer {
            t.mark(encoder, 3);
        }
        let ponds = if !options.capture
            && matches!(options.view, ViewMode::Lit | ViewMode::WaterDepth | ViewMode::Exposure)
        {
            self.resources.ponds()
        } else {
            None
        };
        self.targets.lighting(encoder, &self.pipes, group, ponds);
        if options.capture {
            return Ok(());
        }
        if phase.is_some() {
            self.history.plants = queue.plants;
            self.history.poses = poses;
            self.history.walkers = walkers;
            self.history.time = options.time;
        }
        if matches!(options.view, ViewMode::Lit | ViewMode::Exposure) {
            self.effects.encode(&self.gpu, encoder, &self.targets, group);
            self.targets.transparent(encoder, &self.pipes, group, &self.resources, &sub);
        }
        if let Some(t) = &self.timer {
            t.mark(encoder, 4);
        }
        self.targets.post(encoder, &self.pipes, group, phase, scene.post.local_exposure.active(options.view));
        if let Some(t) = &self.timer {
            t.end(encoder);
        }
        queue.stats.light_grid = self.frame.clusters.size;
        queue.stats.light_index_bytes = self.frame.clusters.masks.len() as u64 * 4;
        self.shadows.atlas = queue.atlas;
        self.stats = queue.stats;
        self.stats.cpu_ms = start.elapsed().as_secs_f32() * 1000.;
        Ok(())
    }
    pub fn render(&mut self, scene: &Scene, camera: &Camera, options: &Options) -> Result<()> {
        let mut encoder = self.gpu.encoder();
        self.encode(scene, camera, options, &mut encoder)?;
        self.gpu.queue.submit([encoder.finish()]);
        Ok(())
    }
    pub fn pick(&self, uv: glam::Vec2) -> Result<Id> {
        let pos = (glam::Vec2::from(self.size().map(|x| x as f32))
            * uv.clamp(glam::Vec2::ZERO, glam::Vec2::splat(0.999999)))
        .as_uvec2();
        let bytes = self.gpu.read_rgba(&self.targets.colors[3].tex, pos.to_array(), [1, 1])?;
        Ok(self.hits.decode(u32::from_le_bytes(bytes.try_into().unwrap()) & 0xffffff).0)
    }
    pub fn capture(&self) -> Result<image::RgbaImage> {
        let [w, h] = self.size();
        let bytes = self.gpu.read_rgba(&self.targets.output.tex, [0, 0], [w, h])?;
        Ok(image::RgbaImage::from_raw(w, h, bytes).unwrap())
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        self.capture()?.save(path)?;
        Ok(())
    }
}
