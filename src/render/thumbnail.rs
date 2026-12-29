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
        if self.mini.is_none() {
            let sky = Sky::load(&self.gpu, &self.resources.root, "")?;
            self.mini = Some(Stage {
                targets: Targets::new(&self.gpu, &self.pipes, &sky, SIZE, Quality::Low),
                frame: FrameBuffers::new(&self.gpu, &self.pipes.frame, 65536),
                sky,
            });
        }
        let stage = self.mini.as_mut().unwrap();
        let mut obj = Entity::new(1, "Preview", Vec3::ZERO);
        obj.mesh = Some(mesh);
        let mut scene = Scene { terrain: None, entities: vec![obj], ..Default::default() };
        let poses = scene.poses();
        self.resources.sync_objects(&self.gpu, &scene, &poses)?;
        let mesh = scene.entities[0].mesh.as_mut().unwrap();
        let model = self.resources.model(&mesh.source).context("Missing preview model")?;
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
        let bounds = self.resources.bounds(mesh).context("No renderable geometry")?;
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
            model.parts_for(mesh.part).flat_map(|part| {
                let transform = if mesh.part < 0 { model.rest[part.node] } else { glam::Mat4::IDENTITY };
                part.geometry.vertices.iter().map(move |v| project(transform.transform_point3(v.p())))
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
        let opt = Options { quality: Quality::Low, ..Default::default() };
        let mut shadows = frame::ShadowCache::default();
        shadows.begin(&scene, &camera, &poses, &opt);
        let (uniform, mut draw) = Uniform::new(&scene, &camera, &opt, &stage.sky, SIZE, &mut shadows);
        self.resources.queue(&scene, &poses, &mut draw, 0., None);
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
        let ids = self.gpu.read_rgba(&t.colors[3].tex, [0, 0], SIZE)?;
        for (px, id) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(ids.as_chunks::<4>().0) {
            if id[..3] == [0, 0, 0] {
                px.copy_from_slice(&[0; 4]);
            }
        }
        Ok(image::RgbaImage::from_raw(SIZE[0], SIZE[1], pixels).unwrap())
    }
}
