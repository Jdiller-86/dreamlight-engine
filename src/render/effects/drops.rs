//! Analytic, world-anchored droplets. Evaluate the small time window in
//! which drops or their impacts are visible, including when seeking a take.
use super::{CAP, Sprite};
use crate::{
    scene::{Effect, Touch},
    terrain::drops::Stream,
};
use glam::{Vec3, Vec3Swizzles};

#[derive(Default)]
pub(super) struct Drips {
    pub waves: Vec<Touch>,
    visible: Vec<Sprite>,
    budget: usize,
}

impl Drips {
    pub fn reset(&mut self) {
        self.budget = 4096;
        self.waves.clear();
        self.visible.clear();
    }

    pub fn sample(&mut self, stream: Stream, time: f32, eye: Vec3) {
        let e = stream.emitter;
        stream.visit(time, eye, &mut self.budget, |drop| {
            let mut r = drop.rng;
            let age = time - drop.release;
            let elapsed = time - drop.hit;
            let size = drop.radius;
            let tint = drop.tint;
            let point = drop.position.xz();
            let level = drop.position.y;
            let energy = drop.energy;
            if elapsed < 0. {
                let v = drop.speed + drop.gravity * age;
                let pos = Vec3::new(point.x, stream.origin.y - (drop.speed + v) * age * 0.5, point.y);
                self.visible.push(sprite(pos, -Vec3::Y * v, tint, size, 0.));
                return;
            }
            if drop.water {
                self.waves.push(Touch {
                    center: point,
                    time: drop.hit,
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
        });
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
    use crate::{
        scene::{Emitter, Environment, Terrain},
        terrain::Field,
    };
    use std::path::Path;

    #[test]
    fn gravity_and_contact_times_are_seekable() {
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
