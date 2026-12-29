//! Fixed-step physics bridge. The serialized scene never contains Rapier handles.
use crate::{
    assets::Model,
    render::Resources,
    scene::*,
    terrain::{self, Field},
};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use rapier3d::{
    control::{CharacterAutostep, CharacterLength, KinematicCharacterController},
    parry::utils::Array2,
    prelude as r,
};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

/// Hull cooking runs during level preparation, never on a normal impact.
/// Rapier shape clones share their actual mesh data.
pub(crate) struct CookedBreak {
    pub assembly: crate::fracture::Assembly,
    scale: Vec3,
    hulls: Vec<Option<r::SharedShape>>,
}
impl CookedBreak {
    pub fn new(assembly: crate::fracture::Assembly, scale: Vec3) -> Self {
        let hulls = assembly
            .fragments
            .par_iter()
            .map(|part| {
                let model = &part.0.model;
                let points: Vec<_> = model
                    .parts
                    .iter()
                    .flat_map(|p| {
                        p.geometry
                            .vertices
                            .iter()
                            .map(|v| vector(model.rest[p.node].transform_point3(v.p()) * scale))
                    })
                    .collect();
                r::SharedShape::convex_hull(&points)
            })
            .collect();
        Self { assembly, scale, hulls }
    }
}

pub const STEP: f32 = 1. / 60.;
fn vector(v: Vec3) -> r::Vector {
    r::Vector::from_array(v.to_array())
}
fn vec3(v: r::Vector) -> Vec3 {
    Vec3::from_array(v.to_array())
}
fn pose(m: Mat4) -> r::Pose {
    let (_, rotation, position) = m.to_scale_rotation_translation();
    r::Pose::from_parts(vector(position), r::Rotation::from_array(rotation.normalize().to_array()))
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub id: Id,
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}
#[derive(Default)]
pub struct Physics {
    pub world: r::PhysicsWorld,
    handles: HashMap<Id, r::RigidBodyHandle>,
    instances: HashMap<Id, Vec<r::ColliderHandle>>,
    surface: Option<r::ColliderHandle>,
    contacts: HashSet<(Id, Id)>,
}
fn ground(f: &Field) -> r::ColliderBuilder {
    // Rapier rows are Z coordinates. Array2 stores them column-major.
    let heights = Array2::from_fn(f.stride, f.stride, |z, x| f.cells[z * f.stride + x].height);
    r::ColliderBuilder::heightfield(heights, r::Vector::new(f.spec.size, 1., f.spec.size)).friction(0.88)
}
fn collider(b: &Body, scale: Vec3, model: Option<(&Model, i32)>) -> Result<r::ColliderBuilder> {
    let h = (b.extents * scale.abs()).max(Vec3::splat(0.001));
    let shape = match b.shape {
        Collider::Box => r::ColliderBuilder::cuboid(h.x, h.y, h.z),
        Collider::Sphere => r::ColliderBuilder::ball(h.max_element()),
        Collider::Capsule => {
            let radius = h.x.max(h.z);
            r::ColliderBuilder::capsule_y((h.y - radius).max(0.), radius)
        }
        Collider::Triangles | Collider::Hull => {
            let (model, index) = model.context("Mesh collider requires a loaded mesh")?;
            let mut v = vec![];
            let mut ix = vec![];
            for part in model.parts_for(index) {
                let m = if index < 0 { model.rest[part.node] } else { Mat4::IDENTITY };
                let start = v.len() as u32;
                v.extend(part.geometry.vertices.iter().map(|s| vector(m.transform_point3(s.p()) * scale)));
                ix.extend(
                    part.geometry
                        .indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|t| [start + t[0], start + t[1], start + t[2]]),
                );
            }
            ensure!(v.len() >= 3, "Empty collision geometry");
            if b.shape == Collider::Hull {
                r::ColliderBuilder::convex_hull(&v).context("Hull needs noncoplanar positions")?
            } else {
                ensure!(b.motion != MotionType::Dynamic, "Use a convex hull for a dynamic body");
                r::ColliderBuilder::trimesh(v, ix).map_err(|e| anyhow::anyhow!("Collision mesh: {e:?}"))?
            }
        }
    };
    Ok(shape
        .density(b.density.max(0.0001))
        .friction(b.friction.clamp(0., 5.))
        .restitution(b.bounce.clamp(0., 1.))
        .sensor(b.sensor)
        .translation(vector(b.offset * scale)))
}
impl Physics {
    pub fn build(scene: &Scene, field: Option<&Field>, resources: Option<&Resources>) -> Result<Self> {
        Self::build_with(scene, field, resources, &HashMap::new())
    }
    pub(crate) fn build_with(
        scene: &Scene,
        field: Option<&Field>,
        resources: Option<&Resources>,
        surfaces: &HashMap<Id, Vec<terrain::Placement>>,
    ) -> Result<Self> {
        let mut sim = Self::default();
        sim.world.integration_parameters.dt = STEP;
        sim.world.gravity = r::Vector::new(0., -9.81, 0.);
        if let Some(f) = field {
            sim.update_ground(f);
        }
        let transforms = scene.poses();
        for e in &scene.entities {
            let Some(b) = &e.body else { continue };
            let pose = transforms[&e.id];
            let model = e.mesh.as_ref().and_then(|m| resources?.model(&m.source).map(|v| (v, m.part)));
            if let Some(s) = &e.scatter {
                ensure!(
                    b.motion == MotionType::Static && !matches!(b.shape, Collider::Triangles | Collider::Hull),
                    "Scatter colliders use static boxes, spheres or capsules ({})",
                    e.name
                );
                let generated;
                let points = if let Some(set) = surfaces.get(&e.id) {
                    set.as_slice()
                } else if let Some(set) = resources.and_then(|r| r.placements(e.id)) {
                    set
                } else {
                    ensure!(
                        s.on_mesh.is_none(),
                        "Prepare the host mesh for {} before building physics",
                        e.name
                    );
                    generated = terrain::scatter(s, pose.model, field);
                    generated.as_slice()
                };
                let mut handles = Vec::with_capacity(points.len());
                for point in points {
                    let (scale, rot, p) = point.model.to_scale_rotation_translation();
                    let mut c = collider(b, scale, None)?.user_data(e.id as u128).enabled(pose.active).build();
                    c.set_position(r::Pose::from_parts(
                        vector(p + rot * (b.offset * scale)),
                        r::Rotation::from_array(rot.to_array()),
                    ));
                    handles.push(sim.world.insert_collider(c, None));
                }
                sim.instances.insert(e.id, handles);
            } else {
                sim.insert(e, pose.model, pose.active, model).with_context(|| format!("Body on {}", e.name))?;
            }
        }
        sim.world.detect_collisions(&(), &());
        Ok(sim)
    }
    pub fn update_ground(&mut self, f: &Field) {
        if let Some(old) = self.surface.take() {
            self.world.remove_collider(old);
        }
        self.surface = Some(self.world.insert_collider(ground(f), None));
    }
    pub fn insert(
        &mut self,
        e: &Entity,
        model_matrix: Mat4,
        active: bool,
        model: Option<(&Model, i32)>,
    ) -> Result<()> {
        let Some(b) = &e.body else { return Ok(()) };
        let (scale, _, _) = model_matrix.to_scale_rotation_translation();
        let c = collider(b, scale, model)?;
        self.attach(e.id, b, model_matrix, active, c);
        Ok(())
    }
    pub(crate) fn insert_fragment(
        &mut self,
        part: &mut Entity,
        prepared: &CookedBreak,
        index: usize,
    ) -> Result<()> {
        let pose = part.transform.matrix();
        let scale = part.transform.scale;
        if prepared.scale.abs_diff_eq(scale, 1e-5) {
            if let Some(hull) = prepared.hulls[index].clone() {
                let body = part.body.as_ref().context("Missing fragment body")?;
                let collider = r::ColliderBuilder::new(hull)
                    .density(body.density)
                    .friction(body.friction.clamp(0., 5.))
                    .restitution(body.bounce);
                self.attach(part.id, body, pose, true, collider);
                return Ok(());
            }
        } else {
            let model = &prepared.assembly.fragments[index].0.model;
            if self.insert(part, pose, true, Some((model, -1))).is_ok() {
                return Ok(());
            }
        }
        // A flat sheet has no convex volume. Keep it as a thin box.
        part.body.as_mut().context("Missing fragment body")?.shape = Collider::Box;
        self.insert(part, pose, true, None)
    }
    fn attach(&mut self, id: Id, b: &Body, model_matrix: Mat4, active: bool, c: r::ColliderBuilder) {
        let rb = match b.motion {
            MotionType::Dynamic => r::RigidBodyBuilder::dynamic(),
            MotionType::Kinematic => r::RigidBodyBuilder::kinematic_position_based(),
            MotionType::Static => r::RigidBodyBuilder::fixed(),
        }
        .pose(pose(model_matrix))
        .linvel(vector(b.velocity))
        .ccd_enabled(b.ccd)
        .enabled(active)
        .user_data(id as u128);
        let (handle, _) = self.world.insert(rb, c.user_data(id as u128));
        self.handles.insert(id, handle);
    }
    pub fn remove(&mut self, id: Id) {
        if let Some(h) = self.handles.remove(&id) {
            self.world.remove_body(h);
        }
        if let Some(group) = self.instances.remove(&id) {
            for h in group {
                self.world.remove_collider(h);
            }
        }
    }
    pub fn transform(&self, id: Id) -> Option<(Vec3, Quat)> {
        let b = self.world.bodies.get(*self.handles.get(&id)?)?;
        Some((vec3(b.translation()), Quat::from_array(b.rotation().to_array())))
    }
    pub fn velocity(&self, id: Id) -> Option<Vec3> {
        self.world.bodies.get(*self.handles.get(&id)?).map(|b| vec3(b.linvel()))
    }
    fn body(&mut self, id: Id) -> Option<&mut r::RigidBody> {
        self.world.bodies.get_mut(*self.handles.get(&id)?)
    }
    pub fn set_enabled(&mut self, id: Id, active: bool) {
        if let Some(body) = self.body(id) {
            body.set_enabled(active);
        }
        if let Some(set) = self.instances.get(&id) {
            for &h in set {
                self.world.colliders[h].set_enabled(active);
            }
        }
    }
    pub fn teleport(&mut self, id: Id, m: Mat4) {
        if let Some(body) = self.body(id) {
            body.set_position(pose(m), true);
        }
    }
    pub fn impulse(&mut self, id: Id, force: Vec3) {
        if let Some(body) = self.body(id) {
            body.apply_impulse(vector(force), true);
        }
    }
    pub fn spin(&mut self, id: Id, spin: Vec3) {
        if let Some(body) = self.body(id) {
            body.set_angvel(vector(spin), true);
        }
    }
    pub fn cast(&self, origin: Vec3, direction: Vec3, range: f32) -> Option<Hit> {
        let dir = direction.try_normalize()?;
        let (handle, hit) = self.world.cast_ray_and_get_normal(
            &r::Ray::new(vector(origin), vector(dir)),
            range,
            true,
            r::QueryFilter::default().exclude_sensors(),
        )?;
        Some(Hit {
            id: self.world.colliders[handle].user_data as Id,
            point: origin + dir * hit.time_of_impact,
            normal: vec3(hit.normal),
            distance: hit.time_of_impact,
        })
    }
    pub fn walk(&self, c: &Controller, eye: Vec3, delta: Vec3) -> (Vec3, bool, Vec<Id>) {
        let radius = c.radius.max(0.06);
        let hh = ((c.eye_height + 0.14) * 0.5).max(radius);
        let feet = eye - Vec3::Y * c.eye_height;
        let shape = r::Capsule::new_y(hh - radius, radius);
        let mut ctrl = KinematicCharacterController {
            offset: CharacterLength::Absolute(0.014),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(0.34),
                min_width: CharacterLength::Absolute(0.18),
                include_dynamic_bodies: false,
            }),
            max_slope_climb_angle: 48_f32.to_radians(),
            min_slope_slide_angle: 49_f32.to_radians(),
            snap_to_ground: Some(CharacterLength::Absolute(0.24)),
            ..Default::default()
        };
        if delta.y > 0. {
            ctrl.snap_to_ground = None;
        }
        let query = self.world.query_pipeline_with_filter(r::QueryFilter::default().exclude_sensors());
        let pos = r::Pose::from_translation(vector(feet + Vec3::Y * hh));
        let mut touched = vec![];
        let m = ctrl.move_shape(STEP, &query, &shape, &pos, vector(delta), |hit| {
            let id = self.world.colliders[hit.handle].user_data as Id;
            if id != 0 && !touched.contains(&id) {
                touched.push(id);
            }
        });
        (eye + vec3(m.translation), m.grounded, touched)
    }
    pub fn step(&mut self, scene: &mut Scene) -> Vec<(Id, Id)> {
        let transforms = scene.poses();
        for (&id, &h) in &self.handles {
            let Some(p) = transforms.get(&id) else { continue };
            let b = &mut self.world.bodies[h];
            if p.active != b.is_enabled() {
                b.set_enabled(p.active);
            }
            if !p.active {
                continue;
            }
            if b.is_kinematic() {
                b.set_next_kinematic_position(pose(p.model));
            }
            if b.is_fixed() {
                let m = pose(p.model);
                if b.position() != &m {
                    b.set_position(m, true);
                }
            }
        }
        for (&id, handles) in &self.instances {
            if let Some(p) = transforms.get(&id)
                && let Some(&first) = handles.first()
                && self.world.colliders[first].is_enabled() != p.active
            {
                for &h in handles {
                    self.world.colliders[h].set_enabled(p.active);
                }
            }
        }
        self.world.step();
        for e in &mut scene.entities {
            if e.body.as_ref().is_some_and(|b| b.motion == MotionType::Dynamic)
                && let Some((p, q)) = self.transform(e.id)
            {
                e.transform.position = p;
                e.transform.set_quat(q);
            }
        }
        let mut pairs = HashSet::new();
        let mut insert = |a: r::ColliderHandle, b: r::ColliderHandle| {
            let i = self.world.colliders[a].user_data as Id;
            let j = self.world.colliders[b].user_data as Id;
            if i != j {
                pairs.insert((i.min(j), i.max(j)));
            }
        };
        for pair in self.world.contact_pairs() {
            if pair.has_any_active_contact() {
                insert(pair.collider1, pair.collider2);
            }
        }
        for (a, _, b, _, active) in self.world.intersection_pairs() {
            if active {
                insert(a, b);
            }
        }
        let mut started: Vec<_> = pairs.difference(&self.contacts).copied().collect();
        started.sort_unstable();
        self.contacts = pairs;
        started
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    #[test]
    fn terrain_height_physics_and_controller_agree() {
        let mut s = Scene {
            terrain: Some(Terrain { resolution: 32, size: 32., ..Default::default() }),
            ..Default::default()
        };
        let mut field = Field::load(s.terrain.as_ref().unwrap(), Path::new(".")).unwrap();
        field.apply(&Stroke { center: glam::Vec2::new(2., 4.), amount: 2., radius: 2., ..Default::default() });
        let mut e = Entity::new(1, "dynamic", Vec3::new(-3., 4., 0.)).with_mesh("cube");
        e.body = Some(Body { motion: MotionType::Dynamic, ..Default::default() });
        s.entities.push(e);
        let mut sim = Physics::build(&s, Some(&field), None).unwrap();
        let ray = sim.cast(Vec3::new(2., 7., 4.), -Vec3::Y, 20.).unwrap();
        assert!((ray.point.y - 2.).abs() < 0.002);
        let mut landings = 0;
        for _ in 0..180 {
            landings += sim.step(&mut s).len();
        }
        assert!(landings >= 1);
        assert!((s.entities[0].transform.position.y - 0.5).abs() < 0.02);
        let (eye, grounded, _) = sim.walk(&s.player, Vec3::new(0., 1.67, 0.), Vec3::new(0.1, -0.1, 0.));
        assert!(grounded && eye.x > 0.09 && eye.y > 1.64);
        sim.impulse(1, Vec3::Y * 4.);
        sim.step(&mut s);
        assert!(s.entities[0].transform.position.y > 0.53);
    }
}
