//! Record the actual input for the encounter at the foot of the trail.
use anyhow::{Result, ensure};
use dreamlight::{
    physics::STEP,
    replay::{Checkpoint, Tape},
    runtime::{Game, Input},
    scene::*,
};
use glam::{Vec2, Vec3};
use std::path::Path;
fn main() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let scene = Scene::load(&root.join("Sedge.dream"))?;
    let mut game = Game::start(&scene, root, None)?;
    let mut tape = Tape::new(&scene);
    for tick in 0..752 {
        let mut input = Input::default();
        if tick < 627 && tick % 3 == 0 {
            let target = game.scene.poses()[&900].model.transform_point3(Vec3::Y * 0.824);
            let mut camera = game.camera.clone();
            camera.aim(target);
            let delta = Vec2::new(
                (camera.yaw - game.camera.yaw + 180.).rem_euclid(360.) - 180.,
                game.camera.pitch - camera.pitch,
            );
            input.look = delta * 0.208;
        }
        if tick == 635 {
            ensure!(game.interaction == Some(900), "The player cannot reach Sedge");
            input.interact = true;
        }
        tape.push(input.clone());
        game.advance(STEP, input);
        game.sounds.clear();
        game.bursts.clear();
        let point = match tick {
            58 => "Ridge",
            315 => "Descent",
            610 => "Arrival",
            635 => "Survey",
            751 => "Complete",
            _ => continue,
        };
        tape.mark(Checkpoint::sample(point, &game));
    }
    ensure!(game.won && game.score == 1, "Missing survey data");
    let prints = game.scene.impressions.iter().filter(|mark| mark.kind == Print::Pad).count();
    println!("{} frames, {prints} walker contacts", tape.ticks());
    tape.save(&root.join("Sedge.dlplay"))
}
