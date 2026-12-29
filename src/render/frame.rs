use super::shadow_window::{self, Window};
use super::{gpu::*, texture::Sky, world::*};
use crate::geometry::Bounds;
use crate::scene::*;
use bytemuck::{Pod, Zeroable};
use glam::{
    Mat4, Vec3,
    camera::rh::{proj::directx, view},
};
use std::collections::HashMap;
use wgpu::{
    self as w,
    BindingResource::{Sampler as S, TextureView as T},
    TextureFormat as F,
};

pub const HDR: F = F::Rgba16Float;
pub const OUTPUT: F = F::Rgba8Unorm;
pub const DEPTH: F = F::Depth32Float;
const MRT: [F; 5] = [F::Rgba8UnormSrgb, HDR, HDR, F::R32Uint, F::Rg16Float];
#[derive(Clone, Debug)]
pub struct Options {
    pub quality: Quality,
    pub view: ViewMode,
    pub selected: Id,
    pub preview_mask: Id,
    /// Model viewer overrides. Each ID requests the corresponding mesh detail level.
    pub preview_lods: Option<[Id; 3]>,
    /// Freeze path actors during ordinary editing or scrub one selected rig.
    pub preview_actor: Option<Id>,
    pub hide_scatter: bool,
    /// Restrict local illumination to one lamp while editing.
    pub solo_light: Option<Id>,
    /// Cull lists of many local lights by screen position and view depth.
    pub clustered_lights: bool,
    /// Retain unchanged tiles in the local shadow atlas between frames.
    pub cache_lamps: bool,
    pub baking: bool,
    pub capture: bool,
    pub grid: bool,
    pub grade_split: bool,
    pub occlusion: bool,
    pub spatial_cutouts: bool,
    /// Draw displaced terrain depth first, then shade visible ground after other geometry.
    pub terrain_prepass: bool,
    pub time: f32,
    pub passage: Option<crate::passage::Passage>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            quality: Quality::High,
            view: ViewMode::Lit,
            selected: 0,
            grid: false,
            grade_split: false,
            occlusion: false,
            spatial_cutouts: true,
            clustered_lights: true,
            cache_lamps: true,
            terrain_prepass: true,
            time: 0.,
            passage: None,
            preview_mask: 0,
            preview_lods: None,
            preview_actor: None,
            hide_scatter: false,
            solo_light: None,
            baking: false,
            capture: false,
        }
    }
}
impl Quality {
    pub fn shadow_size(self) -> u32 {
        match self {
            Self::Ultra => 4096,
            Self::High => 2048,
            Self::Balanced => 1536,
            Self::Low => 1024,
        }
    }
    pub fn texture_size(self) -> u32 {
        match self {
            Self::Ultra => 4096,
            Self::High => 2048,
            Self::Balanced => 1536,
            Self::Low => 1024,
        }
    }
    pub fn rank(self) -> u32 {
        match self {
            Self::Ultra => 3,
            Self::High => 2,
            Self::Balanced => 1,
            Self::Low => 0,
        }
    }
}
type Matrix = [[f32; 4]; 4];
type V = [f32; 4];
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Uniform {
    pub(super) vp: Matrix,
    pub(super) inv_vp: Matrix,
    view: Matrix,
    cascades: [Matrix; 3],
    eye: V,
    sun: V,
    sun_color: V,
    sky: V,
    ground: V,
    fog: V,
    water: V,
    water_color: V,
    weather: V,
    pub(super) resolution: V,
    post: V,
    effects: V,
    lens: V,
    pub(super) modes: [u32; 4],
    splits: V,
    counts: [u32; 4],
    sh: [V; 9],
    pub(super) prev_vp: Matrix,
    pub(super) prev_eye: V,
    pub(super) temporal: V,
    atmosphere: V,
    gi_origin: V,
    gi_step: V,
    gi_dims: [u32; 4],
    land: [u32; 4],
    pages: [[u32; 4]; 16],
    detail_focus: V,
    contact: V,
    grade: V,
    meter: V,
    pub(super) air: V,
    ripples: [[V; 2]; 8],
    lamps: [Matrix; MAX_FACES],
    tiles: [V; MAX_FACES],
    cluster: [u32; 4],
}
impl Uniform {
    pub(super) fn water_contacts(
        &mut self,
        scene: &Scene,
        field: Option<&crate::terrain::Field>,
        time: f32,
        feet: &[Touch],
        drops: &[Touch],
    ) {
        let Some(field) = field else {
            return;
        };
        if field.water.is_none() && !scene.environment.water {
            return;
        }
        let env = &scene.environment;
        let mut count = 0;
        for tap in scene.touches.iter().rev().chain(feet.iter().rev()).chain(drops) {
            let age = time - tap.time;
            if !(0.0..Touch::SECONDS).contains(&age) || !field.contains(tap.center) {
                continue;
            }
            let y = field.water_level(tap.center).unwrap_or(f32::NEG_INFINITY);
            let y = if env.water { y.max(env.water_height) } else { y };
            let depth = y - field.height(tap.center);
            if depth <= 0.0004 {
                continue;
            }
            let travel = (9.81 * depth).sqrt().clamp(0.28, 1.78);
            self.ripples[count] =
                [[tap.center.x, y, tap.center.y, age], [tap.pressure, tap.length, travel, Touch::SECONDS]];
            count += 1;
            if count == self.ripples.len() {
                break;
            }
        }
        self.contact[3] = count as f32;
    }
    pub(super) fn set_volume(&mut self, light: &Illumination, grid: &ProbeGrid) {
        self.gi_origin = grid.origin.extend(light.bounce).into();
        self.gi_step = grid.step.extend(light.sky_occlusion).into();
        self.gi_dims = grid.counts.extend(1).to_array();
        self.atmosphere[3] = light.bias;
    }
    pub fn new(
        scene: &Scene,
        camera: &Camera,
        options: &Options,
        sky: &Sky,
        size: [u32; 2],
        cache: &mut ShadowCache,
    ) -> (Self, DrawList) {
        let [w, h] = size.map(|v| v as f32);
        let env = &scene.environment;
        let post = &scene.post;
        let to_sun = env.to_sun();
        let up = if to_sun.y.abs() > 0.98 { Vec3::Z } else { Vec3::Y };
        let basis = view::look_to_mat4(Vec3::ZERO, -to_sun, up);
        let vp = camera.view_projection(w / h);
        let max = env.shadow_distance.max(if options.preview_lods.is_some() { 0.01 } else { 5. });
        let splits = [max * 0.105, max * 0.35, max];
        let pixels = options.quality.shadow_size() as f32;
        let mut next = 0;
        let cascades = splits.map(|radius| {
            let i = next;
            next += 1;
            if !cache.update[i] || cache.patches[i].is_some() {
                return cache.matrices[i];
            }
            let step = 2. * radius / pixels;
            let center = basis.transform_point3(camera.position);
            let snap = (center / step).round() * step;
            let pad = radius.max(90.) + 65.;
            let light = view::look_to_mat4(basis.inverse().transform_point3(snap) + to_sun * pad, -to_sun, up);
            directx::orthographic(-radius, radius, -radius, radius, 0.05, pad * 2.) * light
        });
        let (s, c) = env.sky_rotation.to_radians().sin_cos();
        let panes = [vp, cascades[0], cascades[1], cascades[2]];
        cache.matrices = cascades;
        let mut list = DrawList::new(camera.position, panes, options.quality, size, cache.update);
        list.shadow_windows(options.quality.shadow_size(), cascades, cache.patches);
        list.plants = cache.plants;
        list.atlas = std::mem::take(&mut cache.atlas);
        list.preview_lods = options.preview_lods;
        list.shade_transparency =
            matches!(options.view, ViewMode::Lit | ViewMode::Exposure) || options.baking || options.capture;
        let meter = &post.local_exposure;
        list.shadow_texel = splits.map(|r| 2. * r / pixels);
        if !options.baking && !options.capture {
            list.limit_shadows(camera, env, splits);
        }
        list.zoom = (0.5359 / (0.5 * camera.fov.to_radians()).tan()).clamp(1., 3.);
        if options.baking {
            list.for_bake();
        }
        let irradiance = env.sun_strength * (1. - env.rain * 0.75) * (to_sun.y * 15.).clamp(0., 1.);
        let data = Self {
            vp: vp.to_cols_array_2d(),
            inv_vp: vp.inverse().to_cols_array_2d(),
            view: camera.view().to_cols_array_2d(),
            cascades: cascades.map(|m| m.to_cols_array_2d()),
            eye: camera.position.extend(options.time).into(),
            sun: to_sun.extend(irradiance).into(),
            sun_color: env.sun_color.extend(env.sky_light).into(),
            sky: [c, s, env.sky_brightness, sky.highest_mip],
            ground: env.ground_color.extend(env.fog_falloff).into(),
            fog: env.fog_color.extend(env.fog_density).into(),
            water: [env.water as u8 as f32, env.water_height, env.wave_strength, env.reflection],
            water_color: env.water_color.extend(env.shafts).into(),
            weather: [env.wind, env.wetness, env.rain, env.snow],
            resolution: [w, h, 1. / w, 1. / h],
            post: [post.exposure.exp2(), post.saturation, post.contrast, post.temperature],
            effects: [post.bloom, post.ao, post.vignette, post.sharpness],
            lens: [
                camera.lens.as_ref().map_or(post.focus, |v| v.focus),
                camera.lens.as_ref().map_or(post.aperture, |v| v.aperture),
                post.fxaa as u8 as f32,
                camera.near,
            ],
            modes: [
                if options.view == ViewMode::Exposure { 0 } else { options.view as u32 },
                post.diffuse as u32,
                post.tonemap as u32,
                options.selected,
            ],
            splits: [splits[0], splits[1], splits[2], pixels.recip()],
            counts: [
                0,
                options.quality.rank(),
                options.grid as u32,
                if options.capture { 2 } else { options.baking as u32 },
            ],
            sh: sky.sh,
            contact: [
                if post.contact_light.enabled
                    && options.quality.rank() >= 2
                    && !options.capture
                    && !options.baking
                {
                    post.contact_light.radius
                } else {
                    0.
                },
                post.contact_light.thickness,
                post.contact_light.strength,
                0.,
            ],
            grade: [
                if post.grade.active() { post.grade.amount } else { 0. },
                if options.grade_split { 0.5 } else { 0. },
                f32::from(meter.active(options.view)),
                f32::from(options.view == ViewMode::Exposure),
            ],
            meter: [meter.shadows, meter.highlights, meter.edges, meter.detail],
            gi_origin: [0.; 4],
            gi_step: [1.; 4],
            gi_dims: [0; 4],
            land: [0; 4],
            pages: Default::default(),
            detail_focus: [0.; 4],
            prev_vp: vp.to_cols_array_2d(),
            prev_eye: camera.position.extend(options.time).into(),
            temporal: [0., 0., 0., -1.],
            air: [0.; 4],
            ripples: Default::default(),
            lamps: Default::default(),
            tiles: Default::default(),
            cluster: [options.clustered_lights as u32, 0, 0, 0],
            atmosphere: [
                env.fog_start.max(0.),
                env.anisotropy.clamp(-0.85, 0.95),
                env.sun_radius.clamp(0., 2.).to_radians().tan(),
                0.,
            ],
        };
        (data, list)
    }
}

/// Stable snapped cascades. Far foliage motion is amortized, scene edits invalidate immediately.
#[derive(Default)]
pub struct ShadowCache {
    pub(super) atlas: Atlas,
    update: [bool; 3],
    matrices: [Mat4; 3],
    centers: [Vec3; 3],
    views: [Option<(Vec3, Vec3, Vec3, f32)>; 3],
    water: bool,
    plants: super::plants::Field,
    pending_plants: [bool; 3],
    ages: [u8; 3],
    sun: Vec3,
    distance: f32,
    wind: f32,
    previous: f32,
    valid: bool,
    casters: Vec<(Id, Mat4, bool)>,
    actors: HashMap<Id, Bounds>,
    patches: [Option<Window>; 3],
}
impl ShadowCache {
    pub fn invalidate(&mut self) {
        self.valid = false;
    }
    pub fn begin(
        &mut self,
        scene: &Scene,
        cam: &Camera,
        poses: &std::collections::HashMap<Id, Pose>,
        options: &Options,
        actors: HashMap<Id, Bounds>,
        pressure: super::impressions::Change,
    ) {
        let plants = super::plants::Field::build(scene, poses, cam.position, options);
        let parted = plants != self.plants;
        let time = options.time;
        let env = &scene.environment;
        let light = env.to_sun();
        let reach = if parted {
            plants.reach(cam.position, light).max(self.plants.reach(cam.position, light))
        } else {
            0.
        };
        self.atlas.begin(time, env.wind);
        if parted {
            for b in [plants.bounds(), self.plants.bounds()].into_iter().flatten() {
                self.atlas.invalidate(b, 0.72);
            }
        }
        self.plants = plants;
        let mut dirty =
            !self.valid || light != self.sun || env.shadow_distance != self.distance || self.wind != env.wind;
        dirty |= self.water != env.water;
        self.water = env.water;
        let basis =
            (!options.baking && !options.capture).then(|| (cam.right(), cam.up(), cam.forward(), cam.fov));
        let mut animated = false;
        let mut region = Bounds::default();
        match pressure {
            super::impressions::Change::None => {}
            super::impressions::Change::Global => dirty = true,
            super::impressions::Change::Local(b) => {
                region = b;
                self.atlas.invalidate(b, 0.02)
            }
        }
        let mut count = 0;
        for e in &scene.entities {
            let Some(m) = &e.mesh else { continue };
            if !m.cast_shadows {
                continue;
            }
            let Some(pose) = poses.get(&e.id) else { continue };
            let state = (e.id, pose.model, pose.visible && pose.active);
            let changed = self.casters.get(count) != Some(&state);
            let bounded = actors.get(&e.id).zip(self.actors.get(&e.id));
            if changed {
                dirty |= bounded.is_none() || self.casters.get(count).is_none_or(|c| c.0 != e.id);
                if self.casters.len() == count {
                    self.casters.push(state);
                } else {
                    self.casters[count] = state;
                }
            }
            if let Some((&next, &old)) = bounded {
                if changed || (state.2 && (time != self.previous || next.min != old.min || next.max != old.max))
                {
                    self.atlas.invalidate(old, 0.65);
                    self.atlas.invalidate(next, 0.65);
                    shadow_window::include(&mut region, old, 0.65);
                    shadow_window::include(&mut region, next, 0.65);
                }
            } else {
                animated |= e.animation.as_ref().is_some_and(|a| a.playing)
                    || e.walker.as_ref().is_some_and(|w| w.playing);
            }
            count += 1;
        }
        dirty |= count != self.casters.len() || (time - self.previous).abs() > 0.25;
        self.casters.truncate(count);
        dirty |= self.actors.len() != actors.len();
        if dirty
            || !options.cache_lamps
            || options.preview_lods.is_some()
            || (animated && time != self.previous)
        {
            self.atlas.discard();
        }
        self.actors = actors;
        self.patches = [None; 3];
        self.sun = light;
        self.distance = env.shadow_distance;
        self.wind = env.wind;
        self.valid = true;
        for i in 0..3 {
            let threshold = MOTION[i] * env.shadow_distance * [0.105, 0.35, 1.][i];
            // Squared chord of the relative rotation bounds the change
            // in any unit ray. Compare against the last actual redraw.
            let turned = match (self.views[i], basis) {
                (Some((a, b, c, f)), Some((x, y, z, g))) => {
                    f != g || 3. - (a.dot(x) + b.dot(y) + c.dot(z)) > TURN * TURN
                }
                (None, None) => false,
                _ => true,
            };
            let moved = self.centers[i].distance_squared(cam.position) > threshold * threshold;
            let interval = if animated { [1, 2, 4] } else { [1, 4, 13] };
            self.ages[i] = self.ages[i].saturating_add(1);
            self.pending_plants[i] |= parted;
            let start = [0., 0.105, 0.35][i] * env.shadow_distance * 0.84;
            self.update[i] = dirty
                || (self.pending_plants[i]
                    && (!parted || reach >= start || self.ages[i] >= interval[i] || time == self.previous))
                || turned
                || moved
                || (self.ages[i] >= interval[i] && self.previous != time && (animated || env.wind > 0.));
            // A local refresh deliberately leaves the camera, foliage age
            // and snapped transform of the last full redraw unchanged.
            if !self.update[i]
                && let Some(window) = Window::project(region, self.matrices[i], options.quality.shadow_size())
            {
                self.update[i] = true;
                if window.pixels() < options.quality.shadow_size().pow(2) / 4 {
                    self.patches[i] = Some(window);
                    continue;
                }
            }
            if self.update[i] {
                self.centers[i] = cam.position;
                self.views[i] = basis;
                self.ages[i] = 0;
                self.pending_plants[i] = false;
            }
        }
        self.previous = time;
    }
}

pub struct FrameBuffers {
    pub(super) uniform: w::Buffer,
    pub(super) instances: w::Buffer,
    joints: w::Buffer,
    lights: w::Buffer,
    pub(super) clusters: clusters::Clusters,
    profiles: Option<w::TextureView>,
    pub(super) visible: w::Buffer,
    cached: std::sync::Weak<Vec<Instance>>,
    impressions: Option<w::TextureView>,
    bearing: Option<w::TextureView>,
    pub(super) ground: w::Buffer,
    stains: Option<w::Buffer>,
    blank_stains: w::Buffer,
    fallback: w::TextureView,
    probes: w::Buffer,
    light_cache: std::sync::Weak<super::volume::Volume>,
    pub group: w::BindGroup,
}
impl FrameBuffers {
    pub fn new(gpu: &Gpu, layout: &w::BindGroupLayout, bytes: u64) -> Self {
        use w::BufferUsages as B;
        let uniform = gpu.alloc("Camera", B::COPY_DST | B::UNIFORM, size_of::<Uniform>() as u64);
        let storage = B::COPY_DST | B::STORAGE;
        let instances = gpu.alloc("Scene objects", storage, bytes);
        let visible = gpu.alloc("Visible indices", storage, bytes.clamp(65536, 16 << 20));
        let probes =
            gpu.alloc("Diffuse probe table", storage, 32768 * size_of::<super::volume::Probe>() as u64);
        let joints = gpu.alloc("Skin palettes", storage, 64 * 65536);
        let lights = gpu.alloc("Local lights", storage, clusters::TABLE_BYTES);
        let ground = gpu.alloc("Empty landscape", storage, 32);
        let blank_stains = gpu.alloc("No contact stains", storage, 16);
        let ground_surface = gpu
            .device
            .create_texture(&w::TextureDescriptor {
                label: Some("Empty terrain maps"),
                size: w::Extent3d::default(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: F::Rgba8Unorm,
                usage: w::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&w::TextureViewDescriptor {
                dimension: Some(w::TextureViewDimension::D2Array),
                ..Default::default()
            });
        let group = bind(
            gpu,
            "Frame",
            layout,
            &[
                uniform.as_entire_binding(),
                instances.as_entire_binding(),
                joints.as_entire_binding(),
                lights.as_entire_binding(),
                visible.as_entire_binding(),
                probes.as_entire_binding(),
                ground.as_entire_binding(),
                T(&ground_surface),
                blank_stains.as_entire_binding(),
                T(&ground_surface),
                T(&ground_surface),
            ],
        );
        Self {
            impressions: None,
            profiles: None,
            bearing: None,
            uniform,
            instances,
            joints,
            lights,
            clusters: Default::default(),
            ground,
            fallback: ground_surface,
            stains: None,
            blank_stains,
            group,
            visible,
            cached: Default::default(),
            probes,
            light_cache: Default::default(),
        }
    }
    pub fn write(
        &mut self,
        gpu: &Gpu,
        pipes: &Pipelines,
        mut data: Uniform,
        draws: &DrawList,
        sub: &Submission,
    ) -> anyhow::Result<()> {
        let bytes: &[u8] = bytemuck::cast_slice(&draws.dynamic);
        let ids: &[u8] = bytemuck::cast_slice(&sub.indices);
        let base = (draws.resident.len() * size_of::<Instance>()) as u64;
        let size = (base + bytes.len() as u64).max(ids.len() as u64);
        let limit = gpu.device.limits().max_storage_buffer_binding_size;
        anyhow::ensure!(
            size <= limit,
            "Instance data would require {size} bytes, GPU supports {limit} per buffer"
        );
        if self.instances.size() < size || self.visible.size() < ids.len() as u64 {
            *self = Self::new(gpu, &pipes.frame, size.next_power_of_two().min(limit));
        }
        anyhow::ensure!(
            draws.joints.len() <= 65536 && draws.lights.len() <= clusters::MAX_LIGHTS,
            "Too many visible skin matrices or lights"
        );
        data.counts[0] = draws.lights.len() as u32;
        if data.cluster[0] != 0 && draws.lights.len() > 12 {
            data.cluster =
                self.clusters.build(&draws.lights, Mat4::from_cols_array_2d(&data.vp), draws.stats.size);
            gpu.queue.write_buffer(
                &self.lights,
                clusters::LAMP_BYTES,
                bytemuck::cast_slice(&self.clusters.masks),
            );
        } else {
            data.cluster = [0; 4];
            self.clusters.clear();
        }
        for (i, face) in draws.local.iter().enumerate() {
            let [x, y, size] = face.tile.map(|v| v as f32);
            let pitch = 1. / draws.lamp_pixels as f32;
            data.lamps[i] = face.vp.to_cols_array_2d();
            data.tiles[i] = [x * pitch, y * pitch, size * pitch, pitch];
        }
        data.land = [draws.ground_index, 0, 0, draws.ground.is_some() as u32];
        data.detail_focus = draws.detail_focus.to_array();
        if let Some((_, cell, table)) = &draws.impressions
            && draws.stats.soil_pages > 0
        {
            data.pages = *table;
            data.land =
                [draws.ground_index, cell.x as u32, cell.y as u32, 2 + u32::from(draws.bearing.is_some())];
        }
        let q = &gpu.queue;
        q.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&data));
        if self.cached.as_ptr() != std::sync::Arc::as_ptr(&draws.resident) {
            if base > 0 {
                q.write_buffer(&self.instances, 0, bytemuck::cast_slice(&draws.resident));
            }
            self.cached = std::sync::Arc::downgrade(&draws.resident);
        }
        if draws.ground.as_ref().is_some_and(|g| g != &self.ground)
            || self.impressions.as_ref() != draws.impressions.as_ref().map(|s| &s.0)
            || self.stains != draws.stains
            || self.bearing != draws.bearing
            || self.profiles != draws.profiles
        {
            self.impressions = draws.impressions.as_ref().map(|s| s.0.clone());
            self.stains = draws.stains.clone();
            self.bearing = draws.bearing.clone();
            self.profiles.clone_from(&draws.profiles);
            if let Some(controls) = &draws.ground {
                self.ground = controls.clone();
            }
            self.group = bind(
                gpu,
                "Frame",
                &pipes.frame,
                &[
                    self.uniform.as_entire_binding(),
                    self.instances.as_entire_binding(),
                    self.joints.as_entire_binding(),
                    self.lights.as_entire_binding(),
                    self.visible.as_entire_binding(),
                    self.probes.as_entire_binding(),
                    self.ground.as_entire_binding(),
                    T(self.impressions.as_ref().unwrap_or(&self.fallback)),
                    self.stains.as_ref().unwrap_or(&self.blank_stains).as_entire_binding(),
                    T(self.bearing.as_ref().unwrap_or(&self.fallback)),
                    T(self.profiles.as_ref().unwrap_or(&self.fallback)),
                ],
            );
        }
        if let Some(v) = &draws.volume
            && self.light_cache.as_ptr() != std::sync::Arc::as_ptr(v)
        {
            q.write_buffer(&self.probes, 0, bytemuck::cast_slice(&v.probes));
            self.light_cache = std::sync::Arc::downgrade(v);
        }
        if !bytes.is_empty() {
            q.write_buffer(&self.instances, base, bytes);
        }
        if !ids.is_empty() {
            q.write_buffer(&self.visible, 0, ids);
        }
        q.write_buffer(&self.joints, 0, bytemuck::cast_slice(&draws.joints));
        if !draws.lights.is_empty() {
            q.write_buffer(&self.lights, 0, bytemuck::cast_slice(&draws.lights));
        }
        Ok(())
    }
}
pub struct Pipelines {
    pub(super) ground_probe: super::ground_probe::Probe,
    pub frame: w::BindGroupLayout,
    pub material: w::BindGroupLayout,
    pub screen: w::BindGroupLayout,
    lens_inputs: w::BindGroupLayout,
    pub reflections: w::BindGroupLayout,
    pub(super) air: super::air::Pipelines,
    pub(super) decals: super::decal::Pipeline,
    pub(super) visibility: Option<super::visibility::Kernels>,
    grade_inputs: w::BindGroupLayout,
    grade: w::BindGroupLayout,
    exposure: super::exposure::Kernels,
    inputs: w::BindGroupLayout,
    pub shadows: [[w::RenderPipeline; 4]; 3],
    local: [w::RenderPipeline; 4],
    face: [w::BindGroup; MAX_FACES],
    clear_patch: w::RenderPipeline,
    pub geometry: [w::RenderPipeline; 6],
    terrain_prepass: w::RenderPipeline,
    terrain_resolve: w::RenderPipeline,
    transparency: [w::RenderPipeline; 2],
    transparent_depth: w::RenderPipeline,
    ambient: w::RenderPipeline,
    lighting: w::RenderPipeline,
    surface: w::RenderPipeline,
    ponds: w::RenderPipeline,
    lens: w::RenderPipeline,
    prefilter: w::RenderPipeline,
    down: w::RenderPipeline,
    tone: w::RenderPipeline,
    temporal: w::RenderPipeline,
    finish: w::RenderPipeline,
}
impl Pipelines {
    pub fn new(gpu: &Gpu) -> Self {
        Self::from_sources(gpu, &Default::default())
    }
    pub(super) fn from_sources(gpu: &Gpu, sources: &super::shaders::ShaderSet) -> Self {
        use Slot::*;
        let frame = layout(
            gpu,
            "Frame",
            &[Uniform, Storage, Storage, Storage, Storage, Storage, Storage, Array, Storage, Array, Array],
        );
        let material = layout(gpu, "Material", &[Array, Array, Array, Array, Sampler, Array]);
        let screen = layout(
            gpu,
            "Geometry and sky",
            &[Float, Float, Float, Uint, Depth, Shadow, Float, Comparison, Sampler, Sampler, Float],
        );
        let reflections = layout(gpu, "Reflection captures", &[Uniform, Cubes, Sampler, Float, Volume]);
        let inputs = layout(gpu, "Pass inputs", &[Float, Float]);
        let grade_inputs = layout(gpu, "Tone inputs", &[Float; 5]);
        // The lens only needs depth and a filter. Do not bind the whole
        // G-buffer alongside the five bloom/focus inputs and two 3D LUTs.
        let lens_inputs = gpu.device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some("Lens inputs"),
            entries: &[(4, Depth), (8, Sampler)].map(|(binding, slot)| w::BindGroupLayoutEntry {
                binding,
                visibility: w::ShaderStages::FRAGMENT,
                ty: slot.binding(),
                count: None,
            }),
        });
        let air = super::air::Pipelines::new(gpu, &frame, sources);
        let decals = super::decal::Pipeline::new(gpu, &material, &sources.0[0]);
        let mesh = module(gpu, "Geometry", sources.join(super::shaders::GEOMETRY));
        let light = module(gpu, "Light transport", sources.join(super::shaders::LIGHTING));
        let vertices = w::VertexBufferLayout {
            array_stride: size_of::<Attributes>() as u64,
            step_mode: w::VertexStepMode::Vertex,
            attributes: &w::vertex_attr_array![0=>Float32x3,3=>Float32x2,1=>Snorm16x4,2=>Snorm16x4,4=>Float32x4],
        };
        let skin = w::VertexBufferLayout {
            array_stride: size_of::<Weights>() as u64,
            step_mode: w::VertexStepMode::Vertex,
            attributes: &w::vertex_attr_array![5=>Uint16x4,6=>Float32x4],
        };
        let depth_state = |shadow: bool| {
            Some(w::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(w::CompareFunction::Less),
                stencil: Default::default(),
                bias: if shadow {
                    w::DepthBiasState { constant: 2, slope_scale: 1.6, clamp: 0. }
                } else {
                    Default::default()
                },
            })
        };
        let geo = Pipeline {
            module: &mesh,
            layouts: &[&frame, &material, &material],
            vertices: &[Some(vertices), Some(skin)],
            colors: &MRT,
            depth: depth_state(false),
            blend: None,
        };
        let geometry = [
            ("land_vs", "land_fs"),
            ("rigid_vs", "solid_fs"),
            ("rigid_vs", "coated_fs"),
            ("geometry_vs", "coated_fs"),
            ("geometry_vs", "geometry_fs"),
            ("rigid_vs", "cutout_fs"),
        ]
        // A height field has one exposed side. At grazing angles the front
        // and back faces of a crest can quantize to the same depth. Keep
        // the upper surface and its normal for both draws.
        .map(|(vs, fs)| geo.build_culled(gpu, vs, Some(fs), (vs == "land_vs").then_some(w::Face::Back)));
        let terrain_prepass = Pipeline { colors: &[], depth: depth_state(false), ..geo }.build_culled(
            gpu,
            "land_vs",
            None,
            Some(w::Face::Back),
        );
        let mut equal = depth_state(false).unwrap();
        equal.depth_compare = Some(w::CompareFunction::Equal);
        equal.depth_write_enabled = Some(false);
        let terrain_resolve = Pipeline { depth: Some(equal), ..geo }.build_culled(
            gpu,
            "land_vs",
            Some("land_fs"),
            Some(w::Face::Back),
        );
        let transparent_depth = geo.build(gpu, "geometry_vs", Some("glass_depth"));
        let mut read_only = depth_state(false);
        read_only.as_mut().unwrap().depth_write_enabled = Some(false);
        let transparency = [w::Face::Front, w::Face::Back].map(|face| {
            Pipeline {
                module: &mesh,
                layouts: &[&frame, &material, &material, &reflections],
                vertices: geo.vertices,
                colors: &[HDR],
                depth: read_only.clone(),
                blend: Some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            }
            .build_culled(gpu, "geometry_vs", Some("glass_fs"), Some(face))
        });
        let sun = Pipeline { colors: &[], depth: depth_state(true), ..geo };
        let shadows = std::array::from_fn(|i| {
            [
                sun.build(gpu, &format!("depth{i}"), None),
                sun.build(gpu, &format!("sun{i}"), Some("shadow_fs")),
                sun.build(gpu, &format!("leaf{i}"), Some("shadow_fs")),
                sun.build(gpu, &format!("terrain_depth{i}"), None),
            ]
        });
        let face_layout = gpu.device.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
            label: Some("Lamp face"),
            entries: &[w::BindGroupLayoutEntry {
                binding: 5,
                visibility: w::ShaderStages::VERTEX,
                ty: Uniform.binding(),
                count: None,
            }],
        });
        let local_depth = Pipeline {
            layouts: &[&frame, &material, &material, &face_layout],
            colors: &[],
            depth: depth_state(true),
            ..geo
        };
        let local = [
            local_depth.build(gpu, "lamp_depth", None),
            local_depth.build(gpu, "lamp_detail", Some("shadow_fs")),
            local_depth.build(gpu, "lamp_leaf", Some("shadow_fs")),
            local_depth.build(gpu, "lamp_land", None),
        ];
        let face = std::array::from_fn(|i| {
            let index = gpu.buffer("Face number", w::BufferUsages::UNIFORM, &[i as u32, 0, 0, 0]);
            gpu.device.create_bind_group(&w::BindGroupDescriptor {
                label: Some("Lamp face"),
                layout: &face_layout,
                entries: &[w::BindGroupEntry { binding: 5, resource: index.as_entire_binding() }],
            })
        });
        let fullscreen = |fs: &str, format: F| {
            Pipeline {
                module: &light,
                layouts: &[&frame, &screen, &inputs, &reflections],
                vertices: &[],
                colors: &[format],
                depth: None,
                blend: None,
            }
            .build(gpu, "screen_vs", Some(fs))
        };
        let ambient = Pipeline {
            module: &light,
            layouts: &[&frame, &screen, &inputs, &reflections],
            vertices: &[],
            colors: &[HDR, HDR],
            depth: None,
            blend: None,
        }
        .build(gpu, "screen_vs", Some("ambient_fs"));
        let lighting = fullscreen("lighting_fs", HDR);
        let surface = fullscreen("surface_fs", HDR);
        let ponds = Pipeline {
            module: &light,
            layouts: &[&frame, &screen, &inputs, &reflections],
            vertices: &[Some(w::VertexBufferLayout {
                array_stride: 24,
                step_mode: w::VertexStepMode::Instance,
                attributes: &w::vertex_attr_array![0=>Float32x3,1=>Float32x3],
            })],
            colors: &[HDR],
            depth: None,
            blend: None,
        }
        .build(gpu, "pool_vs", Some("pool_fs"));
        let lens = fullscreen("lens_fs", F::R16Float);
        let prefilter = fullscreen("bright_fs", HDR);
        let down = fullscreen("down_fs", HDR);
        let grade = super::grade::layout(gpu);
        let tone = Pipeline {
            module: &light,
            layouts: &[&frame, &lens_inputs, &grade_inputs, &grade],
            vertices: &[],
            colors: &[HDR],
            depth: None,
            blend: None,
        }
        .build(gpu, "screen_vs", Some("tone_fs"));
        let temporal = fullscreen("temporal_fs", HDR);
        let finish = fullscreen("final_fs", OUTPUT);
        Self {
            ground_probe: super::ground_probe::Probe::new(sources),
            frame,
            material,
            screen,
            lens_inputs,
            reflections,
            air,
            decals,
            visibility: super::visibility::Kernels::new(gpu),
            grade_inputs,
            grade,
            exposure: super::exposure::Kernels::new(gpu),
            inputs,
            shadows,
            local,
            face,
            clear_patch: shadow_window::pipeline(gpu),
            geometry,
            terrain_prepass,
            terrain_resolve,
            transparency,
            transparent_depth,
            ambient,
            lighting,
            surface,
            ponds,
            lens,
            prefilter,
            down,
            tone,
            temporal,
            finish,
        }
    }
}

pub struct Targets {
    pub size: [u32; 2],
    pub quality: Quality,
    pub output: Target,
    pub(super) receivers: w::BindGroup,
    pub colors: [Target; 5],
    pub depth: Target,
    shadows: [w::TextureView; 3],
    lamp: Option<w::TextureView>,
    pub screen: w::BindGroup,
    lens_inputs: w::BindGroup,
    pub(super) reflections: super::reflections::Bindings,
    pub(super) air: super::air::Grid,
    pub(super) grade: super::grade::Bindings,
    exposure: super::exposure::Grid,
    ambient: Target,
    bounce: Target,
    pub(super) lit: Target,
    pub composite: Target,
    coc: Target,
    bloom: [Target; 3],
    graded: Target,
    history: [Target; 2],
    inputs: [w::BindGroup; 12],
}
struct DepthViews {
    shadows: [w::TextureView; 3],
    lamp: Option<w::TextureView>,
    screen: w::BindGroup,
    cascades: w::TextureView,
    shadow: w::Sampler,
    linear: w::Sampler,
}
fn depth_views(
    gpu: &Gpu,
    pipes: &Pipelines,
    sky: &Sky,
    quality: Quality,
    colors: &[Target; 5],
    depth: &Target,
    local: bool,
) -> DepthViews {
    let px = quality.shadow_size();
    let sun = gpu.device.create_texture(&w::TextureDescriptor {
        label: Some("Cascaded depth"),
        size: w::Extent3d { width: px, height: px, depth_or_array_layers: if local { 4 } else { 3 } },
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D2,
        format: DEPTH,
        usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let face = |base_array_layer| {
        sun.create_view(&w::TextureViewDescriptor {
            dimension: Some(w::TextureViewDimension::D2),
            base_array_layer,
            array_layer_count: Some(1),
            ..Default::default()
        })
    };
    let shadows = [0, 1, 2].map(face);
    let lamp = local.then(|| face(3));
    let cascades = sun.create_view(&w::TextureViewDescriptor {
        dimension: Some(w::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let filter = |compare, repeat| {
        gpu.device.create_sampler(&w::SamplerDescriptor {
            label: Some("Screen sampler"),
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            mipmap_filter: w::MipmapFilterMode::Linear,
            address_mode_u: if repeat { w::AddressMode::Repeat } else { w::AddressMode::ClampToEdge },
            compare,
            ..Default::default()
        })
    };
    let linear = filter(None, false);
    let shadow = filter(Some(w::CompareFunction::LessEqual), false);
    let panorama = filter(None, true);
    let screen = bind(
        gpu,
        "Scene attachments",
        &pipes.screen,
        &[
            T(&colors[0].view),
            T(&colors[1].view),
            T(&colors[2].view),
            T(&colors[3].view),
            T(&depth.view),
            T(&cascades),
            T(&sky.view),
            S(&shadow),
            S(&linear),
            S(&panorama),
            T(&colors[4].view),
        ],
    );
    DepthViews { shadows, screen, cascades, shadow, linear, lamp }
}
impl Targets {
    // Grow only the depth array and its consumers. The G-buffer, lens and
    // history textures keep their identity through lighting edits.
    pub(super) fn local_depth(&mut self, gpu: &Gpu, pipes: &Pipelines, sky: &Sky, enable: bool) -> bool {
        if self.lamp.is_some() == enable {
            return false;
        }
        let views = depth_views(gpu, pipes, sky, self.quality, &self.colors, &self.depth, enable);
        self.shadows = views.shadows;
        self.lamp = views.lamp;
        self.screen = views.screen;
        self.air = super::air::Grid::new(gpu, self.size, self.quality, views.cascades, views.shadow);
        self.reflections.set_air(gpu, &pipes.reflections, sky, &self.air.integral);
        true
    }
    pub fn new(gpu: &Gpu, pipes: &Pipelines, sky: &Sky, size: [u32; 2], quality: Quality) -> Self {
        let colors = MRT.map(|format| Target::new(gpu, "G-buffer", size, format));
        let depth = Target::new(gpu, "Scene depth", size, DEPTH);
        let DepthViews { shadows, screen, cascades, shadow, linear, lamp } =
            depth_views(gpu, pipes, sky, quality, &colors, &depth, false);
        let lens_inputs = gpu.device.create_bind_group(&w::BindGroupDescriptor {
            label: Some("Lens inputs"),
            layout: &pipes.lens_inputs,
            entries: &[
                w::BindGroupEntry { binding: 4, resource: T(&depth.view) },
                w::BindGroupEntry { binding: 8, resource: S(&linear) },
            ],
        });
        let smaller = |n: u32| size.map(|d| d.div_ceil(n).max(1));
        let low = smaller(if quality == Quality::Low { 3 } else { 2 });
        let ambient = Target::new(gpu, "Visibility", low, HDR);
        let bounce = Target::new(gpu, "Screen diffuse bounce", low, HDR);
        let lit = Target::new(gpu, "Radiance", size, HDR);
        let composite = Target::new(gpu, "Reflections", size, HDR);
        let bloom = [2, 4, 8].map(|n| Target::new(gpu, "Bloom", smaller(n), HDR));
        let exposure = super::exposure::Grid::new(gpu, &pipes.exposure, &bloom[0].view, size);
        let graded = Target::new(gpu, "Display transform", size, HDR);
        let history = std::array::from_fn(|_| Target::new(gpu, "Temporal history", size, HDR));
        let output = Target::new(gpu, "Viewport", size, OUTPUT);
        let receivers = pipes.decals.receivers(gpu, &colors, &depth, [&output, &lit, &composite]);
        let coc = Target::new(gpu, "Near defocus", smaller(8), F::R16Float);
        let air = super::air::Grid::new(gpu, size, quality, cascades, shadow);
        let bind_input =
            |sources: [&Target; 5]| bind(gpu, "Tone inputs", &pipes.grade_inputs, &sources.map(|t| T(&t.view)));
        let input =
            |sources: [&Target; 2]| bind(gpu, "Screen inputs", &pipes.inputs, &sources.map(|t| T(&t.view)));
        let inputs = [
            input([&colors[0]; 2]),
            input([&ambient, &bounce]),
            input([&lit; 2]),
            input([&composite; 2]),
            input([&bloom[0]; 2]),
            input([&bloom[1]; 2]),
            bind_input([&composite, &bloom[0], &bloom[1], &bloom[2], &coc]),
            input([&graded; 2]),
            input([&graded, &history[1]]),
            input([&graded, &history[0]]),
            input([&history[0]; 2]),
            input([&history[1]; 2]),
        ];
        Self {
            size,
            quality,
            output,
            receivers,
            colors,
            depth,
            shadows,
            lamp,
            screen,
            lens_inputs,
            reflections: super::reflections::Bindings::empty(gpu, &pipes.reflections, sky, &air.integral),
            air,
            grade: super::grade::Bindings::new(gpu, &pipes.grade, &exposure.view),
            exposure,
            ambient,
            bounce,
            lit,
            composite,
            coc,
            bloom,
            graded,
            history,
            inputs,
        }
    }
    pub(super) fn geometry(
        &self,
        encoder: &mut w::CommandEncoder,
        pipes: &Pipelines,
        frame: &w::BindGroup,
        res: &Resources,
        sub: &Submission,
        (timer, visible): (Option<&super::timing::Timer>, Option<&super::visibility::Visibility>),
    ) {
        for i in 0..3 {
            if !sub.update[i] {
                continue;
            }
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Shadow cascade"),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth(&self.shadows[i], sub.patches[i].is_none())),
                ..Default::default()
            });
            if let Some(area) = sub.patches[i] {
                pass.set_scissor_rect(area.x, area.y, area.width, area.height);
                pass.set_pipeline(&pipes.clear_patch);
                pass.draw(0..3, 0..1);
            }
            pass.set_bind_group(0, frame, &[]);
            res.draw(&mut pass, &sub.batches[i + 1], &pipes.shadows[i]);
        }
        if sub.tiles.iter().any(Option::is_some)
            && let Some(atlas) = &self.lamp
        {
            let clear_all = sub.tiles.iter().all(Option::is_some);
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Local shadows"),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth(atlas, clear_all)),
                ..Default::default()
            });
            pass.set_bind_group(0, frame, &[]);
            for (i, tile) in sub.tiles.iter().enumerate() {
                let Some([x, y, side]) = *tile else { continue };
                pass.set_viewport(x as f32, y as f32, side as f32, side as f32, 0., 1.);
                pass.set_scissor_rect(x, y, side, side);
                if !clear_all {
                    // Even a now-empty tile must erase the last caster.
                    pass.set_pipeline(&pipes.clear_patch);
                    pass.draw(0..3, 0..1);
                }
                if sub.batches[i + 4].is_empty() {
                    continue;
                }
                pass.set_bind_group(3, &pipes.face[i], &[]);
                res.draw(&mut pass, &sub.batches[i + 4], &pipes.local);
            }
        }
        if let Some(t) = timer {
            t.mark(encoder, 1);
        }
        let items = &sub.batches[0];
        let hzb = visible.filter(|v| v.active());
        let (terrain, rest) = items.split_at(sub.prepass);
        // Exact same invariant vertex shader and tile set for depth and
        // shading. Hidden detail can also test against this frame's ground.
        if !terrain.is_empty() {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Terrain coverage"),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth(&self.depth.view, true)),
                ..Default::default()
            });
            pass.set_bind_group(0, frame, &[]);
            res.draw(&mut pass, terrain, std::slice::from_ref(&pipes.terrain_prepass));
        }
        let surfaces = |encoder: &mut w::CommandEncoder,
                        items: &[Batch],
                        schedule: Option<&super::visibility::Visibility>| {
            let clear = schedule.is_none();
            let attachments = self.colors.each_ref().map(|t| t.color(clear));
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some(if clear { "Opaque and terrain" } else { "Visible detail" }),
                color_attachments: &attachments,
                depth_stencil_attachment: Some(depth(&self.depth.view, clear && terrain.is_empty())),
                ..Default::default()
            });
            pass.set_bind_group(0, frame, &[]);
            res.submit(&mut pass, items, &pipes.geometry, schedule);
            if !terrain.is_empty() && (hzb.is_none() || !clear) {
                res.draw(&mut pass, terrain, std::slice::from_ref(&pipes.terrain_resolve));
            }
        };
        if let Some(schedule) = hzb {
            let (opaque, detail) = rest.split_at(schedule.split - sub.prepass);
            surfaces(encoder, opaque, None);
            schedule.dispatch(encoder, pipes.visibility.as_ref().unwrap(), timer.is_some());
            surfaces(encoder, detail, Some(schedule));
        } else {
            surfaces(encoder, rest, None);
        }
    }
    pub(super) fn transparent(
        &self,
        encoder: &mut w::CommandEncoder,
        pipes: &Pipelines,
        frame: &w::BindGroup,
        res: &Resources,
        sub: &Submission,
    ) {
        if sub.transparent.is_empty() {
            return;
        }
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Blended and glazed surfaces"),
                color_attachments: &[self.composite.color(false)],
                depth_stencil_attachment: Some(depth(&self.depth.view, false)),
                ..Default::default()
            });
            pass.set_bind_group(0, frame, &[]);
            pass.set_bind_group(3, &self.reflections.group, &[]);
            for batch in &sub.transparent {
                for pipe in &pipes.transparency {
                    res.draw(&mut pass, std::slice::from_ref(batch), std::slice::from_ref(pipe));
                }
            }
        }
        // A final visibility pass keeps the front pane's normals,
        // motion, depth and original selection id available to Studio and TAA.
        let attachments = self.colors.each_ref().map(|t| t.color(false));
        let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
            label: Some("Transparent front surface"),
            color_attachments: &attachments,
            depth_stencil_attachment: Some(depth(&self.depth.view, false)),
            ..Default::default()
        });
        pass.set_bind_group(0, frame, &[]);
        res.draw(&mut pass, &sub.transparent, std::slice::from_ref(&pipes.transparent_depth));
    }
    fn screen_pass<'a>(
        &self,
        encoder: &'a mut w::CommandEncoder,
        frame: &w::BindGroup,
        i: usize,
        pipeline: &w::RenderPipeline,
        target: &Target,
    ) -> w::RenderPass<'a> {
        let outputs = [target.color(true), self.bounce.color(true)];
        let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
            label: Some(
                [
                    "Atmosphere",
                    "Lighting",
                    "Water and reflections",
                    "Bright pass",
                    "Bloom 1",
                    "Bloom 2",
                    "Color",
                    "Resolve",
                    "Temporal resolve A",
                    "Temporal resolve B",
                    "Finish A",
                    "Finish B",
                ][i],
            ),
            color_attachments: &outputs[..if i == 0 { 2 } else { 1 }],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, if i == 6 { &self.lens_inputs } else { &self.screen }, &[]);
        pass.set_bind_group(2, &self.inputs[i], &[]);
        let look = if i == 6 { &self.grade.group } else { &self.reflections.group };
        pass.set_bind_group(3, look, &[]);
        pass.draw(0..3, 0..1);
        pass
    }
    pub fn bake(&self, encoder: &mut w::CommandEncoder, p: &Pipelines, frame: &w::BindGroup) {
        self.screen_pass(encoder, frame, 1, &p.lighting, &self.lit);
    }
    pub fn lighting(
        &self,
        encoder: &mut w::CommandEncoder,
        p: &Pipelines,
        frame: &w::BindGroup,
        ponds: Option<&w::Buffer>,
    ) {
        self.screen_pass(encoder, frame, 0, &p.ambient, &self.ambient);
        self.screen_pass(encoder, frame, 1, &p.lighting, &self.lit);
        let mut pass = self.screen_pass(encoder, frame, 2, &p.surface, &self.composite);
        if let Some(tiles) = ponds {
            pass.set_pipeline(&p.ponds);
            pass.set_vertex_buffer(0, tiles.slice(..));
            pass.draw(0..6, 0..(tiles.size() / 24) as u32);
        }
    }
    pub fn post(
        &self,
        encoder: &mut w::CommandEncoder,
        p: &Pipelines,
        frame: &w::BindGroup,
        phase: Option<usize>,
        local_exposure: bool,
    ) {
        self.screen_pass(encoder, frame, 3, &p.prefilter, &self.bloom[0]);
        if local_exposure {
            self.exposure.encode(encoder, &p.exposure);
        }
        self.screen_pass(encoder, frame, 4, &p.down, &self.bloom[1]);
        self.screen_pass(encoder, frame, 5, &p.down, &self.bloom[2]);
        self.screen_pass(encoder, frame, 3, &p.lens, &self.coc);
        self.screen_pass(encoder, frame, 6, &p.tone, &self.graded);
        if let Some(i) = phase {
            self.screen_pass(encoder, frame, 8 + i, &p.temporal, &self.history[i]);
            self.screen_pass(encoder, frame, 10 + i, &p.finish, &self.output);
        } else {
            self.screen_pass(encoder, frame, 7, &p.finish, &self.output);
        }
    }
}
