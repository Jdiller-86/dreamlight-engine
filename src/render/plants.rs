//! Compact analytic interaction field. The walker contributes a swept
//! capsule with a decaying response. Other objects supply local cylinders.
//! The response is shared by motion vectors, visible geometry and shadow maps.
use super::frame::Options;
use crate::scene::{Id, Pose, Scene};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::HashMap;

const LIMIT: usize = 12;
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Zone {
    origin: Vec3,
    path: Vec3,
    radius: f32,
    height: f32,
    force: [f32; 2],
    inv_length2: f32,
}
#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub(super) struct Field {
    lo: Vec3,
    hi: Vec3,
    count: usize,
    zones: [Zone; LIMIT],
}

impl Field {
    pub(super) fn bounds(&self) -> Option<crate::geometry::Bounds> {
        self.active().then_some(crate::geometry::Bounds { min: self.lo, max: self.hi })
    }
    pub fn active(&self) -> bool {
        self.count != 0
    }
    // Redraw immediately where an affected plant or its ground shadow
    // can enter a cascade fade. The outer cascades follow the wind cadence.
    pub fn reach(&self, eye: Vec3, sun: Vec3) -> f32 {
        if !self.active() {
            return 0.;
        }
        (self.hi - eye).abs().max((self.lo - eye).abs()).length()
            + 0.7
            + 2. * sun.xz().length() / sun.y.max(0.02)
    }
    pub fn build(scene: &Scene, poses: &HashMap<Id, Pose>, eye: Vec3, options: &Options) -> Self {
        let mut field = Self::default();
        if options.baking || options.capture {
            return field;
        }
        if let Some(path) = options.passage {
            let c = &scene.player;
            let response = |age: f32| {
                let t = (age / 0.60).clamp(0., 1.);
                (1. - t) * (1. - t) * (1. + 2. * t)
            };
            for (a, b, t, u) in path.sweep(c) {
                if a.distance_squared(b) > 2.25 {
                    break;
                }
                if t > 0. && a.distance_squared(b) < 0.000001 {
                    continue;
                }
                field.add(
                    a,
                    b,
                    crate::passage::Passage::radius(c),
                    c.eye_height + 0.15,
                    [response(t), response(u)],
                );
            }
        }
        let mut candidates = Vec::new();
        for e in &scene.entities {
            let Some(v) = &e.plant_volume else {
                continue;
            };
            if v.strength <= 0. {
                continue;
            }
            let Some(pose) = poses.get(&e.id).filter(|p| p.active) else { continue };
            let pos = pose.model.transform_point3(v.offset);
            let d = pos.distance_squared(eye);
            if d < (50. + v.radius + v.height).powi(2) {
                candidates.push((d, pos, v));
            }
        }
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, pos, v) in candidates.into_iter().take(LIMIT - field.count) {
            field.add(pos, pos, v.radius, v.height, [v.strength; 2]);
        }
        field
    }
    fn add(&mut self, a: Vec3, b: Vec3, r: f32, height: f32, force: [f32; 2]) {
        let i = self.count;
        let mut low = a.min(b) - Vec3::splat(r);
        let mut high = a.max(b) + Vec3::splat(r) + Vec3::Y * height;
        if i != 0 {
            low = low.min(self.lo);
            high = high.max(self.hi);
        }
        self.lo = low;
        self.hi = high;
        self.count += 1;
        self.zones[i] = Zone {
            origin: a,
            path: b - a,
            radius: r,
            height,
            force,
            inv_length2: 1. / a.xz().distance_squared(b.xz()).max(0.00001),
        };
    }
    // A whole stem tilts together. Solve this once for an affected
    // instance, letting the vertex stage integrate the contact up the stem.
    pub fn lean(&self, root: Vec3, radius: f32, flex: f32) -> Vec3 {
        if !self.active() {
            return Vec3::ZERO;
        }
        let mut weighted = Vec2::ZERO;
        let mut norm = 0.;
        let mut peak = 0f32;
        for zone in &self.zones[..self.count] {
            let path = zone.path;
            let q = root - zone.origin;
            let t = (q.xz().dot(path.xz()) * zone.inv_length2).clamp(0., 1.);
            let d = q - t * path;
            let dy = d.y - d.y.clamp(0., zone.height);
            let range = zone.radius + radius;
            let r2 = d.xz().length_squared() + dy * dy;
            if r2 >= range * range {
                continue;
            }
            let u = r2.sqrt() / range;
            let [start, end] = zone.force;
            let force = (start + (end - start) * t) * (1. - u * u * (3. - 2. * u));
            let reach = d.xz() - 0.21 * path.xz();
            let dir = reach / (reach.length_squared() + 0.008).sqrt();
            weighted += dir * force * force;
            norm += force * force;
            peak = peak.max(force);
        }
        if peak < 0.001 {
            return Vec3::ZERO;
        }
        let force = weighted * (peak * flex * 2.4 / norm);
        // A small axial compression remains when the actor is directly
        // above the root and outward pushes cancel one another.
        let mut tilt = Vec3::new(force.x, 1., force.y).normalize() - Vec3::Y;
        tilt.y -= 0.24 * (peak * flex).min(1.) / (1. + 4. * force.length_squared());
        tilt
    }
    pub fn overlaps(&self, p: Vec3, half: Vec3) -> bool {
        self.active() && (p + half).cmpge(self.lo).all() && (p - half).cmple(self.hi).all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        passage::Passage,
        scene::{Entity, PlantVolume},
    };
    #[test]
    fn moving_and_stationary_sources_have_bounded_costs() {
        let mut s = Scene::default();
        let mut o =
            Options { passage: Some(Passage::standing(Vec3::Y * s.player.eye_height)), ..Default::default() };
        let f = Field::build(&s, &s.poses(), Vec3::Y, &o);
        assert_eq!(f.count, 1);
        assert!(f.overlaps(Vec3::ZERO, Vec3::ZERO));
        assert!(!f.overlaps(Vec3::Y * 3., Vec3::splat(0.1)));
        for id in 1..24 {
            let mut source = Entity::new(id, "Walker", Vec3::X * id as f32);
            source.plant_volume = Some(PlantVolume::default());
            s.entities.push(source);
        }
        let field = Field::build(&s, &s.poses(), Vec3::Y, &o);
        assert_eq!(field.count, LIMIT);
        assert!(!field.overlaps(Vec3::X * 20., Vec3::ZERO));
        o.capture = true;
        assert!(!Field::build(&s, &s.poses(), Vec3::Y, &o).active());
    }
}
