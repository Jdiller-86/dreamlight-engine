use anyhow::Result;
use dreamlight::{
    physics::STEP,
    replay::*,
    runtime::{Game, Input},
    scene::*,
};
use glam::Vec3;
use std::path::Path;

#[test]
fn game_inputs_are_recorded_on_the_fixed_clock_and_checked() -> Result<()> {
    let root = Path::new(".");
    let mut scene = Scene::default();
    scene.player.fly = true;
    scene.entities.push(Entity {
        rules: vec![Rule {
            when: Trigger::Key,
            event: "F".into(),
            action: Action::Score,
            value: 3.,
            ..Default::default()
        }],
        ..Entity::new(11, "Key event", Vec3::ZERO)
    });
    let mut g = Game::start(&scene, root, None)?;
    g.start_walk_take();
    g.advance(STEP * 0.3, Input { keys: vec!["F".into(), "Z".into()], ..Default::default() });
    g.advance(STEP * 0.7, Input::default());
    for _ in 0..32 {
        g.advance(STEP * 2., Input { movement: Vec3::Z, ..Default::default() });
    }
    assert_eq!(g.score, 3);
    let tape = g.take_inputs().unwrap();
    assert_eq!(tape.ticks(), 65);
    assert_eq!(tape.segments.len(), 2);
    assert_eq!(tape.segments[0].input.keys, vec!["F"]);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("recording.dlplay");
    tape.save(&path)?;
    let mut loaded = Tape::load(&path)?;
    assert_eq!(tape, loaded);
    let mut other = Game::start(&scene, root, None)?;
    let mut play = Playback::new(loaded.clone(), &scene)?;
    while !play.done() {
        play.advance(&mut other, STEP * 3.4)?;
    }
    assert_eq!(play.checks, 1);
    assert_eq!(other.camera, g.camera);
    assert_eq!(other.ticks, g.ticks);
    loaded.segments[0].input.keys.clear();
    let mut broken = Playback::new(loaded.clone(), &scene)?;
    let mut other = Game::start(&scene, root, None)?;
    for _ in 0..64 {
        broken.advance(&mut other, STEP)?;
    }
    assert!(broken.advance(&mut other, STEP).unwrap_err().to_string().contains("diverged"));
    loaded.segments[0].ticks = u32::MAX;
    assert!(Playback::new(loaded, &scene).is_err());
    scene.name = "Different".into();
    assert!(Playback::new(tape, &scene).is_err());
    Ok(())
}

#[test]
fn bundled_playthrough_meets_every_checkpoint() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let scene = Scene::load(&root.join("Canopy.dream"))?;
    let mut g = Game::start(&scene, root, None)?;
    let mut play = Playback::new(Tape::load(&root.join("Canopy.dlplay"))?, &scene)?;
    while !play.done() {
        play.advance(&mut g, STEP * 1.5)?;
    }
    assert!(g.won && g.grounded && g.playing_sequence.is_none());
    assert_eq!(g.score, 3);
    assert_eq!(play.checks, 12);
    Ok(())
}
