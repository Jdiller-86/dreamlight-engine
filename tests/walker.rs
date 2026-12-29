use anyhow::Result;
use dreamlight::{
    assets::{self, Model},
    scene::*,
    terrain::Field,
    walker::{Course, Walker, two_bone},
};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::path::Path;

fn sample() -> Result<(Model, Walker)> {
    let model = assets::load(Path::new("projects/Stillwater"), "assets/instruments/sedge.glb")?;
    let mut walk = Walker {
        route: vec![Vec2::new(0., -3.), Vec2::new(-0.5, -6.), Vec2::new(0., -9.)],
        ..Default::default()
    };
    for chain in Walker::candidates(&model) {
        if model.rig.names[chain.tip].starts_with("Pad.") {
            walk.legs.push(chain.fit(&model, (walk.legs.len() % 2) as f32 * 0.5));
        }
    }
    assert_eq!(walk.legs.len(), 6);
    Ok((model, walk))
}

#[test]
fn solver_respects_both_reach_limits_and_flipped_poles() {
    let a = Vec3::new(2., 3., 1.);
    for d in [0., 0.1, 0.45, 0.9, 1.15, 3.4] {
        let target = a + Vec3::NEG_Y * d;
        let left = two_bone(a, Vec2::new(0.5, 0.8), target, Vec3::NEG_X);
        let right = two_bone(a, Vec2::new(0.5, 0.8), target, Vec3::X);
        for b in [left, right] {
            assert!((b.middle.distance(a) - 0.5).abs() < 1e-5);
            assert!((b.middle.distance(b.end) - 0.8).abs() < 1e-5);
            assert!((b.end.distance(a) - d.clamp(0.3, 1.3)).abs() < 1e-5);
            assert!((b.remaining - b.end.distance(target)).abs() < 1e-5);
        }
        assert!(left.middle.x <= right.middle.x);
    }
}

#[test]
fn closed_spline_matches_position_heading_and_swing_on_wrap() -> Result<()> {
    let (_, mut walk) = sample()?;
    walk.closed = true;
    walk.route = vec![Vec2::new(4., -4.), Vec2::new(8., 0.), Vec2::new(4., 4.), Vec2::ZERO];
    let course = Course::build(Mat4::IDENTITY, &walk);
    assert!(course.closed);
    let end = course.duration(&walk);
    let a = walk.sample(&course, None, 0.);
    let b = walk.sample(&course, None, end - 1e-5);
    assert!(a.model.abs_diff_eq(b.model, 1e-4));
    for (i, j) in a.feet.iter().zip(&b.feet) {
        assert!(i.ankle.abs_diff_eq(j.ankle, 1e-4));
        assert_eq!(i.planted, j.planted);
    }
    Ok(())
}

#[test]
fn real_rig_holds_on_uneven_ground_with_children_and_animation() -> Result<()> {
    let (model, walk) = sample()?;
    let t = Terrain { resolution: 128, size: 32., ..Default::default() };
    let mut field = Field::load(&t, Path::new("."))?;
    for i in 0..field.cells.len() {
        let x = (i % field.stride) as f32 * field.step;
        let z = (i / field.stride) as f32 * field.step;
        field.cells[i].height = 0.101 * x - 0.156 * z + 0.04 * (3. * z).cos();
    }
    let home = Mat4::from_scale_rotation_translation(
        Vec3::splat(1.28),
        Quat::from_rotation_y(0.61),
        Vec3::new(0., 0., 2.),
    );
    let course = Course::build(home, &walk);
    let mut last = [None::<Vec3>; 6];
    let mut held = 0;
    let mut changes = 0;
    let mut head = None;
    let scanner = model.rig.names.iter().position(|n| n == "Survey head").unwrap();
    for tick in 0..=(course.duration(&walk) * 60.).ceil() as usize {
        let time = tick as f32 / 60.;
        let f = walk.sample(&course, Some(&field), time);
        let s = walk.solve(&model, Some(&Animation::default()), time, &f)?;
        if let Some(prior) = head
            && s.globals[scanner] != prior
        {
            changes += 1;
        }
        head = Some(s.globals[scanner]);
        for (i, (leg, foot)) in s.legs.iter().zip(&f.feet).enumerate() {
            let actual = f.model * s.globals[leg.chain.tip];
            let [hip, knee, pad] = leg.chain.points(&model.rest);
            assert!((leg.hip.distance(leg.knee) - 1.28 * hip.distance(knee)).abs() < 1e-5);
            assert!((leg.knee.distance(leg.ankle) - 1.28 * knee.distance(pad)).abs() < 1e-5);
            assert!(actual.w_axis.truncate().distance(foot.ankle) < 1e-5, "{} at {time}: {}", i, leg.error);
            if let Some(prev) = last[i]
                && foot.planted
            {
                assert!(actual.w_axis.truncate().distance(prev) < 1e-5);
                held += 1;
            }
            last[i] = foot.planted.then_some(leg.ankle);
        }
    }
    assert!(held > 1500 && changes > 400);
    assert_eq!(walk.sample(&course, Some(&field), 1.42), walk.sample(&course, Some(&field), 1.42));
    Ok(())
}

#[test]
fn path_contacts_are_independent_of_ticks_and_frame_rate() -> Result<()> {
    let (_, mut walk) = sample()?;
    for closed in [false, true] {
        if closed {
            walk.route.extend([Vec2::new(4., -8.), Vec2::new(5., -2.)]);
        }
        walk.closed = closed;
        let course = Course::build(Mat4::IDENTITY, &walk);
        let end = course.duration(&walk) * if closed { 2.4 } else { 1.4 };
        let all = walk.contacts(&course, None, 0.0..end, 4096);
        assert!(all.len() >= 52);
        assert!(all.windows(2).all(|pair| pair[0].time <= pair[1].time));
        for n in [23, 60, 144] {
            let mut last = 0.;
            let mut events = vec![];
            for i in 1..=(end * n as f32).ceil() as usize {
                let t = (i as f32 / n as f32).min(end);
                events.extend(walk.contacts(&course, None, last..t, 4096));
                last = t;
            }
            assert_eq!(all.len(), events.len(), "{} Hz loop={}", n, closed);
            assert!(all.iter().zip(events).all(|(a, b)| a == &b));
        }
        assert_eq!(walk.contacts(&course, None, 0.0..end, 8), all[all.len() - 8..]);
        for impact in all {
            let frame = walk.sample(&course, None, impact.time + 0.0001);
            let foot = &frame.feet[impact.leg];
            assert!(foot.planted, "Landing expected at {} on {}", impact.time, impact.leg);
            assert!(foot.center.distance(impact.position) < 1e-4);
        }
    }
    Ok(())
}

fn play_example() -> Result<Scene> {
    let (_, mut walk) = sample()?;
    walk.playing = false;
    walk.route = vec![Vec2::new(0., -4.3)];
    walk.clips = vec!["switch".into()];
    let mut e = Entity::new(1, "Sedge", Vec3::ZERO).with_mesh("assets/instruments/sedge.glb");
    e.walker = Some(walk);
    e.body = Some(Body {
        motion: MotionType::Kinematic,
        offset: Vec3::Y * 0.72,
        extents: Vec3::new(0.4, 0.2, 0.55),
        ..Default::default()
    });
    for (event, action) in [
        ("go", Action::FollowPath),
        ("resume", Action::FollowPath),
        ("pause", Action::PausePath),
        ("again", Action::RestartPath),
    ] {
        e.rules.push(Rule { when: Trigger::Signal, event: event.into(), action, ..Default::default() });
    }
    for (when, variable) in [(Trigger::Footfall, "touches"), (Trigger::Arrive, "deliveries")] {
        e.rules.push(Rule { when, text: variable.into(), action: Action::AddVariable, ..Default::default() });
    }
    let mut attached = Entity::new(2, "Inspection light", Vec3::Y * 1.25);
    attached.parent = 1;
    attached.light = Some(Light::default());
    let mut s = Scene {
        entities: vec![e, attached],
        terrain: Some(Terrain { resolution: 128, size: 32., ..Default::default() }),
        ..Default::default()
    };
    s.spawn.position = Vec3::new(0., s.player.eye_height + 0.01, 5.);
    s.soil.footsteps = true;
    Ok(s)
}

#[test]
fn controller_keeps_body_child_and_steps_together_through_pause_and_restart() -> Result<()> {
    use dreamlight::{
        physics::STEP,
        runtime::{Game, Input},
    };
    let scene = play_example()?;
    let mut game = Game::start(&scene, Path::new("projects/Stillwater"), None)?;
    let ticks = |g: &mut Game, n: u32| {
        for _ in 0..n {
            g.advance(STEP, Input::default());
        }
    };
    ticks(&mut game, 37);
    let initial = game.scene.poses()[&1];
    game.signal("go");
    ticks(&mut game, 92);
    let moving = game.scene.poses();
    assert!(moving[&1].position().distance(initial.position()) > 1.);
    let body = game.physics.transform(1).unwrap();
    assert!(body.0.distance(moving[&1].position()) < 1e-4);
    assert!(moving[&2].position().abs_diff_eq(moving[&1].model.transform_point3(Vec3::Y * 1.25), 1e-5));
    game.signal("pause");
    ticks(&mut game, 2);
    let stopped = game.scene.poses()[&1];
    let marks = game.scene.impressions.len();
    assert!(marks > 0);
    ticks(&mut game, 72);
    assert_eq!(game.scene.poses()[&1].model, stopped.model);
    assert_eq!(game.scene.impressions.len(), marks);
    game.signal("resume");
    ticks(&mut game, 237);
    assert_eq!(game.variables().get("deliveries"), Some(&1.));
    assert_eq!(game.variables().get("touches").copied().unwrap() as usize, game.scene.impressions.len());
    assert!(game.scene.impressions.iter().all(|m| m.kind == Print::Pad));
    assert!(scene.impressions.is_empty());
    game.signal("again");
    ticks(&mut game, 4);
    assert!(game.scene.poses()[&1].position().distance(initial.position()) < 0.1);
    ticks(&mut game, 320);
    assert_eq!(game.variables().get("deliveries"), Some(&2.));
    Ok(())
}

#[test]
fn refuses_unknown_overlapping_and_nonuniform_walkers() -> Result<()> {
    let (model, mut w) = sample()?;
    w.legs[0].tip = w.legs[1].tip.clone();
    assert!(w.bind(&model).is_err());
    w.legs[0].tip = "missing".into();
    assert!(w.bind(&model).is_err());
    let mut s = play_example()?;
    s.entities[0].transform.scale.y = 2.;
    assert!(s.validate().is_err());
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn studio_rewinds_the_surface_moves_a_waypoint_and_restores_it() -> Result<()> {
    use dreamlight::editor::{Command, Editor, studio::Offscreen};
    use egui::{Event, Modifiers, PointerButton, pos2, vec2};
    let dt = 1. / 60.;
    let pointer = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let click = |app: &mut Offscreen, pos| -> Result<()> {
        app.tick(vec![Event::PointerMoved(pos)], dt)?;
        app.tick(vec![pointer(pos, true)], dt)?;
        app.tick(vec![pointer(pos, false)], dt)
    };
    let path = Path::new("projects/Stillwater/Sedge.dream");
    let s = Scene::load(path)?;
    let mut editor = Editor::new(path.to_path_buf(), s.clone(), false);
    editor.options.quality = Quality::Balanced;
    editor.show_motion(5.48)?;
    let mut app = Offscreen::new(editor, [1824, 1056])?;
    app.run(5)?;
    assert!(app.studio.renderer.stats.soil_pages > 0);
    let viewport = app.studio.editor.viewport;
    let preview = viewport.bottom() + 66.;
    click(&mut app, pos2(23., preview))?;
    app.run(2)?;
    assert_eq!(app.studio.renderer.stats.soil_pages, 0);
    click(&mut app, pos2(865., preview + 54.))?;
    app.run(2)?;
    assert!(app.studio.renderer.stats.soil_pages > 0);
    assert!(!app.studio.editor.dirty());
    click(&mut app, pos2(viewport.right() + 126., 170.))?;
    app.run(2)?;
    let field = app.studio.renderer.resources.field.as_deref().unwrap();
    let before = &s.get(900).unwrap().walker.as_ref().unwrap().route;
    let point = s.poses()[&900].model.transform_point3(Vec3::new(before[1].x, 0., before[1].y));
    let start = Vec3::new(point.x, field.height(Vec2::new(point.x, point.z)) + 0.04, point.z);
    let uv = app.studio.editor.camera.project(start, viewport.aspect_ratio()).unwrap();
    let from = viewport.min + vec2(uv.x, uv.y) * viewport.size();
    assert!(viewport.contains(from));
    app.tick(vec![Event::PointerMoved(from)], dt)?;
    app.tick(vec![pointer(from, true)], dt)?;
    for i in 1..=6 {
        app.tick(vec![Event::PointerMoved(from + vec2(i as f32 * 4., 0.))], dt)?;
    }
    app.tick(vec![pointer(from + vec2(24., 0.), false)], dt)?;
    let route =
        |app: &Offscreen| app.studio.editor.scene.get(900).unwrap().walker.as_ref().unwrap().route.clone();
    assert!(route(&app)[1].distance(before[1]) > 0.02, "Motion handles did not move");
    app.studio.editor.requested = Some(Command::Undo);
    app.run(2)?;
    assert_eq!(&route(&app), before);
    assert!(!app.studio.editor.dirty());
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn local_shadow_updates_match_full_redraw_while_walking_and_disappearing() -> Result<()> {
    use dreamlight::render::{Gpu, Options, Renderer};
    let mut s = play_example()?;
    s.post.temporal = false;
    s.environment.wind = 0.;
    s.environment.shadow_distance = 72.;
    s.environment.sun_azimuth = -56.;
    s.environment.sun_altitude = 42.;
    s.camera.position = Vec3::new(3.3, 3.2, 2.9);
    s.camera.aim(Vec3::new(0., 0.35, -2.2));
    s.entities[0].walker.as_mut().unwrap().playing = true;
    s.soil.footsteps = false;
    for i in 0..15 {
        let mut post = Entity::new(32 + i, "Fence", Vec3::new(1.9, 0.88, -0.33 * i as f32)).with_mesh("cube");
        post.transform.scale = Vec3::new(0.125, 1.7, 0.074);
        s.entities.push(post);
    }
    let mut r =
        Renderer::new(Gpu::headless()?, Path::new("projects/Stillwater"), [745, 419], Quality::High, "")?;
    let mut o = Options { view: ViewMode::Shadows, ..Default::default() };
    r.render(&s, &s.camera, &o)?;
    assert_eq!(r.stats.shadow_patches, 0);
    let start = r.capture()?;
    let mut local_updates = 0;
    for i in 1..=18 {
        o.time = 0.214 * i as f32;
        s.entities[0].visible = i != 8;
        r.render(&s, &s.camera, &o)?;
        local_updates += r.stats.shadow_patches;
        let local = r.capture()?;
        if i == 12 {
            assert!(start.as_raw() != local.as_raw());
        }
        r.invalidate_shadows();
        r.render(&s, &s.camera, &o)?;
        let complete = r.capture()?;
        let differences = local.as_raw().iter().zip(complete.as_raw()).filter(|(a, b)| a != b).count();
        assert_eq!(differences, 0, "Stale or cropped shadow on frame {i}");
    }
    assert!(local_updates >= 36, "Only {local_updates} local shadows");
    Ok(())
}

#[test]
fn remote_obeys_solids_ignores_its_own_body_and_uses_the_driver_for_proximity() -> Result<()> {
    use dreamlight::{
        physics::STEP,
        runtime::{Game, Input},
    };
    let mut s = play_example()?;
    s.spawn.yaw = 0.;
    let mut barrier = Entity::new(103, "Cliff", Vec3::new(0., 1., -3.0));
    barrier.body = Some(Body { extents: Vec3::new(4., 1.8, 0.15), ..Default::default() });
    let mut gate = Entity::new(104, "Checkpoint", Vec3::new(0., 0.8, -1.58));
    gate.rules.push(Rule {
        when: Trigger::Enter,
        radius: 0.31,
        action: Action::Score,
        once: true,
        ..Default::default()
    });
    s.player.goal = 1;
    s.get_mut(1).unwrap().rules.extend([
        Rule { when: Trigger::Signal, event: "link".into(), action: Action::Pilot, ..Default::default() },
        Rule {
            when: Trigger::Signal,
            event: "link".into(),
            action: Action::Guide,
            target: 104,
            value: 1.2,
            ..Default::default()
        },
        Rule {
            when: Trigger::Signal,
            event: "return".into(),
            action: Action::Disconnect,
            ..Default::default()
        },
    ]);
    s.entities.extend([barrier, gate]);
    let mut g = Game::start(&s, Path::new("projects/Stillwater"), None)?;
    let tick = |g: &mut Game, input: Input| {
        assert_eq!(g.advance(STEP, input), 1);
    };
    g.signal("link");
    tick(&mut g, Input::default());
    assert_eq!(g.pilot(), Some(1));
    assert!(g.grounded && g.passage().is_none());
    let start = g.player_position();
    let range = g.waypoint().unwrap().1;
    let first = g.camera.position;
    for _ in 0..180 {
        tick(&mut g, Input { movement: Vec3::Z, sprint: true, ..Default::default() });
    }
    let p = g.player_position();
    assert!((-2.22..-1.95).contains(&p.z), "machine {p:?}");
    assert!(p.distance(start) > 1.5 && g.camera.position.distance(first) > 1.5);
    assert!(g.won && g.score == 1);
    assert!(g.waypoint().unwrap().1 < range);
    assert!(g.camera.position.distance(g.scene.poses()[&104].position()) > 1.5);
    assert!(g.scene.impressions.iter().all(|m| m.kind == Print::Pad));
    // Look backwards with a rock face between the ideal lens and
    // the machine. The boom may shorten or pivot over it, never clip in.
    let prior = g.player_position();
    tick(&mut g, Input { look: Vec2::new(180., 0.), ..Default::default() });
    assert!(g.player_position().distance(prior) < 0.02);
    let focus = g.scene.poses()[&1].position() + Vec3::Y * 1.02;
    let ray = g.camera.position - focus;
    let allowed = g.physics.camera_distance(1, focus, ray, 0.1);
    assert!(allowed >= ray.length() - 0.03, "lens crossing cliff {allowed} {ray:?}");
    for _ in 0..94 {
        tick(&mut g, Input::default());
    }
    let n = g.scene.impressions.len();
    for _ in 0..92 {
        tick(&mut g, Input::default());
    }
    assert_eq!(n, g.scene.impressions.len());
    assert!(n > 5);
    g.signal("return");
    tick(&mut g, Input::default());
    assert_eq!(g.pilot(), None);
    assert!(g.camera.position.distance(s.spawn.position) < 0.14);
    let parked = g.scene.poses()[&1].position();
    for _ in 0..60 {
        tick(&mut g, Input::default());
    }
    assert_eq!(g.scene.poses()[&1].position(), parked);
    g.signal("again");
    tick(&mut g, Input::default());
    assert!(g.scene.poses()[&1].position().z.abs() < 0.01);
    Ok(())
}

#[test]
fn turn_brake_reverse_and_relink_keep_support_and_reproduce_every_touch() -> Result<()> {
    use dreamlight::{
        physics::STEP,
        runtime::{Game, Input},
    };
    let mut s = play_example()?;
    s.terrain.as_mut().unwrap().amplitude = 0.;
    let sample = |split: bool| -> Result<_> {
        let mut g = Game::start(&s, Path::new("projects/Stillwater"), None)?;
        g.connect(1)?;
        let model = assets::load(Path::new("projects/Stillwater"), "assets/instruments/sedge.glb")?;
        let mut prev: Vec<Option<Vec3>> = vec![None; 6];
        let mut worst = 0.0_f32;
        for tick in 0..800 {
            let input = Input {
                movement: match tick {
                    30..186 => Vec3::Z,
                    210..310 => Vec3::NEG_Z,
                    310..387 => Vec3::X,
                    387..488 => Vec3::new(-1., 0., 0.7),
                    536..628 => Vec3::Z,
                    _ => Vec3::ZERO,
                },
                look: if (236..530).contains(&tick) { Vec2::new(1.13, 0.14) } else { Vec2::ZERO },
                sprint: tick > 255,
                ..Default::default()
            };
            if split {
                let mut tail = input.clone();
                tail.look = Vec2::ZERO;
                assert_eq!(g.advance(STEP * 0.33, input), 0);
                assert_eq!(g.advance(STEP * 0.67, tail), 1);
            } else {
                assert_eq!(g.advance(STEP, input), 1);
            }
            let e = g.scene.get(1).unwrap();
            let w = e.walker.as_ref().unwrap();
            let f = w.live.as_ref().unwrap();
            let solution = w.solve(&model, None, g.time, f)?;
            assert!(f.feet.iter().filter(|a| a.planted).count() >= 3, "lost support tick {tick}");
            for (i, (tip, joint)) in f.feet.iter().zip(solution.legs).enumerate() {
                worst = worst.max(joint.error);
                if tip.planted
                    && let Some(point) = prev[i]
                {
                    assert!(point.distance(tip.center) < 1e-5, "sliding stance on leg {i} at {tick}");
                }
                prev[i] = tip.planted.then_some(tip.center);
            }
        }
        assert!(worst < 0.001, "worst joint miss {worst} m");
        let w = g.scene.get(1).unwrap().walker.as_ref().unwrap();
        assert!(w.live.as_ref().unwrap().feet.iter().all(|f| f.planted));
        let at = g.player_position();
        g.disconnect();
        g.connect(1)?;
        assert!(at.distance(g.player_position()) < 1e-4);
        assert!(g.scene.impressions.len() > 50);
        Ok((g.camera, g.scene.impressions))
    };
    assert_eq!(sample(false)?, sample(true)?);
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn sedge_mesh_seats_in_displaced_terrain_at_each_new_stance() -> Result<()> {
    use dreamlight::{
        render::{Gpu, Renderer},
        walker::footing,
    };
    let root = Path::new("projects/Stillwater");
    let world = Scene::load(&root.join("Sedge.dream"))?;
    let mut r = Renderer::new(Gpu::headless()?, root, [400, 256], Quality::High, &world.environment.sky)?;
    for quality in [Quality::High, Quality::Low] {
        let report = footing::survey(&mut r, &world, 900, quality)?;
        assert_eq!(report.stances, 81);
        assert!(report.samples > 140_000);
        assert!(report.max_hover < 0.003, "{quality:?} {} above ground", report.max_hover);
        assert!(report.max_penetration < 0.003, "{quality:?} {} below ground", report.max_penetration);
        assert!(report.mean_abs_clearance < 0.001);
        assert!(report.contacts.iter().all(|p| p.planted && p.peak_pressure > 0. && p.contact_fraction > 0.0));
    }
    Ok(())
}
