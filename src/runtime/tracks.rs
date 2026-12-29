//! Fixed-tick foot contacts use actual displacement after collision response.
//! These change only the play copy and never trigger a terrain or forest cook.
use super::*;

pub(super) struct Gait {
    authored: usize,
    right: bool,
    previous: [Option<usize>; 5],
    last_clip: String,
    rng: Rng,
}

impl Gait {
    pub(super) fn new(scene: &Scene) -> Self {
        Self {
            authored: scene.impressions.len(),
            right: false,
            previous: [None; 5],
            last_clip: String::new(),
            rng: Rng(494752),
        }
    }

    fn clip<'a>(&mut self, soil: &'a SoilResponse, weights: glam::Vec4, depth: f32) -> &'a str {
        // Sample the blend stochastically. Square the weights to keep an
        // isolated pebble in loam from sounding like a bed of gravel.
        let w = weights * weights;
        let draw = self.rng.unit() * w.element_sum();
        let layer = if depth >= 0.0015 && !soil.splashes.is_empty() {
            4
        } else if draw < w.x {
            0
        } else if draw < w.x + w.y {
            1
        } else if draw < w.x + w.y + w.z {
            2
        } else {
            3
        };
        let clips = if layer == 4 { &soil.splashes } else { &soil.layers[layer].clips };
        if clips.is_empty() {
            self.last_clip.clear();
            return "step";
        }
        let mut index = (self.rng.unit() * clips.len() as f32) as usize % clips.len();
        // Adjacent layers can share recordings. Prefer a different sound
        // even across a layer transition, then avoid the last local take.
        if Some(index) == self.previous[layer] || clips[index] == self.last_clip || clips[index].is_empty() {
            let other = (1..clips.len())
                .map(|k| (index + k) % clips.len())
                .filter(|&k| !clips[k].is_empty() && clips[k] != self.last_clip)
                .min_by_key(|&k| Some(k) == self.previous[layer]);
            index = other.unwrap_or_else(|| clips.iter().position(|c| !c.is_empty()).unwrap_or(index));
        }
        self.previous[layer] = Some(index);
        self.last_clip.clone_from(&clips[index]);
        if clips[index].is_empty() { "step" } else { &clips[index] }
    }
}

impl Game {
    pub(super) fn track(&mut self, mark: Imprint) {
        let touches = &mut self.scene.touches;
        touches.retain(|tap| self.time - tap.time < Touch::SECONDS);
        if touches.len() >= 32 {
            touches.remove(0);
        }
        touches.push(Touch::new(&mark, self.time));
        let list = &mut self.scene.impressions;
        let base = self.gait.authored.min(list.len());
        if base >= 32_768 {
            return;
        }
        if list.len() >= 32_768.min(base + 512) {
            list.remove(base);
        }
        list.push(mark);
    }

    pub(super) fn walking_contact(&mut self, previous: Vec3, eye: Vec3, fall_speed: f32) {
        let displacement = eye.xz() - previous.xz();
        let speed = displacement.length() / STEP;
        self.step_distance += displacement.length();
        if !self.scene.soil.footsteps {
            if self.step_distance > 1.83 {
                self.step_distance = 0.;
                let mut sound = Cue::effect("step", eye, 0.35);
                sound.sound.pitch = self.seed.range(0.83, 1.13);
                self.record_ground_contact(&sound, &[]);
                self.sounds.push(sound);
            }
            return;
        }
        let stride = self.scene.soil.stride * (0.41 + 0.159 * speed).clamp(0.46, 1.41);
        let landed = fall_speed > 2.9;
        if !landed && (speed < 0.05 || self.step_distance < stride) {
            return;
        }
        self.step_distance = if landed { 0. } else { (self.step_distance - stride).clamp(0., stride * 0.52) };
        let dir = self.camera.forward().xz().normalize_or_zero();
        let across = Vec2::new(-dir.y, dir.x);
        let side = if self.gait.right { 1. } else { -1. };
        let p = eye.xz()
            + across * (side * self.gait.rng.range(0.079, 0.108))
            + displacement.normalize_or_zero() * 0.065;
        let feet = eye.y - self.scene.player.eye_height;
        let mut pos = Vec3::new(p.x, feet, p.y);
        let force = if landed {
            (fall_speed * 0.33).clamp(1.2, 2.35)
        } else {
            (0.53 + 0.112 * speed).clamp(0.63, 1.42) * self.gait.rng.range(0.86, 1.16)
        };
        let mut clip = "step";
        let mut on_earth = false;
        if let Some(field) = self.field.as_ref().filter(|f| f.contains(p)) {
            let soil = field.sample(p);
            // Keep a bridge, box or raised deck from printing through to
            // the ground below. Scene colliders have nonzero object IDs.
            let surface = self.physics.cast(pos + Vec3::Y * 0.32, -Vec3::Y, 0.64);
            if surface.is_some_and(|hit| hit.id == 0) && (soil.height - feet).abs() < 0.30 {
                pos.y = soil.height;
                on_earth = true;
                let env = &self.scene.environment;
                let depth =
                    if env.water { field.depth(p).max(env.water_height - soil.height) } else { field.depth(p) };
                clip = self.gait.clip(&self.scene.soil, soil.weights, depth);
            }
        }
        let mut sound = Cue::effect(clip, pos, self.scene.soil.volume * force.sqrt());
        sound.sound.pitch = self.gait.rng.range(0.91, 1.083) * if landed { 0.93 } else { 1. };
        let mut marks = Vec::with_capacity(1 + usize::from(landed));
        if on_earth {
            let yaw = self.camera.yaw + side * self.gait.rng.range(2.3, 9.1);
            marks.push(Imprint {
                center: p,
                kind: if side < 0. { Print::Left } else { Print::Right },
                length: self.scene.soil.length,
                yaw,
                pressure: force,
                bearing: None,
            });
            if landed {
                marks.push(Imprint {
                    center: p - across * side * 0.194 - dir * 0.055,
                    kind: if side < 0. { Print::Right } else { Print::Left },
                    length: self.scene.soil.length,
                    yaw: self.camera.yaw - side * 5.,
                    pressure: force * 0.88,
                    bearing: None,
                });
            }
        }
        self.record_ground_contact(&sound, &marks);
        self.sounds.push(sound);
        for mark in marks {
            self.track(mark);
        }
        self.gait.right = !self.gait.right;
    }
}
