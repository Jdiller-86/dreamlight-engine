//! One release schedule drives both the renderer and the sound mixer.
//! Each slot is independently seeded so scrubbing, camera cuts and a change
//! of frame rate cannot alter the time, position or size of a drop.
use super::{Field, Rng, hash};
use crate::scene::{Emitter, Environment, Id, Touch};
use glam::{Vec3, Vec3Swizzles};

#[derive(Clone, Copy)]
pub(crate) struct Stream<'a> {
    pub id: Id,
    pub emitter: &'a Emitter,
    pub origin: Vec3,
    pub field: &'a Field,
    pub sky: &'a Environment,
}

pub(crate) struct Drop {
    pub release: f32,
    pub hit: f32,
    pub position: Vec3,
    pub water: bool,
    pub radius: f32,
    pub energy: f32,
    pub seed: u32,
    pub gravity: f32,
    pub speed: f32,
    pub tint: Vec3,
    pub rng: Rng,
}

// Solve h = vt + gt²/2 without cancellation at high release speeds.
fn flight(height: f32, speed: f32, g: f32) -> f32 {
    let end = (speed * speed + 2. * g * height).sqrt();
    2. * height / (speed + end).max(1e-8)
}

impl Stream<'_> {
    pub fn visit(&self, time: f32, eye: Vec3, budget: &mut usize, mut emit: impl FnMut(Drop)) {
        let Self { id, emitter: e, origin, field, sky } = *self;
        let rate = e.rate.min(60.);
        let duration = e.life.min(8.);
        if rate <= 0. || duration <= 0. || *budget == 0 || origin.xz().distance(eye.xz()) > 24. + e.radius {
            return;
        }
        let speed = e.speed.clamp(0., 50.);
        let gravity = (-e.gravity).clamp(0., 100.);
        if gravity == 0. && speed == 0. {
            return;
        }
        let phase = Rng(hash(id)).unit();
        let index = (time * rate + phase).floor() as i32;
        // Negative slot numbers give a warm start at frame zero.
        let n = ((duration + Touch::SECONDS) * rate).ceil() as usize + 2;
        let count = n.min(*budget);
        *budget -= count;
        for offset in 0..count {
            let slot = index.wrapping_sub(offset as i32);
            let seed = hash(id) ^ hash(slot as u32);
            let mut rng = Rng(seed);
            let release = (slot as f32 + rng.unit() * 0.86 - phase) / rate;
            let age = time - release;
            if age < 0. || age > duration + Touch::SECONDS {
                continue;
            }
            let point = origin.xz() + rng.circle() * rng.unit().sqrt() * e.radius;
            if !field.contains(point) || point.distance_squared(eye.xz()) > 24. * 24. {
                continue;
            }
            let bed = field.height(point);
            let mut level = field.water_level(point).unwrap_or(bed);
            if sky.water {
                level = level.max(sky.water_height);
            }
            if origin.y <= level {
                continue;
            }
            let impact = flight(origin.y - level, speed, gravity);
            let radius = e.size.clamp(0.0005, 0.02) * rng.range(0.78, 1.15);
            let tint = e.color * e.strength * rng.range(0.74, 1.19);
            if impact > duration && age > duration || age - impact >= Touch::SECONDS {
                continue;
            }
            emit(Drop {
                release,
                hit: release + impact,
                position: Vec3::new(point.x, level, point.y),
                water: level > bed + 0.0004,
                energy: ((speed + gravity * impact) * radius * 17.).clamp(0.025, 1.2),
                radius,
                gravity,
                speed,
                seed,
                tint,
                rng,
            });
        }
    }
}

#[test]
fn gravity_and_contact_times() {
    for (height, speed, g) in [(2., 0., 9.81), (3., 2., 0.), (0.001, 45., 0.001), (8., 10., 9.81)] {
        let t = flight(height, speed, g);
        assert!((height - (speed + 0.5 * g * t) * t).abs() < 0.00001);
    }
}
