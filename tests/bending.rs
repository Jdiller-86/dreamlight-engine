//! The plant response is a surface setting. The player, recording and a
//! volume attached to a prop must all affect the same vertices.
use anyhow::Result;
use dreamlight::{
    passage::Passage,
    physics::STEP,
    render::{Gpu, Options, Renderer},
    runtime::{Game, Input},
    scene::*,
};
use glam::Vec3;
use std::path::Path;

#[test]
fn keyed_paths_and_live_steps_use_the_same_recovery_interval() -> Result<()> {
    let mut scene = Scene {
        terrain: Some(Terrain { resolution: 32, size: 32., ..Default::default() }),
        ..Default::default()
    };
    scene.spawn.position = Vec3::new(0., scene.player.eye_height, 4.);
    let mut game = Game::start(&scene, Path::new("."), None)?;
    let initial = game.camera.position;
    game.start_walk_take();
    for _ in 0..90 {
        game.advance(STEP, Input { movement: Vec3::Z * 0.46, ..Default::default() });
    }
    let last = game.walk_take_time().unwrap();
    let mut seq = game.finish_walk_take("Reed bed").unwrap();
    let recorded = seq.passage(last).unwrap();
    let live = game.passage().unwrap();
    for (a, b) in recorded.eyes.into_iter().zip(live.eyes) {
        assert!(a.distance(b) < 0.012, "{a:?} versus {b:?}");
    }
    assert!(recorded.eyes[0].distance(recorded.eyes[5]) > 1.);
    let older = seq.passage(0.17).unwrap();
    assert_ne!(older.eyes, recorded.eyes);
    assert_eq!(seq.passage(last).unwrap().eyes, recorded.eyes);
    assert_eq!(older.eyes[5], initial);
    assert!(seq.keep_walk());
    let mut sequence: Sequence = serde_json::from_str(&serde_json::to_string(&seq)?)?;
    sequence.tracks.clear();
    assert_eq!(sequence.passage(last).unwrap().eyes, recorded.eyes);
    sequence.walker = None;
    assert!(sequence.passage(last).is_none());
    seq.part_plants = false;
    assert!(seq.passage(last).is_none());
    for _ in 0..48 {
        game.advance(STEP, Input::default());
    }
    let stopped = game.passage().unwrap();
    assert!(stopped.eyes.iter().all(|p| p.distance(stopped.eyes[0]) < 0.002));
    game.advance(STEP, Input { toggle_flight: true, ..Default::default() });
    assert!(game.passage().is_none());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn a_hidden_volume_and_a_player_move_only_the_flexible_stem_and_its_shadow() -> Result<()> {
    let mut s = Scene { terrain: None, ..Default::default() };
    s.post.temporal = false;
    s.environment.wind = 0.;
    s.environment.sun_azimuth = 50.;
    s.environment.sun_altitude = 34.;
    s.environment.shadow_distance = 28.;
    s.camera.position = Vec3::new(0., 1.32, 2.71);
    s.camera.aim(Vec3::Y * 0.39);
    let mut floor = Entity::new(1, "Receiver", Vec3::ZERO).with_mesh("plane");
    floor.transform.scale = Vec3::splat(10.);
    s.entities.push(floor);
    for (id, x, flex) in [(2, 0., 1.), (3, 0.38, 0.)] {
        let mut stem = Entity::new(id, "Stem", Vec3::new(x, 0.05, 0.)).with_mesh("cube");
        stem.transform.scale = Vec3::new(0.09, 1.9, 0.075);
        stem.mesh.as_mut().unwrap().surface.flexibility = flex;
        s.entities.push(stem);
    }
    let center = Vec3::X * 0.183;
    let mut volume = Entity::new(4, "Press", center);
    volume.visible = false;
    volume.active = false;
    volume.plant_volume = Some(PlantVolume {
        radius: Passage::radius(&s.player),
        height: s.player.eye_height + 0.15,
        ..Default::default()
    });
    s.entities.push(volume);
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [482, 330], Quality::High, "")?;
    let mut shot = |s: &Scene, view, passage, occlusion| -> Result<image::RgbaImage> {
        r.render(s, &s.camera, &Options { view, passage, occlusion, ..Default::default() })?;
        r.capture()
    };
    let actor = Some(Passage::standing(center + Vec3::Y * s.player.eye_height));
    let diff = |a: &image::RgbaImage, b: &image::RgbaImage| -> usize {
        a.pixels().zip(b.pixels()).filter(|(x, y)| x != y).count()
    };
    for view in [ViewMode::ObjectId, ViewMode::Normals, ViewMode::Shadows, ViewMode::PlantMotion] {
        let rest = shot(&s, view, None, false)?;
        let pushed = shot(&s, view, actor, false)?;
        let delta = rest.pixels().zip(pushed.pixels()).filter(|(a, b)| *a != *b).count();
        assert!(delta > 140, "{view:?} {delta}");
        assert_eq!(diff(&shot(&s, view, actor, true)?, &pushed), 0, "HZB clipping {view:?}");
        s.entities[3].active = true;
        let prop = shot(&s, view, None, false)?;
        assert_eq!(diff(&prop, &pushed), 0, "prop {view:?}");
        s.entities[3].active = false;
        assert_eq!(diff(&shot(&s, view, None, false)?, &rest), 0, "stale {view:?}");
        let up = Some(Passage::standing(Vec3::Y * 5.));
        assert_eq!(diff(&shot(&s, view, up, false)?, &rest), 0, "elevated {view:?}");
        if view == ViewMode::ObjectId {
            let right = |a: &image::RgbaImage| image::imageops::crop_imm(a, 265, 0, 216, 330).to_image();
            assert_eq!(diff(&right(&rest), &right(&pushed)), 0, "rigid side changed");
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn bent_scatter_keeps_its_original_site_and_reports_the_release_velocity() -> Result<()> {
    use glam::{Mat4, Vec2};
    let mut s = Scene { terrain: None, ..Default::default() };
    s.post.temporal = true;
    s.environment.wind = 0.;
    let mut e = Entity::new(9, "Grass tuft", Vec3::ZERO).with_mesh("cube");
    let spec = Scatter { count: 1, radius: 0.08, scale: Vec2::ONE, ..Default::default() };
    let point = dreamlight::terrain::scatter(&spec, Mat4::IDENTITY, None)[0];
    let at = point.model.w_axis.truncate();
    e.scatter = Some(spec);
    e.mesh.as_mut().unwrap().surface.flexibility = 1.;
    s.entities.push(e);
    s.camera.position = at + Vec3::new(0., 0.12, 2.);
    s.camera.aim(at + Vec3::Y * 0.12);
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [480, 300], Quality::High, "")?;
    let mut settings = Options::default();
    let mut inspect = |o: &Options| -> Result<_> {
        r.render(&s, &s.camera, o)?;
        let sample = r.inspect(Vec2::splat(0.5))?;
        assert_eq!(sample.id, 9);
        assert_eq!(sample.instance, Some(0));
        assert_eq!(sample.site, Some(point.site));
        assert_eq!(r.stats.resident, 1);
        Ok((sample.motion, r.stats.bent))
    };
    assert_eq!(inspect(&settings)?.1, 0);
    settings.time = STEP;
    settings.passage = Some(Passage::standing(at + Vec3::Y * s.player.eye_height - Vec3::X * 0.18));
    let (push, num) = inspect(&settings)?;
    assert_eq!(num, 1);
    settings.time += STEP;
    let rest = inspect(&settings)?.0;
    settings.passage = None;
    settings.time += STEP;
    let (release, num) = inspect(&settings)?;
    assert_eq!(num, 1);
    assert!(push.x > 0.01 && release.x < -0.01 && rest.x.abs() < 0.001, "{push:?} {rest:?} {release:?}");
    settings.time += STEP;
    assert_eq!(inspect(&settings)?.1, 0);
    Ok(())
}
