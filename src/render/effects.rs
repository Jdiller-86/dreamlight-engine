mod drops;
use super::{
    frame::{HDR, Pipelines, Targets},
    gpu::*,
};
use crate::{scene::*, terrain::Rng};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::collections::HashMap;
use wgpu as w;

#[derive(Clone)]
struct Particle {
    p: Vec3,
    v: Vec3,
    tint: Vec3,
    life: f32,
    age: f32,
    size: f32,
    g: f32,
    kind: Effect,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Sprite {
    position: [f32; 4],
    tint: [f32; 4],
    motion: [f32; 4],
}
const CAP: usize = 32768;
pub struct Effects {
    pub(super) pipeline: w::RenderPipeline,
    buffer: w::Buffer,
    particles: Vec<Particle>,
    upload: Vec<Sprite>,
    drops: drops::Drips,
    carry: HashMap<Id, f32>,
    rng: Rng,
    time: Option<f32>,
}
impl Effects {
    pub(super) fn pipeline(gpu: &Gpu, p: &Pipelines, sources: &super::shaders::ShaderSet) -> w::RenderPipeline {
        let shader = module(gpu, "Soft sprites", sources.join(super::shaders::EFFECTS));
        let vertex = w::VertexBufferLayout {
            array_stride: size_of::<Sprite>() as u64,
            step_mode: w::VertexStepMode::Instance,
            attributes: &w::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4],
        };
        Pipeline {
            module: &shader,
            layouts: &[&p.frame, &p.screen, &p.reflections],
            vertices: &[Some(vertex)],
            colors: &[HDR],
            depth: None,
            blend: Some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        }
        .build(gpu, "sprite_vs", Some("sprite_fs"))
    }
    pub fn new(gpu: &Gpu, p: &Pipelines) -> Self {
        let pipeline = Self::pipeline(gpu, p, &Default::default());
        let buffer = gpu.alloc(
            "VFX particles",
            w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
            (CAP * size_of::<Sprite>()) as u64,
        );
        Self {
            pipeline,
            buffer,
            particles: vec![],
            upload: vec![],
            drops: drops::Drips::default(),
            carry: HashMap::new(),
            rng: Rng(724),
            time: None,
        }
    }
    pub fn clear(&mut self) {
        self.rng = Rng(724);
        self.particles.clear();
        self.time = None;
        self.carry.clear();
    }
    fn emit(&mut self, e: &Emitter, origin: Vec3, axis: Vec3, count: usize, prewarm: bool) {
        let r = &mut self.rng;
        for _ in 0..count.min(CAP - self.particles.len()) {
            let dir = r.sphere();
            let mut p = origin + dir * e.radius * r.unit().cbrt();
            let mut v = (axis + dir * e.spread) * e.speed * r.range(0.53, 1.4);
            let life = (e.life * r.range(0.65, 1.26)).max(0.01);
            let mut age = 0.;
            if prewarm {
                age = r.unit() * life;
            }
            if matches!(e.effect, Effect::Rain | Effect::Snow) {
                p = origin + Vec3::new(r.range(-e.radius, e.radius), 8., r.range(-e.radius, e.radius));
                v = Vec3::new(1.4, -e.speed, r.range(-0.5, 0.5));
            }
            p += v * age + Vec3::Y * e.gravity * age * age * 0.5;
            v.y += e.gravity * age;
            self.particles.push(Particle {
                p,
                v,
                life,
                age,
                tint: e.color * e.strength * r.range(0.7, 1.25),
                size: e.size * r.range(0.55, 1.5),
                kind: e.effect,
                g: e.gravity,
            });
        }
    }
    pub fn burst(&mut self, e: &Emitter, p: Vec3, count: usize) {
        self.emit(e, p, Vec3::Y, count, false);
    }
    fn continuous(&mut self, id: Id, e: &Emitter, p: Vec3, axis: Vec3, dt: f32, warm: bool) {
        if !e.enabled {
            return;
        }
        let f = self.carry.entry(id).or_default();
        *f += e.rate * if warm { e.life.min(12.) } else { dt };
        let count = *f as usize;
        *f -= count as f32;
        self.emit(e, p, axis, count, warm);
    }
    pub(super) fn impulses(&self) -> &[Touch] {
        &self.drops.waves
    }
    pub fn simulate(
        &mut self,
        scene: &Scene,
        poses: &HashMap<Id, Pose>,
        eye: Vec3,
        t: f32,
        field: Option<&crate::terrain::Field>,
    ) -> u32 {
        self.drops.reset();
        let warm = self.time.is_none() || self.time.is_some_and(|old| t < old);
        if self.time.is_some_and(|old| t < old) {
            self.clear();
        }
        let dt = (t - self.time.unwrap_or(t)).clamp(0., 0.15);
        self.time = Some(t);
        self.particles.retain_mut(|s| {
            s.age += dt;
            s.v.y += s.g * dt;
            s.p += s.v * dt;
            if matches!(s.kind, Effect::Smoke | Effect::Motes | Effect::Fire | Effect::Snow) {
                s.p.x += (t * 2.2 + s.p.z).sin() * dt * 0.14 + scene.environment.wind * dt * 0.12;
            }
            s.age < s.life
        });
        for e in &scene.entities {
            let Some(m) = e.emitter.as_ref() else { continue };
            if let Some(p) = poses.get(&e.id).filter(|p| p.active && p.visible) {
                if m.effect == Effect::Drops {
                    if m.enabled
                        && let Some(field) = field
                    {
                        let stream = crate::terrain::drops::Stream {
                            id: e.id,
                            emitter: m,
                            origin: p.position(),
                            field,
                            sky: &scene.environment,
                        };
                        self.drops.sample(stream, t, eye);
                    }
                    continue;
                }
                self.continuous(
                    e.id,
                    m,
                    p.position(),
                    p.model.transform_vector3(Vec3::Y).normalize_or_zero(),
                    dt,
                    warm,
                );
            }
        }
        if scene.environment.rain > 0. {
            self.continuous(
                u32::MAX,
                &Emitter {
                    effect: Effect::Rain,
                    color: Vec3::new(0.54, 0.67, 0.82),
                    radius: 17.,
                    life: 0.91,
                    size: 0.008,
                    speed: 19.,
                    gravity: 0.,
                    strength: 0.45,
                    rate: scene.environment.rain * 9600.,
                    ..Default::default()
                },
                eye,
                -Vec3::Y,
                dt,
                warm,
            );
        }
        if scene.environment.snow > 0. {
            self.continuous(
                u32::MAX - 1,
                &Emitter {
                    effect: Effect::Snow,
                    color: Vec3::new(0.80, 0.9, 1.),
                    radius: 19.,
                    life: 8.7,
                    size: 0.015,
                    speed: 1.7,
                    gravity: 0.,
                    strength: 1.,
                    rate: scene.environment.snow * 1150.,
                    ..Default::default()
                },
                eye,
                -Vec3::Y,
                dt,
                warm,
            );
        }
        self.upload.clear();
        for s in &self.particles {
            let f = (s.age / s.life).clamp(0., 1.);
            let tint = if s.kind == Effect::Fire {
                s.tint.lerp(s.tint * Vec3::new(1., 0.19, 0.025), f.sqrt())
            } else {
                s.tint
            };
            let size = s.size
                * match s.kind {
                    Effect::Smoke => 1. + 2.7 * f,
                    Effect::Fire => 1. - 0.82 * f,
                    _ => 1.,
                };
            self.upload.push(Sprite {
                position: s.p.extend(size).into(),
                tint: tint.extend(f).into(),
                motion: s.v.extend(s.kind as u32 as f32).into(),
            });
        }
        self.drops.finish(&mut self.upload);
        self.upload.len() as u32
    }
    pub fn encode(&self, gpu: &Gpu, encoder: &mut w::CommandEncoder, targets: &Targets, frame: &w::BindGroup) {
        if self.upload.is_empty() {
            return;
        }
        gpu.queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&self.upload));
        let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
            label: Some("Soft particle pass"),
            color_attachments: &[targets.composite.color(false)],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &targets.screen, &[]);
        pass.set_bind_group(2, &targets.reflections.group, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..6, 0..self.upload.len() as u32);
    }
}
