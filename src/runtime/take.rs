//! Sample real play at the simulation clock. The result is a normal sequence,
//! including spatial one-shots and editable terrain contacts. No renderer,
//! OS timestamps or audio device are required to record a path.
use super::*;
use crate::replay::{Checkpoint, Tape};

pub(super) struct WalkTake {
    start: u64,
    inputs: Tape,
    frames: Vec<Keyframe>,
    contacts: Vec<ContactEvent>,
}

impl Game {
    pub fn start_walk_take(&mut self) {
        self.take = Some(WalkTake {
            start: self.ticks,
            inputs: Tape::new(&self.scene),
            frames: vec![Keyframe::camera(0., &self.camera)],
            contacts: vec![],
        });
    }
    pub fn walk_take_time(&self) -> Option<f32> {
        self.take.as_ref().map(|take| (self.ticks - take.start) as f32 * STEP)
    }
    pub fn finish_walk_take(&mut self, name: impl Into<String>) -> Option<Sequence> {
        let take = self.take.take()?;
        let last = take.frames.last()?.time;
        if last < STEP {
            return None;
        }
        Some(Sequence {
            name: name.into(),
            duration: (last + STEP).max(0.1),
            tracks: vec![reduce(&take.frames)],
            contacts: take.contacts,
            part_plants: !self.flying,
            ..Default::default()
        })
    }
    pub fn take_inputs(&mut self) -> Option<Tape> {
        let point = Checkpoint::sample("End", self);
        let take = self.take.as_mut()?;
        if take.inputs.segments.is_empty() || take.start != 0 {
            return None;
        }
        let mut tape = std::mem::replace(&mut take.inputs, Tape::new(&self.scene));
        tape.mark(point);
        Some(tape)
    }
    pub(super) fn sample_walk(&mut self, input: &Input) {
        if let Some(take) = &mut self.take {
            let t = (self.ticks - take.start) as f32 * STEP;
            take.frames.push(Keyframe::camera(t, &self.camera));
            let mut recorded = input.clone();
            // Retain only keys actually used as game events. Ordinary unbound
            // keyboard input has no place in a portable play recording.
            recorded.keys.retain(|key| {
                key == "Enter"
                    || self.scene.entities.iter().any(|e| {
                        e.rules.iter().any(|r| r.when == Trigger::Key && key.eq_ignore_ascii_case(&r.event))
                    })
            });
            take.inputs.push(recorded);
        }
    }
    pub(super) fn record_ground_contact(&mut self, cue: &Cue, marks: &[Imprint]) {
        if let Some(take) = &mut self.take
            && take.contacts.len() < 32768
        {
            let time = (self.ticks - take.start) as f32 * STEP;
            take.contacts.push(ContactEvent {
                time,
                position: cue.position,
                sound: Some(cue.sound.clone()),
                marks: marks.to_vec(),
            });
        }
    }
}

// Check against the actual cubic interpolator. Changes to one tangent can
// move the adjacent segment, so each refinement re-evaluates *all* samples.
// Error thresholds correspond to 2 millimetres and 0.04 degrees.
fn reduce(frames: &[Keyframe]) -> Track {
    let last = frames.len() - 1;
    let mut used = vec![0, last];
    for (i, pair) in frames.windows(2).enumerate() {
        if pair[0].lens.is_some() != pair[1].lens.is_some()
            || pair[0].transform.position.distance_squared(pair[1].transform.position) > 0.5
        {
            used.extend([i, i + 1]);
        }
    }
    for _ in 0..22 {
        used.sort_unstable();
        used.dedup();
        let tr = Track { target: 0, keys: used.iter().map(|&i| frames[i].clone()).collect() };
        let mut extra = Vec::new();
        for span in used.windows(2) {
            let start = span[0] + 1;
            let end = span[1];
            if start >= end {
                continue;
            }
            let mut best = 1.;
            let mut add = None;
            // Prevent a very long nearly stationary shot with one moving
            // endpoint from adding just one adjacent sample on each pass.
            let stride = (end - start).min(90);
            for (i, k) in frames.iter().enumerate().take(end).skip(start) {
                let pose = tr.sample(k.time).unwrap();
                let angle = (pose.transform.rotation - k.transform.rotation)
                    .to_array()
                    .map(|r| ((r + 180.).rem_euclid(360.) - 180.).abs());
                let position = pose.transform.position.distance(k.transform.position);
                let fov = (pose.fov - k.fov).abs();
                let lens = match (&k.lens, &pose.lens) {
                    (Some(a), Some(b)) => {
                        let error = (a.focus * a.aperture - b.focus * b.aperture).abs();
                        (error / 0.048).max((a.aperture - b.aperture).abs() / 0.025)
                    }
                    (None, None) => 0.,
                    _ => f32::INFINITY,
                };
                let err = lens
                    .max(position / 0.002)
                    .max(Vec3::from_array(angle).max_element() / 0.04)
                    .max(fov / 0.04);
                if err > best {
                    best = err;
                    add = Some(i);
                }
                if (i - start + 1) % stride == 0 || i + 1 == end {
                    if let Some(index) = add.take() {
                        extra.push(index);
                    }
                    best = 1.;
                }
            }
        }
        if extra.is_empty() {
            return tr;
        }
        used.extend(extra);
    }
    Track { target: 0, keys: frames.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reduction_measures_cubic_and_wraps_yaw() {
        let keys = (0..990)
            .map(|i| {
                let t = i as f32 * STEP;
                let u = ((t - 2.) * 0.8).clamp(0., std::f32::consts::TAU);
                let camera = Camera {
                    position: Vec3::new(u.cos() * 3., u.sin() * 0.35, u * 1.5),
                    yaw: (u * 70. + 354.).rem_euclid(360.),
                    ..Default::default()
                };
                Keyframe::camera(t, &camera)
            })
            .collect::<Vec<_>>();
        let fit = reduce(&keys);
        assert!(fit.keys.len() < keys.len() / 3, "{} keys", fit.keys.len());
        for k in keys {
            let v = fit.sample(k.time).unwrap().transform;
            assert!(v.position.distance(k.transform.position) <= 0.00201);
            assert!(((v.rotation.y - k.transform.rotation.y + 180.).rem_euclid(360.) - 180.).abs() <= 0.0401);
        }
    }
}
