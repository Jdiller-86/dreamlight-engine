//! Short history of the volume that parts grass around a walking actor.
//! History is captured on the physics clock. The same sample ages are
//! reconstructed from a camera track on any seek, including backwards.
use crate::{
    physics::STEP,
    scene::{Controller, Sequence},
};
use glam::Vec3;
use std::collections::VecDeque;

const SAMPLES: [usize; 6] = [0, 3, 7, 13, 21, 36];

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Passage {
    pub eyes: [Vec3; 6],
}

impl Passage {
    pub fn standing(eye: Vec3) -> Self {
        Self { eyes: [eye; 6] }
    }
    /// The body and the sweep of arms or clothing beyond the collider.
    pub fn radius(actor: &Controller) -> f32 {
        (actor.radius + 0.161).max(0.125)
    }
    pub(crate) fn sweep(&self, actor: &Controller) -> impl Iterator<Item = (Vec3, Vec3, f32, f32)> + '_ {
        let feet = Vec3::Y * actor.eye_height;
        SAMPLES.windows(2).enumerate().map(move |(i, ab)| {
            let a = self.eyes[i] - feet;
            let b = self.eyes[i + 1] - feet;
            let age = ab[0] as f32 * STEP;
            (a, b, age, ab[1] as f32 * STEP)
        })
    }
}

impl Sequence {
    fn eye_track(&self) -> Option<&crate::scene::Track> {
        self.tracks.iter().rev().find(|track| track.target == 0 && !track.keys.is_empty())
    }
    /// Preserve the walk independently so the camera can be moved to film it.
    pub fn keep_walk(&mut self) -> bool {
        if let Some(track) = self.eye_track() {
            self.walker = Some(track.clone());
            self.part_plants = true;
            true
        } else {
            false
        }
    }
    /// The keyed camera is the eye of the player when recording a walk.
    pub fn passage(&self, time: f32) -> Option<Passage> {
        if !self.part_plants {
            return None;
        }
        let camera = self.walker.as_ref().or_else(|| self.eye_track())?;
        Some(Passage {
            eyes: SAMPLES.map(|i| {
                camera.sample((time - i as f32 * STEP).max(0.)).unwrap_or_default().transform.position
            }),
        })
    }
}

#[derive(Default)]
pub(crate) struct Walk {
    history: VecDeque<Vec3>,
}
impl Walk {
    pub fn clear(&mut self) {
        self.history.clear();
    }
    pub fn advance(&mut self, eye: Vec3) {
        if self.history.front().is_some_and(|p| p.distance_squared(eye) > 1.) {
            self.clear();
        }
        if self.history.len() > SAMPLES[5] {
            self.history.pop_back();
        }
        self.history.push_front(eye);
    }
    pub fn sample(&self) -> Option<Passage> {
        let first = *self.history.back()?;
        Some(Passage { eyes: SAMPLES.map(|i| self.history.get(i).copied().unwrap_or(first)) })
    }
}

#[test]
fn a_teleport_never_cuts_a_path() {
    let mut walk = Walk::default();
    for i in 0..120 {
        walk.advance(Vec3::X * i as f32 * 0.06);
    }
    let p = walk.sample().unwrap();
    assert_eq!(p.eyes[5], Vec3::X * 83. * 0.06);
    walk.advance(Vec3::Z * 6.);
    assert_eq!(walk.sample().unwrap().eyes, [Vec3::Z * 6.; 6]);
    walk.clear();
    assert!(walk.sample().is_none());
}
