//! Reversible test stand shared by Studio, CLI and tests. Use a separate world
//! for damage, body state and temporary shards, never the authoring document.
use super::Assembly;
use crate::{
    geometry::Bounds,
    physics::STEP,
    render::Resources,
    runtime::{Game, Input},
    scene::*,
};
use anyhow::Result;
use glam::{Mat4, Vec3};
use std::path::Path;
pub const SUBJECT: Id = 2;

pub struct Stage {
    pub world: Scene,
    pub origin: Vec3,
    pub radius: f32,
    pub full: Entity,
    pub extent: Bounds,
}
impl Stage {
    pub fn new(e: &Entity, b: Bounds, sky: &str) -> Self {
        let scale = e.transform.scale;
        let bounds = b.transform(Mat4::from_scale(scale));
        let center = bounds.center();
        let radius = bounds.radius().max(0.01);
        let mut world = Scene {
            name: "Fracture test".into(),
            environment: Environment {
                sky: sky.to_owned(),
                sun_azimuth: 139.,
                sun_altitude: 52.,
                sun_strength: 5.4,
                sky_light: 0.64,
                sky_brightness: 0.9,
                sun_color: Vec3::new(1., 0.92, 0.82),
                sun_radius: 2.9,
                wind: 0.,
                fog_density: 0.,
                shafts: 0.,
                shadow_distance: (radius * 12.).max(14.),
                ..Default::default()
            },
            post: Post { ao: 1.3, vignette: 0.23, aperture: 0., ..Default::default() },
            terrain: None,
            ..Default::default()
        };
        world.player.fly = true;
        let mut floor = Entity::new(1, "Test surface", Vec3::Y * (-0.35 * radius)).with_mesh("cube");
        floor.transform.scale = Vec3::new(240., 0.7, 240.) * radius;
        floor.mesh.as_mut().unwrap().surface =
            Surface { tint: Vec3::new(0.067, 0.084, 0.107), roughness: 0.61, ..Default::default() };
        floor.body = Some(Body::default());
        world.entities.push(floor);
        let light_position = Vec3::new(1.8, 1.45, -1.3) * radius;
        let mut rim = Entity::new(3, "Edge light", light_position);
        rim.light = Some(Light {
            color: Vec3::new(0.58, 0.78, 1.),
            intensity: 25. * radius * radius,
            range: 5. * radius,
            ..Default::default()
        });
        world.entities.push(rim);
        let mut full =
            Entity::new(SUBJECT, &e.name, Vec3::new(-center.x, -bounds.min.y + 0.02 * radius, -center.z));
        full.transform.scale = scale;
        full.mesh = e.mesh.clone();
        full.breakable = e.breakable.clone();
        full.body = Some(Body {
            extents: b.half().max(Vec3::splat(0.001)),
            offset: b.center(),
            density: e.body.as_ref().map_or(1., |c| c.density),
            friction: e.body.as_ref().map_or(0.65, |c| c.friction),
            ..Default::default()
        });
        world.entities.push(full.clone());
        let origin = full.transform.position + center;
        Self { world, origin, radius, full, extent: b }
    }
    pub fn camera(&self, turn: f32, elevation: f32, distance: f32, aspect: f32) -> Camera {
        let mut camera = Camera {
            fov: 36.,
            near: (self.radius * 0.018).clamp(0.005, 0.1),
            far: (self.radius * 140.).max(50.),
            ..Default::default()
        };
        let (s, c) = turn.to_radians().sin_cos();
        let (y, h) = elevation.to_radians().sin_cos();
        let axis = Vec3::new(s * h, y, c * h);
        let d = self.radius * distance / aspect.clamp(0.18, 1.);
        camera.position = self.origin + axis * d;
        camera.aim(self.origin);
        camera
    }
    pub fn separate(&self, assembly: &Assembly, gap: f32) -> Result<Scene> {
        let mut scene = self.world.clone();
        scene.get_mut(SUBJECT).unwrap().active = false;
        let base = self.full.transform.matrix();
        let center = self.extent.center();
        for (id, piece) in (4..).zip(&assembly.fragments) {
            let mut obj = piece.entity(&self.full, id, base)?;
            obj.transform.position += gap * self.full.transform.scale * (piece.0.center - center);
            scene.entities.push(obj);
        }
        Ok(scene)
    }
    pub fn impact(
        &self,
        root: &Path,
        resources: Option<&Resources>,
        camera: &Camera,
        seconds: f32,
    ) -> Result<Game> {
        let mut sim = Game::start(&self.world, root, resources)?;
        let hit = sim
            .physics
            .cast(camera.position, camera.forward(), self.radius * 32.)
            .filter(|h| h.id == SUBJECT)
            .map_or(self.origin, |h| h.point);
        sim.damage(SUBJECT, f32::MAX, hit);
        for _ in 0..(seconds.clamp(0., 30.) / STEP).round() as u32 {
            sim.advance(STEP, Input::default());
        }
        Ok(sim)
    }
}
