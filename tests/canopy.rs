//! A first-person trip from spawn, using only public input and game state.
use anyhow::Result;
use dreamlight::{
    physics::STEP,
    runtime::{Game, Input},
    scene::*,
};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::path::Path;

fn drive(game: &mut Game, x: f32, z: f32) {
    for _ in 0..145 {
        let delta = Vec2::new(x, z) - game.camera.position.xz();
        if delta.length() < 0.16 {
            return;
        }
        let yaw = delta.x.atan2(-delta.y).to_degrees();
        game.advance(
            STEP,
            Input {
                movement: Vec3::Z,
                look: Vec2::new(yaw - game.camera.yaw, game.camera.pitch),
                ..Default::default()
            },
        );
    }
    panic!("Blocked approaching {x}, {z} from {:?}, grounded {}", game.camera.position, game.grounded);
}
fn aim(game: &mut Game, id: Id) {
    let mut camera = game.camera.clone();
    let poses = game.scene.poses();
    let target = poses[&id].model.transform_point3(game.scene.get(id).unwrap().body.as_ref().unwrap().offset);
    camera.aim(target);
    game.advance(
        STEP,
        Input {
            look: Vec2::new(camera.yaw - game.camera.yaw, game.camera.pitch - camera.pitch),
            ..Default::default()
        },
    );
}
#[test]
fn walk_the_ridge_and_start_the_tram() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let scene = Scene::load(&root.join("Canopy.dream"))?;
    let mut g = Game::start(&scene, root, None)?;
    assert!(!g.flying);
    assert!(g.sounds.iter().any(|c| c.sound.clip.ends_with("canopy_wind.ogg")));
    for _ in 0..5 {
        g.advance(STEP, Input::default());
    }
    assert!(g.grounded);
    assert!(g.physics.cast(Vec3::new(0., 4.1, -8.47), -Vec3::X, 9.).is_some());
    for (x, z, relay) in [
        (0., -2.43, 500),
        (-0.83, -5.29, 0),
        (-1.14, -8.36, 501),
        (-0.61, -11.64, 0),
        (-0.26, -14.15, 0),
        (1.07, -15.65, 502),
    ] {
        drive(&mut g, x, z);
        if relay != 0 {
            aim(&mut g, relay);
            assert_eq!(g.interaction, Some(relay), "at {:?}", g.camera.position);
            g.advance(STEP, Input { interact: true, ..Default::default() });
            g.advance(STEP, Input { interact: true, ..Default::default() });
            assert_eq!(g.score, relay - 499);
            assert_eq!(g.interaction, None);
            assert!(g.scene.get(relay).unwrap().active);
            assert!(g.scene.get(relay + 20).unwrap().active);
            assert!(!g.scene.get(relay + 10).unwrap().active);
        }
    }
    assert!(g.won);
    assert!(scene.impressions.len() + 7 <= g.scene.impressions.len());
    // Footfalls and ambient drops share an asset directory. Classify by
    // the authored banks so an impact cannot hide two repeated steps.
    let steps: Vec<_> = scene.soil.layers.iter().flat_map(|l| &l.clips).chain(&scene.soil.splashes).collect();
    let footsteps: Vec<_> = g.sounds.iter().filter(|cue| steps.contains(&&cue.sound.clip)).collect();
    let impacts: Vec<_> = scene
        .entities
        .iter()
        .filter_map(|e| e.emitter.as_ref()?.impacts.as_ref())
        .flat_map(|bank| &bank.clips)
        .collect();
    assert!(!impacts.is_empty());
    let drops: Vec<_> = g.sounds.iter().filter(|c| impacts.contains(&&c.sound.clip)).collect();
    assert!(!drops.is_empty());
    assert!(drops.iter().all(|c| c.sound.bus == Bus::Ambience));
    assert!(footsteps.len() >= 7);
    for pair in footsteps.windows(2) {
        assert_ne!(pair[0].sound.clip, pair[1].sound.clip);
    }
    for clip in steps.into_iter().chain(impacts) {
        assert!(root.join(clip).is_file());
    }
    for _ in 0..16 {
        g.advance(STEP, Input::default());
    }
    assert_eq!(g.playing_sequence.map(|p| p.0), Some(1));
    assert!(g.sounds.iter().any(|c| c.id == 300 && c.sound.clip.ends_with("traction.ogg")));
    let position = |g: &Game| g.scene.get(300).unwrap().transform.position;
    let start = position(&g);
    for _ in 0..192 {
        g.advance(STEP, Input::default());
    }
    assert!(position(&g).x > start.x + 1.);
    g.advance(STEP, Input { keys: vec!["Enter".into()], ..Default::default() });
    assert!(g.playing_sequence.is_none() && position(&g).x > start.x + 15.);
    for _ in 0..50 {
        g.advance(STEP, Input::default());
    }
    assert!(g.grounded, "Car departure must end with the player on solid ground");
    assert_eq!(scene.get(300).unwrap().transform.position, start);
    assert!(g.diagnostics.is_empty(), "{:?}", g.diagnostics);
    Ok(())
}
