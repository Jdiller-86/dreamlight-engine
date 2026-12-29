//! Record the descent and steer Sedge back up the trail with ordinary controller input.
use anyhow::{Result, ensure};
use dreamlight::{
    physics::STEP,
    replay::{Checkpoint, Tape},
    runtime::{Game, Input},
    scene::*,
};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::path::Path;
fn main() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let scene = Scene::load(&root.join("Sedge.dream"))?;
    let mut game = Game::start(&scene, root, None)?;
    let mut tape = Tape::new(&scene);
    let actor = scene.get(900).unwrap();
    let model = dreamlight::assets::load(root, &actor.mesh.as_ref().unwrap().source)?;
    let mut previous: Option<Vec<Option<Vec3>>> = None;
    let mut peak = (0_f32, 0);
    let mut min_support = 6;
    let mut max_slide = 0_f32;
    let mut finish = None;
    let mut driven = 0.;
    let mut yaw = 0_f32;
    for tick in 0..2110 {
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
        if tick > 673 && !game.won {
            let Some((point, _)) = game.waypoint() else { anyhow::bail!("Missing guide at {tick}") };
            let aim = (point - game.player_position()).xz();
            let goal = aim.x.atan2(-aim.y).to_degrees();
            let delta = (goal - game.camera.yaw + 180.).rem_euclid(360.) - 180.;
            yaw += 0.24 * ((delta * 0.091).clamp(-1.65, 1.65) - yaw);
            let pitch = if game.score < 2 { -15.3 } else { -10.8 };
            if tick % 3 == 0 {
                input.look = Vec2::new(yaw * 2.6, (game.camera.pitch - pitch) * 0.165);
            }
            input.movement.z = 1.;
            input.sprint = (823..1106).contains(&tick);
        }
        if let Some(t) = finish {
            let u = ((tick - t) as f32 / 2.17).to_radians().sin();
            input.look = Vec2::new(0.8 * u, -0.084 * u);
        }
        let score = game.score;
        tape.push(input.clone());
        game.advance(STEP, input);
        game.sounds.clear();
        game.bursts.clear();
        if let Some(id) = game.pilot() {
            let e = game.scene.get(id).unwrap();
            let walk = e.walker.as_ref().unwrap();
            let frame = walk.live.as_ref().unwrap();
            let solution = walk.solve(&model, e.animation.as_ref(), game.time, frame)?;
            let mut positions = vec![];
            min_support = min_support.min(frame.feet.iter().filter(|foot| foot.planted).count());
            for (i, (foot, part)) in frame.feet.iter().zip(solution.legs).enumerate() {
                if part.error > peak.0 {
                    peak = (part.error, tick);
                }
                let sole = foot.center + (part.ankle - foot.ankle);
                if let Some(ref prev) = previous
                    && let Some(p) = prev[i]
                    && foot.planted
                {
                    max_slide = max_slide.max(p.distance(sole));
                }
                positions.push(foot.planted.then_some(sole));
            }
            previous = Some(positions);
            driven = frame.distance;
            if tick % 90 == 0 || score != game.score {
                let p = game.player_position();
                println!(
                    "{tick}  x {:.2} z {:.2}  yaw {:.1} arm {:.2} score {}",
                    p.x,
                    p.z,
                    game.camera.yaw,
                    game.camera.position.distance(p),
                    game.score
                );
            }
            if game.won {
                finish.get_or_insert(tick);
            }
        }
        if score != game.score {
            tape.mark(Checkpoint::sample(format!("Loop {}", game.score), &game));
            continue;
        }
        if finish.is_some_and(|t| tick > t + 140) {
            tape.mark(Checkpoint::sample("Complete", &game));
            break;
        }
        let point = match tick {
            58 => "Ridge",
            315 => "Descent",
            610 => "Arrival",
            635 => "Connected",
            749 => "Turn",
            _ => continue,
        };
        tape.mark(Checkpoint::sample(point, &game));
    }
    println!(
        "Support {min_support}, worst joint error {:.3}mm at {}, slide {:.3}mm, {:.2}m",
        peak.0 * 1000.,
        peak.1,
        max_slide * 1000.,
        driven
    );
    ensure!(game.won && game.score == 3, "Missing survey data");
    ensure!(peak.0 <= 0.001 && max_slide <= 0.001 && min_support >= 3, "Unstable contact on the driven route");
    let prints = game.scene.impressions.iter().filter(|mark| mark.kind == Print::Pad).count();
    println!("{} frames, {prints} walker contacts", tape.ticks());
    tape.save(&root.join("Sedge.dlplay"))
}
