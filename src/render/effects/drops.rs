//! Analytic, world-anchored droplets. Evaluate the small time window in
//! which drops or their impacts are visible, including when seeking a take.
use super::{CAP, Sprite};
use crate::scene::{Effect, Emitter, Environment, Id, Touch};
use crate::terrain::{Field, Rng, hash};
use glam::{Vec3, Vec3Swizzles};

pub(super) struct Stream<'a> {
    pub id: Id,
    pub emitter: &'a Emitter,
    pub origin: Vec3,
    pub field: &'a Field,
    pub sky: &'a Environment,
}

#[derive(Default)]
pub(super) struct Drips {
    pub waves: Vec<Touch>,
    visible: Vec<Sprite>,
    budget: usize,
}

// Solve h = vt + gt²/2 without cancellation when release speed is high.
fn flight(height: f32, speed: f32, g: f32) -> f32 {
    let end = (speed * speed + 2. * g * height).sqrt();
    2. * height / (speed + end).max(1e-8)
}

impl Drips {
    pub fn reset(&mut self) {
        self.budget = 4096;
        self.waves.clear();
        self.visible.clear();
    }

    pub fn sample(&mut self, stream: Stream, time: f32, eye: Vec3) {
        let Stream { id, emitter: e, origin, field, sky } = stream;
        let rate = e.rate.min(60.);
        let duration = e.life.min(8.);
        if rate <= 0. || duration <= 0. || self.budget == 0 || origin.xz().distance(eye.xz()) > 24. + e.radius {
            return;
        }
        let speed = e.speed.clamp(0., 50.);
        let g = (-e.gravity).clamp(0., 100.);
        if g == 0. && speed == 0. {
            return;
        }
        // Individual characteristic cadence and a jittered release time in
        // every slot. Negative slot numbers give a warm start at frame zero.
        let phase = Rng(hash(id)).unit();
        let now = time * rate + phase;
        let n = ((duration + Touch::SECONDS) * rate).ceil() as usize + 2;
        let count = n.min(self.budget);
        self.budget -= count;
        for offset in 0..count {
            let slot = (now.floor() as i32).wrapping_sub(offset as i32);
            let mut r = Rng(hash(id) ^ hash(slot as u32));
            let age = (now - slot as f32 - r.unit() * 0.86) / rate;
            if age < 0. || age > duration + Touch::SECONDS {
                continue;
            }
            let point = origin.xz() + r.circle() * r.unit().sqrt() * e.radius;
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
            let hit = flight(origin.y - level, speed, g);
            let size = e.size.clamp(0.0005, 0.02) * r.range(0.78, 1.15);
            let tint = e.color * e.strength * r.range(0.74, 1.19);
            if age < hit {
                if age > duration {
                    continue;
                }
                let pos = Vec3::new(point.x, origin.y - (speed + g * age * 0.5) * age, point.y);
                self.visible.push(sprite(pos, -Vec3::Y * (speed + g * age), tint, size, 0.));
                continue;
            }
            if hit > duration {
                continue;
            }
            let elapsed = age - hit;
            if elapsed >= Touch::SECONDS {
                continue;
            }
            let energy = ((speed + g * hit) * size * 17.).clamp(0.025, 1.2);
            if level > bed + 0.0004 {
                self.waves.push(Touch {
                    center: point,
                    time: time - elapsed,
                    length: (size * 17.).clamp(0.032, 0.142),
                    pressure: energy,
                });
            }
            // The splash is a second set of short ballistic arcs emitted
            // at impact. Stop at the return to the surface.
            if elapsed < 0.25 && e.spread > 0. {
                for _ in 0..5 {
                    let d = r.circle();
                    let v = Vec3::new(d.x * e.spread, r.range(0.58, 1.71), d.y * e.spread)
                        * r.range(0.38, 0.89)
                        * energy.sqrt();
                    let life = (v.y * 2. / 9.81).min(0.25);
                    if elapsed >= life {
                        continue;
                    }
                    let pos = Vec3::new(point.x, level, point.y) + v * elapsed
                        - Vec3::Y * (4.905 * elapsed * elapsed);
                    self.visible.push(sprite(
                        pos,
                        v - Vec3::Y * (9.81 * elapsed),
                        tint,
                        size * 0.56,
                        elapsed / life,
                    ));
                }
            }
        }
    }

    pub fn finish(&mut self, out: &mut Vec<Sprite>) {
        // Recent, energetic impacts get priority after player contacts.
        self.waves
            .sort_unstable_by(|a, b| (b.time + 0.11 * b.pressure).total_cmp(&(a.time + 0.11 * a.pressure)));
        self.waves.truncate(8);
        let n = self.visible.len().min(CAP.saturating_sub(out.len()));
        out.extend_from_slice(&self.visible[..n]);
    }
}
fn sprite(p: Vec3, v: Vec3, color: Vec3, radius: f32, fade: f32) -> Sprite {
    Sprite {
        position: p.extend(radius).into(),
        tint: color.extend(fade).into(),
        motion: v.extend(Effect::Drops as u32 as f32).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Terrain;
    use std::path::Path;

    #[test]
    fn gravity_and_contact_times_are_seekable() {
        for (height, speed, g) in [(2., 0., 9.81), (3., 2., 0.), (0.001, 45., 0.001), (8., 10., 9.81)] {
            let t = flight(height, speed, g);
            assert!((height - (speed + 0.5 * g * t) * t).abs() < 0.00001);
        }
        let f =
            Field::load(&Terrain { resolution: 16, size: 8., ..Default::default() }, Path::new(".")).unwrap();
        let water = Environment { water: true, water_height: 0.08, ..Default::default() };
        let e = Emitter { rate: 5., ..Emitter::drops() };
        let mut drops = Drips::default();
        let mut test = |time, sky: &Environment| {
            drops.reset();
            let source = Stream { id: 9, emitter: &e, origin: Vec3::Y * 1.7, field: &f, sky };
            drops.sample(source, time, Vec3::ZERO);
            let mut sprites = Vec::new();
            drops.finish(&mut sprites);
            (drops.waves.clone(), sprites.iter().map(|s| s.position).collect::<Vec<_>>())
        };
        let saved = test(1.18, &water);
        assert!(!saved.0.is_empty() && !saved.1.is_empty());
        assert!(saved.0.iter().all(|t| t.time <= 1.18 && t.time > 1.18 - Touch::SECONDS));
        assert_ne!(saved, test(9.45, &water));
        assert!(test(1.18, &Environment::default()).0.is_empty());
        assert_eq!(saved, test(1.18, &water));
    }
}
