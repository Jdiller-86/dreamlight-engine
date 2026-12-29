//! Schedule landings from the *same* stance boundaries that generate the
//! foot arc. Seeking, changing the movie rate or replaying fixed ticks
//! does not change which pad touched down, where, or with which sound.
use super::*;
use crate::{audio::Cue, terrain::hash};
use std::{collections::HashMap, ops::Range};

#[derive(Clone, Debug, PartialEq)]
pub struct Landing {
    pub time: f32,
    pub leg: usize,
    pub position: Vec3,
    pub mark: Imprint,
    pub seed: u32,
}
impl Walker {
    /// Time range is open at the start and closed at the end. Work backwards
    /// so long-running loops can be sought without replaying their history.
    pub fn contacts(
        &self,
        course: &Course,
        field: Option<&Field>,
        span: Range<f32>,
        limit: usize,
    ) -> Vec<Landing> {
        let mut out = Vec::new();
        if course.length <= 1e-4 || span.end <= span.start || limit == 0 || self.legs.is_empty() {
            return out;
        }
        let stride = course.stride(self);
        let hold = self.stance * 0.5;
        let surface = self.surface(field, course.floor);
        let last = if course.closed { self.speed * span.end } else { course.distance(self, span.end) };
        let cycles = (course.length / stride).round();
        for (i, leg) in self.legs.iter().enumerate() {
            // One extra candidate handles a clipped last swing as well as
            // roundoff at an exact boundary. Filter by time after inversion.
            let mut k = (last / stride + leg.phase + hold).floor() as i64 + 1;
            for _ in 0..limit + 2 {
                let goal = k as f32 - leg.phase;
                k -= 1;
                if !course.closed && goal - 1. + hold >= cycles {
                    continue;
                }
                let t = course.time_at(self, (goal - hold) * stride);
                if t <= span.start || (!course.closed && t <= 0.) {
                    break;
                }
                if t > span.end {
                    continue;
                }
                let stop = course.at(goal * stride);
                let foot = surface.plant(leg, stop, course.scale);
                out.push(self.landing(&foot, i, course.scale, stop.forward, t, k as u32));
            }
        }
        out.sort_by(|a, b| a.time.total_cmp(&b.time));
        if out.len() > limit {
            out.drain(..out.len() - limit);
        }
        out
    }
    pub(super) fn landing(
        &self,
        foot: &Foot,
        i: usize,
        scale: f32,
        forward: Vec2,
        t: f32,
        serial: u32,
    ) -> Landing {
        let leg = &self.legs[i];
        let mark = Imprint {
            center: foot.center.xz(),
            kind: self.print,
            yaw: forward.x.atan2(-forward.y).to_degrees(),
            length: (leg.radius * 2.1 * scale).clamp(0.025, 1.6),
            pressure: self.pressure.clamp(0.01, 4.),
            bearing: (self.print == Print::Pad && self.settlement > 0.).then(|| {
                let n = foot.rotation * Vec3::Y;
                let gradient = -n.xz() / n.y.max(0.05);
                at(gradient, foot.center.y)
            }),
        };
        Landing {
            time: t,
            leg: i,
            position: foot.center,
            mark,
            seed: hash(serial.wrapping_mul(977) ^ i as u32),
        }
    }
    pub fn sounds(&self, landing: &Landing, scene: &Scene, field: Option<&Field>) -> Vec<Cue> {
        let mut sounds = Vec::with_capacity(2);
        if self.volume <= 0. {
            return sounds;
        }
        let mut seed = crate::terrain::Rng(landing.seed);
        let p = landing.position;
        let soil = &scene.soil;
        if let Some(f) = field.filter(|f| soil.footsteps && f.contains(p.xz())) {
            let cell = f.sample(p.xz());
            let weight = cell.weights * cell.weights;
            let depth = if scene.environment.water {
                f.depth(p.xz()).max(scene.environment.water_height - cell.height)
            } else {
                f.depth(p.xz())
            };
            let clips = if depth >= 0.0015 && !soil.splashes.is_empty() {
                &soil.splashes
            } else {
                let mut cursor = seed.unit() * weight.element_sum();
                let channel = weight
                    .to_array()
                    .iter()
                    .position(|w| {
                        cursor -= *w;
                        cursor <= 0.
                    })
                    .unwrap_or(0);
                &soil.layers[channel].clips
            };
            let clip = clips
                .get(hash(landing.seed ^ 0x82ca) as usize % clips.len().max(1))
                .map_or("step", |s| s.as_str());
            let mut cue = Cue::effect(clip, p, self.volume * self.pressure.sqrt() * seed.range(0.79, 1.02));
            cue.sound.pitch = seed.range(0.81, 0.994);
            cue.sound.radius = 12.;
            sounds.push(cue);
        }
        if !self.clips.is_empty() {
            let clip = &self.clips[(hash(landing.seed ^ 0xf3e2) as usize) % self.clips.len()];
            let mut cue =
                Cue::effect(clip, p + Vec3::Y * (self.balance * 0.83), self.volume * seed.range(0.72, 0.94));
            cue.sound.pitch = seed.range(0.71, 0.876);
            cue.sound.radius = 16.;
            sounds.push(cue);
        }
        sounds
    }
}

/// A rig already resting on the ground has weight before it takes its
/// first step. Include those prints without inventing a sound or an event.
pub(crate) fn resting_prints(
    scene: &Scene,
    poses: &HashMap<Id, Pose>,
    field: Option<&Field>,
    marks: &mut Vec<Imprint>,
) {
    for e in &scene.entities {
        let Some(w) = e.walker.as_ref() else { continue };
        if w.settlement <= 0. || w.print != Print::Pad || w.pressure <= 0. || !poses[&e.id].active {
            continue;
        }
        let course = Course::build(poses[&e.parent].model * e.transform.matrix(), w);
        let start = w.sample(&course, field, w.offset);
        for (i, f) in start.feet.iter().enumerate() {
            if marks.len() >= 4096 {
                return;
            }
            if f.planted {
                marks.push(w.landing(f, i, course.scale, course.at(f.station).forward, 0., 0).mark);
            }
        }
    }
}

/// Return contacts for an arbitrary non-game clock. A live simulation
/// already committed its impressions, so it must not get a second set.
pub fn preview_landings(
    scene: &Scene,
    poses: &HashMap<Id, Pose>,
    field: Option<&Field>,
    span: Range<f32>,
    preview: Option<Id>,
    limit: usize,
    mut emit: impl FnMut(&Walker, Landing),
) {
    for e in &scene.entities {
        let Some(w) = &e.walker else {
            continue;
        };
        let offset = match preview {
            Some(id) if id == e.id => 0.,
            Some(_) => continue,
            None if w.playing => w.offset,
            None => continue,
        };
        if w.live.is_some() || !poses[&e.id].active {
            continue;
        }
        let parent = poses[&e.parent].model;
        let path = Course::build(parent * e.transform.matrix(), w);
        for mut contact in w.contacts(&path, field, span.start + offset..span.end + offset, limit) {
            contact.time -= offset;
            emit(w, contact);
        }
    }
}
