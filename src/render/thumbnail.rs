//! Miniature inspection stage. Shares GPU models and the scene shader pipeline, never the live frame buffers.
use super::*;
use anyhow::Context;
use glam::Vec3;
const SIZE: [u32; 2] = [192, 144];
pub(super) struct Stage {
    targets: Targets,
    frame: FrameBuffers,
    sky: Sky,
}
impl Renderer {
    pub fn thumbnail(&mut self, mesh: Mesh) -> Result<image::RgbaImage> {
        let mut obj = Entity::new(1, "Preview", Vec3::ZERO);
        obj.mesh = Some(mesh);
        self.thumbnail_stage(vec![obj], true)
    }

    /// Center the assembled hierarchy at the origin. Keep the actual
    /// materials and local transforms, without lights, scripts, physics
    /// or terrain-dependent children writing into the live scene.
    pub fn prefab_thumbnail(&mut self, key: &str) -> Result<image::RgbaImage> {
        let mut batch = crate::prefab::read(&self.resources.root, key)?;
        for e in &mut batch {
            if e.parent == 0 {
                e.transform.position = Vec3::ZERO;
                e.active = true;
                e.visible = true;
            }
            if e.scatter.as_ref().is_some_and(|s| s.on_mesh.is_some()) {
                e.mesh = None;
            }
            e.light = None;
            e.animation = None;
            e.walker = None;
            e.decal = None;
            e.scatter = None;
            e.emitter = None;
            e.mist = None;
        }
        self.thumbnail_stage(batch, false)
    }

    fn thumbnail_stage(&mut self, entities: Vec<Entity>, single: bool) -> Result<image::RgbaImage> {
        let mut scene = Scene { terrain: None, entities, ..Default::default() };
        scene.validate()?;
        let poses = scene.poses();
        self.resources.sync_objects(&self.gpu, &scene, &poses)?;
        if single {
            let mesh = scene.entities[0].mesh.as_mut().unwrap();
            let model = self.resources.mesh_model(mesh).context("Missing preview model")?;
            if mesh.part < 0 && model.parts.len() > 1 && !model.variants && model.rig.clips.is_empty() {
                // A separated lineup of scanned variants can span many metres.
                // Isolate the biggest member when the full bounds dwarf each item.
                let whole = model.bounds(-1).radius();
                if let Some((part, radius)) = model
                    .parts
                    .iter()
                    .map(|p| (p.mesh, p.geometry.bounds().radius()))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    && whole > radius * 1.85
                {
                    mesh.part = part as i32;
                }
            }
        }
        let mut geometry = vec![];
        let mut bounds = crate::geometry::Bounds::default();
        for e in &scene.entities {
            let Some(mesh) = &e.mesh else {
                continue;
            };
            let pose = &poses[&e.id];
            if !pose.visible {
                continue;
            }
            let model = self.resources.mesh_model(mesh).context("Missing preview model")?;
            for part in model.parts_for(mesh.part) {
                let m = if mesh.part < 0 { pose.model * model.rest[part.node] } else { pose.model };
                let b = part.geometry.bounds().transform(m);
                bounds.add(b.min);
                bounds.add(b.max);
                geometry.push((m, part.geometry.as_ref()));
            }
        }
        anyhow::ensure!(!geometry.is_empty() && bounds.radius().is_finite(), "No renderable geometry");
        let radius = bounds.radius().max(0.001);
        let half = bounds.half();
        let flat = half.y < half.x.max(half.z) * 0.33;
        let mut camera = Camera {
            fov: 31.,
            pitch: if flat { -46. } else { -18. },
            yaw: -32.,
            near: radius * 0.02,
            far: radius * 48.,
            ..Default::default()
        };
        let axis = camera.forward();
        let up = camera.up();
        let right = camera.right();
        let ratio = SIZE[0] as f32 / SIZE[1] as f32;
        let extent = (camera.fov.to_radians() * 0.5).tan() * 0.92;
        let mut outline = crate::geometry::Bounds::default();
        let project = |p: Vec3| Vec3::new(p.dot(right), p.dot(up), p.dot(axis));
        let vertices = || {
            geometry.iter().flat_map(|(transform, g)| {
                g.vertices.iter().map(move |v| project(transform.transform_point3(v.p())))
            })
        };
        for v in vertices() {
            outline.add(v);
        }
        let target = outline.center();
        let distance = vertices()
            .map(|v| {
                let d = v - target;
                d.y.abs().max(d.x.abs() / ratio) / extent - d.z
            })
            .fold(radius * 0.5, f32::max);
        camera.position = right * target.x + up * target.y + axis * (target.z - distance);
        scene.environment = Environment {
            sun_azimuth: 168.,
            sun_altitude: 49.,
            sun_strength: 5.,
            sky_light: 1.2,
            shadow_distance: radius * 10.,
            fog_density: 0.,
            wind: 0.,
            shafts: 0.,
            ..Default::default()
        };
        scene.post = Post { ao: 0.48, bloom: 0.01, exposure: 0.1, ..Default::default() };
        self.preview_stage(scene, camera, true)
    }

    /// A matte grey card, diffuse ball and polished ball in the saved
    /// environment. Local lamps, probe bricks and effects need the real map.
    pub fn lighting_thumbnail(&mut self, key: &str) -> Result<image::RgbaImage> {
        let setup = crate::lighting::Setup::load(&self.resources.root, key)?;
        let mut scene = Scene {
            terrain: None,
            environment: setup.environment,
            post: setup.post.unwrap_or_default(),
            ..Default::default()
        };
        scene.environment.shadow_distance = 13.;
        scene.environment.wind = 0.;
        scene.environment.water = false;
        scene.post.aperture = 0.;
        scene.post.temporal = false;
        scene.post.local_exposure.enabled = false;
        let mut stage = Entity::new(1, "Grey card", Vec3::new(0., -0.05, -0.5)).with_mesh("cube");
        stage.transform.scale = Vec3::new(25., 0.1, 9.);
        stage.mesh.as_mut().unwrap().surface.tint = Vec3::splat(0.22);
        scene.entities.push(stage);
        for (i, x) in [-0.55, 0.55].into_iter().enumerate() {
            let mut ball = Entity::new(2 + i as Id, "Reference", Vec3::new(x, 0.5, 0.)).with_mesh("sphere");
            let finish = &mut ball.mesh.as_mut().unwrap().surface;
            if i == 0 {
                finish.roughness = 0.77;
                finish.tint = Vec3::splat(0.46);
            } else {
                finish.roughness = 0.12;
                finish.metallic = 1.;
            }
            scene.entities.push(ball);
        }
        // The camera stays fixed so the sun direction is visible between setups.
        let mut camera = Camera {
            fov: 36.,
            near: 0.02,
            far: 250.,
            position: Vec3::new(0., 0.94, 2.74),
            ..Default::default()
        };
        camera.aim(Vec3::new(0., 0.61, 0.));
        scene.validate()?;
        self.resources.sync_objects(&self.gpu, &scene, &scene.poses())?;
        self.preview_stage(scene, camera, false)
    }

    fn preview_stage(&mut self, scene: Scene, camera: Camera, cutout: bool) -> Result<image::RgbaImage> {
        let key = &scene.environment.sky;
        if self.mini.as_ref().is_none_or(|s| s.sky.key != *key) {
            let sky = if self.sky.key == *key {
                self.sky.clone()
            } else {
                Sky::load(&self.gpu, &self.resources.root, key)?
            };
            self.mini = Some(Stage {
                targets: Targets::new(&self.gpu, &self.pipes, &sky, SIZE, Quality::Low),
                frame: FrameBuffers::new(&self.gpu, &self.pipes.frame, 65536),
                sky,
            });
        }
        let stage = self.mini.as_mut().unwrap();
        stage.targets.grade.update(&self.gpu, &self.resources.root, &scene.post.grade, false)?;
        let poses = scene.poses();
        let opt = Options { quality: Quality::Low, ..Default::default() };
        let mut shadows = frame::ShadowCache::default();
        shadows.begin(&scene, &camera, &poses, &opt, Default::default(), Default::default());
        let (uniform, mut draw) = Uniform::new(&scene, &camera, &opt, &stage.sky, SIZE, &mut shadows);
        self.resources.queue(&scene, &poses, &Default::default(), &mut draw, 0., None);
        let sub = draw.flatten(&self.resources)?;
        stage.frame.write(&self.gpu, &self.pipes, uniform, &draw, &sub)?;
        let mut encoder = self.gpu.encoder();
        let t = &stage.targets;
        t.geometry(&mut encoder, &self.pipes, &stage.frame.group, &self.resources, &sub, (None, None));
        t.lighting(&mut encoder, &self.pipes, &stage.frame.group, None);
        t.transparent(&mut encoder, &self.pipes, &stage.frame.group, &self.resources, &sub);
        t.post(&mut encoder, &self.pipes, &stage.frame.group, None, false);
        self.gpu.queue.submit([encoder.finish()]);
        let mut pixels = self.gpu.read_rgba(&t.output.tex, [0, 0], SIZE)?;
        if cutout {
            let ids = self.gpu.read_rgba(&t.colors[3].tex, [0, 0], SIZE)?;
            for (px, id) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(ids.as_chunks::<4>().0) {
                if id[..3] == [0, 0, 0] {
                    px.copy_from_slice(&[0; 4]);
                }
            }
        }
        Ok(image::RgbaImage::from_raw(SIZE[0], SIZE[1], pixels).unwrap())
    }
}
