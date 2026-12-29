//! Compact gameplay input recordings. Playback drives the normal fixed tick.
//! Checkpoints detect when a content change makes a recorded route diverge.
use crate::{
    physics::STEP,
    runtime::{Game, Input},
    scene::{Id, Scene, atomic_write},
};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tape {
    pub version: u32,
    pub scene: String,
    pub segments: Vec<Span>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub ticks: u32,
    #[serde(default, skip_serializing_if = "idle")]
    pub input: Input,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<Checkpoint>,
}
fn idle(v: &Input) -> bool {
    v == &Input::default()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Driver {
    pub id: Id,
    pub position: Vec3,
    pub forward: Vec3,
    pub support: u64,
    pub guide: Option<Id>,
}
impl Driver {
    fn sample(game: &Game) -> Option<Self> {
        let id = game.pilot()?;
        let frame = game.scene.get(id)?.walker.as_ref()?.live.as_ref()?;
        let support = frame.feet.iter().enumerate().fold(0, |mask, (i, f)| mask | (u64::from(f.planted) << i));
        Some(Self {
            id,
            position: frame.model.w_axis.truncate(),
            forward: -frame.model.z_axis.truncate().normalize_or_zero(),
            support,
            guide: game.guide.map(|g| g.0),
        })
    }
    fn matches(&self, other: &Self) -> bool {
        self.id == other.id
            && self.support == other.support
            && self.guide == other.guide
            && self.position.distance(other.position) <= 0.025
            && self.forward.dot(other.forward) >= 0.999
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<Driver>,
    pub name: String,
    pub score: u32,
    pub won: bool,
    pub position: Vec3,
    pub focused: Option<Id>,
    pub grounded: bool,
    pub sequence: Option<usize>,
}

impl Checkpoint {
    pub fn sample(name: impl Into<String>, game: &Game) -> Self {
        Self {
            name: name.into(),
            driver: Driver::sample(game),
            score: game.score,
            won: game.won,
            position: game.camera.position,
            focused: game.interaction,
            grounded: game.grounded,
            sequence: game.playing_sequence.map(|p| p.0),
        }
    }
    fn verify(&self, game: &Game) -> Result<()> {
        let found = Self::sample(&self.name, game);
        ensure!(
            self.position.distance(found.position) <= 0.12
                && match (&self.driver, &found.driver) {
                    (None, None) => true,
                    (Some(a), Some(b)) => a.matches(b),
                    _ => false,
                }
                && self.score == found.score
                && self.won == found.won
                && self.focused == found.focused
                && self.grounded == found.grounded
                && self.sequence == found.sequence,
            "Playback diverged at tick {}. Expected {:?}, observed {:?}",
            game.ticks,
            self,
            found
        );
        Ok(())
    }
}

impl Tape {
    pub fn new(scene: &Scene) -> Self {
        Self { version: 1, scene: scene.name.clone(), segments: Vec::new() }
    }
    pub fn push(&mut self, input: Input) {
        if let Some(last) = self.segments.last_mut()
            && last.check.is_none()
            && last.input == input
            && last.ticks < u32::MAX
        {
            last.ticks += 1;
        } else {
            self.segments.push(Span { ticks: 1, input, check: None });
        }
    }
    pub fn mark(&mut self, point: Checkpoint) {
        if let Some(last) = self.segments.last_mut() {
            last.check = Some(point);
        }
    }
    pub fn ticks(&self) -> u64 {
        self.segments.iter().map(|s| u64::from(s.ticks)).sum()
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1 && !self.scene.is_empty(), "Unsupported input recording");
        ensure!((1..=432_000).contains(&self.ticks()), "Choose a recording from one tick to two hours long");
        for span in &self.segments {
            let i = &span.input;
            ensure!(
                span.ticks > 0
                    && i.movement.is_finite()
                    && i.movement.abs().max_element() <= 1.
                    && i.look.is_finite()
                    && i.look.abs().max_element() <= 65536.
                    && i.keys.len() <= 128
                    && i.keys.iter().all(|key| key.len() <= 128)
                    && span.check.as_ref().is_none_or(|c| c.position.is_finite()
                        && c.name.len() <= 512
                        && c.driver
                            .as_ref()
                            .is_none_or(|d| d.position.is_finite() && d.forward.is_finite() && d.id != 0)),
                "Invalid input or checkpoint in recording"
            );
        }
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        ensure!(fs::metadata(path)?.len() <= 64 * 1024 * 1024, "Input recording is larger than 64 MiB");
        let tape: Self = serde_json::from_slice(&fs::read(path)?)?;
        tape.validate()?;
        Ok(tape)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self)?;
        ensure!(bytes.len() <= 64 * 1024 * 1024, "Input recording is larger than 64 MiB");
        atomic_write(path, &bytes)
    }
}

pub struct Playback {
    tape: Tape,
    index: usize,
    elapsed: u32,
    leftover: f32,
    pub tick: u64,
    pub total: u64,
    pub checks: u32,
}
impl Playback {
    pub fn new(tape: Tape, scene: &Scene) -> Result<Self> {
        tape.validate()?;
        ensure!(
            tape.scene == scene.name,
            "This recording is for {}. Open that scene to replay it.",
            tape.scene
        );
        Ok(Self { total: tape.ticks(), tape, index: 0, elapsed: 0, leftover: 0., tick: 0, checks: 0 })
    }
    pub fn done(&self) -> bool {
        self.index == self.tape.segments.len()
    }
    pub fn next_check(&self) -> Option<&Checkpoint> {
        let span = self.tape.segments.get(self.index)?;
        span.check.as_ref().filter(|_| span.ticks == self.elapsed + 1)
    }
    pub fn advance(&mut self, game: &mut Game, dt: f32) -> Result<()> {
        self.leftover += dt.clamp(0., 0.2);
        while !self.done() && self.leftover + 1e-6 >= STEP {
            let span = self.tape.segments.get(self.index).context("Input stream ended early")?;
            ensure!(game.ticks == self.tick, "Input recording must start at the first tick");
            ensure!(game.advance(STEP, span.input.clone()) == 1, "Simulation missed a tick");
            self.leftover -= STEP;
            self.tick += 1;
            self.elapsed += 1;
            ensure!(game.next_scene.is_none(), "A recording is limited to one scene");
            if self.elapsed == span.ticks {
                self.index += 1;
                self.elapsed = 0;
                if let Some(point) = &span.check {
                    point.verify(game)?;
                    self.checks += 1;
                }
            }
        }
        Ok(())
    }
}
