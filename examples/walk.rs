//! Author a controller replay for Canopy. Every movement passes through
//! collision, and every relay must be in range and under the crosshair.
use anyhow::{Context, Result, ensure};
use dreamlight::{
    physics::STEP,
    replay::{Checkpoint, Tape},
    runtime::{Game, Input},
    scene::*,
};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::path::Path;

struct Walk {
    game: Game,
    tape: Tape,
}
impl Walk {
    fn input(&mut self, input: Input) {
        self.tape.push(input.clone());
        self.game.advance(STEP, input);
        self.game.sounds.clear();
        self.game.bursts.clear();
    }
    fn hold(&mut self, n: usize) {
        for _ in 0..n {
            self.input(Input::default());
        }
    }
    fn mark(&mut self, name: &str) {
        self.tape.mark(Checkpoint::sample(name, &self.game));
    }
    fn angles(&self, yaw: f32, pitch: f32) -> Vec2 {
        let c = &self.game.camera;
        Vec2::new((yaw - c.yaw + 180.).rem_euclid(360.) - 180., c.pitch - pitch)
    }
    fn look(&mut self, yaw: f32, pitch: f32, n: usize) {
        let length = self.angles(yaw, pitch);
        let mut prior = 0.;
        for i in 1..=n {
            let f = i as f32 / n as f32;
            let u = f * f * (3. - 2. * f);
            self.input(Input { look: length * (u - prior), ..Default::default() });
            prior = u;
        }
    }
    fn walk(&mut self, x: f32, z: f32, yaw: f32, pitch: f32, stride: f32) -> Result<()> {
        let gaze = self.angles(yaw, pitch);
        let mut prior = 0.;
        let length = self.game.camera.position.xz().distance(Vec2::new(x, z));
        for _ in 0..320 {
            let c = &self.game.camera;
            let delta = Vec2::new(x, z) - c.position.xz();
            let remaining = delta.length();
            if remaining < 0.084 {
                return Ok(());
            }
            let t = (1. - remaining / length).clamp(0., 1.);
            let progress = t * t * (3. - 2. * t);
            let look = gaze * (progress - prior);
            let heading = delta.x.atan2(-delta.y) - (c.yaw + look.x).to_radians();
            let movement = Vec3::new(heading.sin(), 0., heading.cos()) * stride;
            self.input(Input { look, movement, ..Default::default() });
            prior = progress;
        }
        anyhow::bail!("Path to [{x}, {z}] blocked at {:?}", self.game.camera.position)
    }
    fn relay(&mut self, id: Id) -> Result<()> {
        let g = &self.game;
        let e = g.scene.get(id).context("Missing relay")?;
        let mut c = g.camera.clone();
        c.aim(g.scene.poses()[&id].model.transform_point3(e.body.as_ref().unwrap().offset));
        self.look(c.yaw, c.pitch, 39);
        self.hold(21);
        ensure!(self.game.interaction == Some(id), "Relay {id} out of reach or occluded");
        self.mark(&format!("Focus relay {}", id - 499));
        self.input(Input { interact: true, keys: vec!["E".to_owned()], ..Default::default() });
        self.hold(23);
        ensure!(self.game.score == id - 499, "Relay interaction failed");
        self.mark(&format!("Connect relay {}", id - 499));
        Ok(())
    }
}
fn main() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let scene = Scene::load(&root.join("Canopy.dream"))?;
    let mut w = Walk { game: Game::start(&scene, root, None)?, tape: Tape::new(&scene) };
    w.hold(45);
    w.mark("Start");
    w.walk(0., -2.43, -24., 0., 0.61)?;
    w.relay(500)?;
    w.look(-12., -24., 37);
    w.walk(-0.83, -5.29, -7., -33., 0.575)?;
    w.mark("Walk the exposed soil");
    w.walk(-1.14, -8.36, 17., -7., 0.56)?;
    w.relay(501)?;
    w.look(8., -5., 39);
    w.walk(-0.61, -11.64, 10., 8., 0.66)?;
    w.mark("Approach the tower");
    w.walk(-0.26, -14.15, 19., 4., 0.72)?;
    w.walk(1.07, -15.65, 36., -9., 0.58)?;
    w.relay(502)?;
    ensure!(w.game.won && w.game.playing_sequence.is_some(), "Departure did not start");
    w.hold(170);
    w.mark("Leave the platform");
    w.hold(225);
    w.mark("Cross the valley");
    w.hold(150);
    ensure!(
        w.game.grounded && w.game.playing_sequence.is_none() && w.game.diagnostics.is_empty(),
        "Walk did not finish cleanly"
    );
    w.mark("Complete");
    w.tape.save(&root.join("Canopy.dlplay"))?;
    println!("{} ticks, {} segments", w.tape.ticks(), w.tape.segments.len());
    Ok(())
}
