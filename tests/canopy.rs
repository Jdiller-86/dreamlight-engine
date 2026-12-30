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
    assert!(!g.results_ready());
    for _ in 0..65 {
        g.advance(STEP, Input { movement: Vec3::Z, respawn: true, ..Default::default() });
    }
    assert!(g.results_ready() && g.finishing() && g.waypoint().is_none());
    assert!(g.camera.position.distance(scene.spawn.position) > 10.);
    assert_eq!(scene.get(300).unwrap().transform.position, start);
    assert!(g.diagnostics.is_empty(), "{:?}", g.diagnostics);
    Ok(())
}

/// A sequence may take the camera beyond the footpath. Player controls,
/// including jumping over the low cables and reconnecting, may not.
fn assert_inside(g: &Game, radius: f32) {
    assert!(!g.flying);
    let p = g.player_position().xz();
    let a = g.scene.player.area.as_ref().unwrap();
    assert!(a.constrain(p, radius).distance(p) < 0.001, "outside the trail at {p:?}");
    assert!(g.camera.position.is_finite());
    let ground = g.field.as_ref().unwrap().height(g.camera.position.xz());
    assert!(g.camera.position.y > ground + 0.24, "camera below the bank at {:?}", g.camera.position);
}

#[test]
fn the_ridge_contains_sprints_jumps_and_turns_at_both_ends() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let s = Scene::load(&root.join("Canopy.dream"))?;
    assert!(s.player.guide_goals && !s.player.allow_flight);
    let a = s.player.area.as_ref().unwrap();
    assert!(a.path.len() >= 2 && a.radius < 4.);
    let mut g = Game::start(&s, root, None)?;
    assert!(g.waypoint().is_some());
    for (i, yaw) in [(0, 180.), (1, 240.), (1, 300.), (2, 90.), (a.path.len() - 1, 0.), (a.path.len() - 1, 60.)]
    {
        g.respawn();
        let p = a.path[i];
        let h = g.field.as_ref().unwrap().height(p);
        g.camera.position = Vec3::new(p.x, h + s.player.eye_height + 0.03, p.y);
        for tick in 0..120 {
            g.advance(
                STEP,
                Input {
                    look: Vec2::new(yaw - g.camera.yaw, g.camera.pitch + 11.),
                    movement: Vec3::Z,
                    sprint: true,
                    jump: tick == 14 || tick == 64,
                    toggle_flight: tick == 1,
                    ..Default::default()
                },
            );
            assert_inside(&g, s.player.radius);
            assert!(g.physics.cast(g.camera.position, g.camera.forward(), 0.095).is_none());
        }
    }
    Ok(())
}

#[test]
fn sedge_stays_on_the_route_while_the_camera_orbits() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let scene = Scene::load(&root.join("Sedge.dream"))?;
    let mut g = Game::start(&scene, root, None)?;
    for _ in 0..620 {
        g.advance(STEP, Input::default());
    }
    assert_eq!(g.interaction, Some(900));
    g.advance(STEP, Input { interact: true, ..Default::default() });
    assert_eq!(g.pilot(), Some(900));
    let radius = scene.get(900).unwrap().walker.as_ref().unwrap().drive.radius;
    for yaw in [90., 180., 270., 330.] {
        g.respawn();
        for tick in 0..432 {
            let turn = if tick == 0 {
                yaw - g.camera.yaw
            } else if tick >= 330 {
                3.6
            } else {
                0.
            };
            g.advance(
                STEP,
                Input {
                    movement: if tick < 330 { Vec3::Z } else { Vec3::ZERO },
                    look: Vec2::new(turn, 0.),
                    sprint: true,
                    toggle_flight: tick == 1,
                    ..Default::default()
                },
            );
            assert_inside(&g, radius);
            let aim = g.player_position();
            let delta = g.camera.position - aim;
            assert!(delta.length() > 0.9, "Camera collapsed into the rig at {aim:?}");
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn tripod_shoes_meet_the_rendered_soil_at_all_presets() -> Result<()> {
    use dreamlight::{
        render::{Gpu, Renderer},
        walker::footing,
    };
    let root = Path::new("projects/Stillwater");
    let scene = Scene::load(&root.join("Canopy.dream"))?;
    let mut r = Renderer::new(Gpu::headless()?, root, [400, 256], Quality::High, &scene.environment.sky)?;
    for quality in [Quality::Low, Quality::Balanced, Quality::High, Quality::Ultra] {
        for id in 500..=502 {
            let report = footing::survey(&mut r, &scene, id, quality)?;
            assert_eq!(report.stances, 3);
            assert!(report.contacts.iter().all(|foot| foot.planted && foot.samples > 0));
            assert!(
                report.max_penetration.max(report.max_hover) < 0.003,
                "Relay {id} on {quality:?} sank {} m or hovered {} m",
                report.max_penetration,
                report.max_hover
            );
        }
    }
    Ok(())
}
