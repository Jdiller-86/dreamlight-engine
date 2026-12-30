//! Replays egui input through the real GPU and the same Editor::draw that the window uses.
use anyhow::Result;
use dreamlight::{
    editor::{Command, Drawer, Editor, Selection, Tool, studio::Offscreen},
    scene::*,
};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, vec2};
use glam::Vec3;

const DT: f32 = 1. / 60.;
fn mouse(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}
fn click(app: &mut Offscreen, p: Pos2) -> Result<()> {
    app.tick(vec![Event::PointerMoved(p)], DT)?;
    app.tick(vec![mouse(p, true)], DT)?;
    app.tick(vec![mouse(p, false)], DT)
}
fn key(app: &mut Offscreen, k: Key, ctrl: bool) -> Result<()> {
    let modifiers = Modifiers { ctrl, command: ctrl, ..Default::default() };
    let event = |pressed| Event::Key { key: k, physical_key: Some(k), pressed, repeat: false, modifiers };
    app.tick(vec![Event::ModifiersChanged(modifiers), event(true)], DT)?;
    app.tick(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)], DT)
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn select_move_undo_sculpt_save_and_play() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Input.dream");
    let mut scene = Scene::default();
    let start = Vec3::new(0., 0.55, 0.);
    scene.camera.position = Vec3::new(0., 2., 5.);
    scene.camera.aim(start);
    scene.spawn = scene.camera.clone();
    scene.terrain = Some(Terrain { resolution: 64, size: 24., tint: Vec3::splat(0.25), ..Default::default() });
    let mut cube = Entity::new(1, "Pick me", start).with_mesh("cube");
    cube.body = Some(Body { motion: MotionType::Dynamic, ..Default::default() });
    scene.entities.push(cube);
    scene.save(&path)?;
    let mut editor = Editor::new(path.clone(), scene.clone(), false);
    editor.options.quality = Quality::Low;
    editor.drawer = Drawer::Profiler;
    let mut app = Offscreen::new(editor, [1280, 800])?;
    app.run(4)?;
    let viewport = app.studio.editor.viewport;
    let center = viewport.center();
    assert!(viewport.width() > 650. && viewport.height() > 400.);
    assert_eq!(app.studio.renderer.pick(glam::Vec2::splat(0.5))?, 1);
    assert!(!app.studio.editor.dirty(), "Loading the UI must leave the scene clean");
    let pixels = app.read()?;
    assert_ne!(pixels.get_pixel(4, 4), pixels.get_pixel(center.x as u32, center.y as u32));
    click(&mut app, center)?;
    assert_eq!(app.studio.editor.selection, Selection::Object(1));
    let a = center + vec2(47., 0.);
    let b = a + vec2(50., 0.);
    app.tick(vec![Event::PointerMoved(a)], DT)?;
    app.tick(vec![mouse(a, true)], DT)?;
    for i in 1..=4 {
        app.tick(vec![Event::PointerMoved(a + (b - a) * i as f32 / 4.)], DT)?;
    }
    app.tick(vec![mouse(b, false)], DT)?;
    let moved = app.studio.editor.scene.get(1).unwrap().transform.position;
    assert!(moved.x > 0.4 && moved.y == start.y && moved.z == start.z, "Gizmo {moved:?}");
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, scene, "One drag must undo as one transaction");
    key(&mut app, Key::Y, true)?;
    assert_eq!(app.studio.editor.scene.get(1).unwrap().transform.position, moved);
    key(&mut app, Key::D, true)?;
    assert_eq!(app.studio.editor.scene.entities.len(), 2);
    key(&mut app, Key::Delete, false)?;
    assert_eq!(app.studio.editor.scene.entities.len(), 1);
    key(&mut app, Key::T, false)?;
    assert_eq!(app.studio.editor.tool, Tool::Sculpt);
    click(&mut app, center + vec2(-25., 80.))?;
    let edited = &app.studio.editor.scene.terrain.as_ref().unwrap().strokes;
    assert_eq!(edited.len(), 1);
    let hit = edited[0].center;
    assert!(app.studio.renderer.resources.field.as_ref().unwrap().height(hit) > 0.2);
    key(&mut app, Key::S, true)?;
    assert!(!app.studio.editor.dirty());
    let saved = Scene::load(&path)?;
    assert_eq!(saved, app.studio.editor.scene);
    key(&mut app, Key::F5, false)?;
    app.run(10)?;
    assert!(app.studio.editor.game.as_ref().unwrap().ticks >= 10);
    key(&mut app, Key::P, false)?;
    let ticks = app.studio.editor.game.as_ref().unwrap().ticks;
    app.run(4)?;
    assert_eq!(ticks, app.studio.editor.game.as_ref().unwrap().ticks);
    key(&mut app, Key::F10, false)?;
    assert_eq!(ticks + 1, app.studio.editor.game.as_ref().unwrap().ticks);
    key(&mut app, Key::Escape, false)?;
    assert!(app.studio.editor.game.is_none());
    assert_eq!(saved, app.studio.editor.scene);
    app.studio.editor.requested = Some(Command::Add("sphere".into()));
    app.run(2)?;
    assert_eq!(app.studio.editor.scene.entities.len(), 2);
    app.studio.editor.requested = Some(Command::Load(path));
    app.run(2)?;
    assert_eq!(saved, app.studio.editor.scene);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn paint_mask_preview_and_runtime_agree() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Habitat.dream");
    let mut s = Scene::default();
    s.camera.position = Vec3::new(0., 4., 6.);
    s.camera.aim(Vec3::ZERO);
    s.terrain = Some(Terrain {
        resolution: 64,
        size: 18.,
        biomes: vec![Biome { domain: Domain::Painted, material: Some(3), height: 0.5, ..Default::default() }],
        ..Default::default()
    });
    let mut foliage = Entity::new(3, "Tufts", Vec3::ZERO).with_mesh("grass");
    foliage.scatter = Some(Scatter { biome: 1, density: 19., radius: 9., ..Default::default() });
    s.entities.push(foliage);
    s.save(&path)?;
    let mut editor = Editor::new(path.clone(), s, false);
    editor.options.quality = Quality::Low;
    let mut app = Offscreen::new(editor, [1360, 820])?;
    app.run(4)?;
    key(&mut app, Key::B, false)?;
    app.run(3)?;
    assert_eq!(app.studio.editor.drawer, Drawer::Biomes);
    assert_eq!(app.studio.editor.selection, Selection::Biomes);
    assert!(!app.studio.editor.dirty());
    let center = app.studio.editor.viewport.center();
    let count = |app: &Offscreen| app.studio.renderer.resources.placements(3).unwrap().len();
    assert_eq!(count(&app), 0);
    click(&mut app, center)?;
    let painted = count(&app);
    assert!(painted > 30);
    key(&mut app, Key::Z, true)?;
    assert_eq!(count(&app), 0);
    key(&mut app, Key::Y, true)?;
    assert_eq!(count(&app), painted);
    app.studio.editor.preview_biome(1, true);
    app.run(4)?;
    let bare = app.studio.renderer.stats.visible;
    let before = app.read()?;
    app.studio.editor.preview_biome(1, false);
    app.run(4)?;
    assert!(app.studio.renderer.stats.visible > bare);
    assert_ne!(app.read()?, before);
    key(&mut app, Key::S, true)?;
    let saved = Scene::load(&path)?;
    assert_eq!(saved.terrain.as_ref().unwrap().biomes[0].paint.len(), 1);
    key(&mut app, Key::F5, false)?;
    app.run(3)?;
    let game = app.studio.editor.game.as_ref().unwrap();
    assert!(game.field.as_ref().unwrap().height(glam::Vec2::ZERO) > 0.15);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn probe_extract_undo_and_erase_in_a_population() -> Result<()> {
    use dreamlight::{
        clearance,
        terrain::{Field, scatter},
    };
    use glam::{Mat4, Vec2};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Survey.dream");
    let mut scene = Scene::default();
    let spec = Terrain { size: 24., resolution: 64, biomes: vec![Biome::default()], ..Default::default() };
    let field = Field::load(&spec, dir.path())?;
    scene.terrain = Some(spec);
    let s = Scatter {
        count: 32,
        seed: 61,
        variants: 1,
        scale: Vec2::splat(0.7),
        contact: Contact::Settle,
        spacing: 1.5,
        offset: 0.35,
        radius: 7.,
        biome: 1,
        ..Default::default()
    };
    let points = scatter(&s, Mat4::IDENTITY, Some(&field));
    let source = points[3];
    let pt = source.model.w_axis.truncate();
    scene.camera.position = pt + Vec3::new(0., 2., 0.18);
    scene.camera.aim(pt);
    let mut layer = Entity::new(12, "Stones", Vec3::ZERO).with_mesh("cube");
    layer.scatter = Some(s);
    scene.entities.push(layer);
    let mut actor = Entity::new(20, "Track", pt + Vec3::X * 2.);
    actor.body = Some(Body { extents: Vec3::splat(0.15), ..Default::default() });
    scene.entities.push(actor);
    scene.sequences.push(Sequence {
        duration: 2.,
        tracks: vec![Track {
            target: 20,
            keys: [-0.84, 0.84]
                .into_iter()
                .enumerate()
                .map(|(i, x)| Keyframe {
                    time: i as f32 * 2.,
                    transform: Transform::at(pt + Vec3::X * x),
                    ..Default::default()
                })
                .collect(),
        }],
        ..Default::default()
    });
    scene.save(&path)?;
    let mut editor = Editor::new(path.clone(), scene, false);
    editor.options.quality = Quality::Balanced;
    editor.drawer = Drawer::Profiler;
    editor.tool = Tool::Select;
    let mut app = Offscreen::new(editor, [1300, 820])?;
    app.run(4)?;
    let p = app.studio.editor.viewport.center();
    let mods = Modifiers { shift: true, ..Default::default() };
    let button =
        |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: mods };
    app.tick(vec![Event::PointerMoved(p), Event::ModifiersChanged(mods)], DT)?;
    app.tick(vec![button(true)], DT)?;
    app.tick(vec![button(false)], DT)?;
    let hit =
        app.studio.editor.sampled_surface().expect("Shift-click must inspect the original visible instance");
    assert_eq!(hit.id, 12);
    assert_eq!(hit.instance, Some(3));
    assert_eq!(hit.site, Some(source.site));
    assert_eq!(hit.ground.as_ref().unwrap().biomes[0].0, 1);
    assert!(hit.world.unwrap().distance(pt + Vec3::Y * 0.35) < 0.11);
    let verify = |app: &Offscreen| {
        clearance::check(&app.studio.editor.scene, &app.studio.renderer.resources, 0, 0, 64, 0.)
    };
    let hits = verify(&app)?;
    assert!(hits.iter().any(|h| h.id == 12 && h.instance == Some(3) && h.site == Some(source.site)));
    let mut preview = app.studio.editor.scene.clone();
    let resources = &app.studio.renderer.resources;
    let mut stale = hits.clone();
    stale[0].origin.x += 100.;
    assert!(clearance::exclude_generated(&mut preview, resources, &stale).is_err());
    assert_eq!(preview, app.studio.editor.scene);
    preview.get_mut(12).unwrap().locked = true;
    assert_eq!(clearance::exclude_generated(&mut preview, resources, &hits)?, 0);
    preview.get_mut(12).unwrap().locked = false;
    assert_eq!(preview, app.studio.editor.scene);
    assert_eq!(clearance::exclude_generated(&mut preview, resources, &hits)?, 1);
    assert_eq!(preview.get(12).unwrap().scatter.as_ref().unwrap().excluded, vec![source.site]);
    app.studio.editor.requested = Some(Command::Extract { keep: true });
    app.tick(vec![Event::ModifiersChanged(Modifiers::NONE)], DT)?;
    app.run(3)?;
    assert_eq!(app.studio.editor.selection, Selection::Object(21));
    let actor = app.studio.editor.scene.get(21).unwrap();
    assert!(actor.transform.matrix().abs_diff_eq(source.model, 0.0001));
    assert_eq!(actor.mesh.as_ref().unwrap().surface.tint, source.tint);
    assert_eq!(actor.mesh.as_ref().unwrap().contact, Contact::Settle);
    assert_eq!(app.studio.renderer.pick(Vec2::splat(0.5))?, 21);
    let hits = verify(&app)?;
    assert!(hits.iter().any(|h| h.id == 21 && h.instance.is_none()));
    let mut preview = app.studio.editor.scene.clone();
    assert_eq!(clearance::exclude_generated(&mut preview, &app.studio.renderer.resources, &hits)?, 0);
    assert_eq!(preview, app.studio.editor.scene);
    key(&mut app, Key::Z, true)?;
    assert!(app.studio.editor.scene.get(21).is_none());
    assert_eq!(app.studio.renderer.resources.placements(12).unwrap(), points);
    app.studio.editor.sample_surface(&app.studio.renderer, Vec2::splat(0.5))?;
    app.studio.editor.requested = Some(Command::Extract { keep: false });
    app.run(3)?;
    assert!(verify(&app)?.is_empty());
    let mut remaining = points;
    remaining.remove(3);
    assert_eq!(app.studio.renderer.resources.placements(12).unwrap(), remaining);
    app.studio.editor.save()?;
    let loaded = Scene::load(&path)?;
    assert_eq!(
        scatter(loaded.get(12).unwrap().scatter.as_ref().unwrap(), Mat4::IDENTITY, Some(&field)),
        remaining
    );
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn tracks_drag_undo_save_reload_and_erase() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Proof.dream");
    let mut scene = Scene::default();
    scene.camera.position = Vec3::new(0., 4., 2.);
    scene.camera.aim(Vec3::ZERO);
    scene.terrain = Some(Terrain {
        resolution: 64,
        size: 16.,
        detail: GroundDetail { geometry: true, ..Default::default() },
        ..Default::default()
    });
    scene.save(&path)?;
    let mut editor = Editor::new(path.clone(), scene.clone(), false);
    editor.options.quality = Quality::Low;
    editor.show_tracks();
    let mut app = Offscreen::new(editor, [1376, 856])?;
    app.run(5)?;
    assert_eq!(app.studio.editor.tool, Tool::Sculpt);
    assert!(!app.studio.editor.dirty());
    let center = app.studio.editor.viewport.center();
    let rev = app.studio.renderer.resources.terrain_revision;
    let point = |s: f32| center + vec2(0., 125. - 270. * s);
    app.tick(vec![Event::PointerMoved(point(0.))], DT)?;
    app.tick(vec![mouse(point(0.), true)], DT)?;
    for i in 1..=14 {
        app.tick(vec![Event::PointerMoved(point(i as f32 / 14.))], DT)?;
    }
    app.tick(vec![mouse(point(1.), false)], DT)?;
    app.run(2)?;
    let count = app.studio.editor.scene.impressions.len();
    assert!(count >= 3, "Only {count} impressions");
    assert!(app.studio.renderer.stats.soil_pages > 0);
    assert_eq!(app.studio.renderer.stats.soil_uploads, 0);
    assert_eq!(app.studio.renderer.resources.terrain_revision, rev);
    assert_eq!(app.studio.editor.scene.terrain, scene.terrain);
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, scene);
    key(&mut app, Key::Y, true)?;
    key(&mut app, Key::S, true)?;
    let saved = Scene::load(&path)?;
    assert_eq!(saved.impressions.len(), count);
    let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
    app.tick(vec![Event::ModifiersChanged(ctrl), Event::PointerMoved(point(0.))], DT)?;
    for pressed in [true, false] {
        app.tick(
            vec![Event::PointerButton {
                pos: point(0.),
                button: PointerButton::Primary,
                pressed,
                modifiers: ctrl,
            }],
            DT,
        )?;
    }
    assert_eq!(app.studio.editor.scene.impressions.len(), count - 1);
    assert_eq!(app.studio.editor.scene.terrain, scene.terrain);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn walk_recorder_is_one_edit_and_keeps_the_original_ground() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Walking.dream");
    let mut scene = Scene {
        terrain: Some(Terrain {
            resolution: 64,
            size: 24.,
            detail: GroundDetail { geometry: true, ..Default::default() },
            ..Default::default()
        }),
        ..Default::default()
    };
    scene.spawn.position = Vec3::new(0., 1.66, 4.);
    scene.soil.footsteps = true;
    scene.save(&path)?;
    let mut editor = Editor::new(path.clone(), scene.clone(), false);
    editor.options.quality = Quality::Low;
    let mut app = Offscreen::new(editor, [1120, 710])?;
    app.run(3)?;
    key(&mut app, Key::F8, false)?;
    assert!(app.studio.editor.game.as_ref().unwrap().walk_take_time().is_some());
    let move_key = |pressed| Event::Key {
        key: Key::W,
        physical_key: Some(Key::W),
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    app.tick(vec![move_key(true)], DT)?;
    app.run(42)?;
    app.tick(vec![move_key(false)], DT)?;
    key(&mut app, Key::Escape, false)?;
    app.run(3)?;
    let editor = &app.studio.editor;
    assert!(editor.game.is_none() && editor.dirty());
    assert_eq!(editor.drawer, Drawer::Timeline);
    assert!(editor.scene.impressions.is_empty());
    let seq = editor.scene.sequences.last().unwrap();
    assert!(seq.contacts.len() >= 2, "{} contacts", seq.contacts.len());
    let end = seq.duration;
    app.studio.editor.seek(0, end)?;
    app.run(3)?;
    assert!(app.studio.renderer.stats.soil_pages > 0);
    app.studio.editor.seek(0, 0.)?;
    app.run(3)?;
    assert_eq!(app.studio.renderer.stats.soil_pages, 0);
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, scene);
    let tape = app.studio.editor.last_inputs.clone().expect("Walk contains controls");
    let ticks = tape.ticks();
    app.studio.editor.replay(tape, &mut app.studio.renderer)?;
    app.run(ticks as usize + 2)?;
    let played = app.studio.editor.playback.as_ref().unwrap();
    assert!(played.done());
    assert_eq!(played.checks, 1);
    assert_eq!(app.studio.editor.game.as_ref().unwrap().ticks, ticks);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn study_uses_snapshot_and_applies_one_undoable_change() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Study.dream");
    let mut scene = Scene::default();
    scene.entities.push(Entity::new(1, "Cube", Vec3::ZERO).with_mesh("cube"));
    scene.save(&path)?;
    let mut editor = Editor::new(path, scene.clone(), false);
    editor.options.quality = Quality::Low;
    let mut app = Offscreen::new(editor, [1616, 970])?;
    app.run(4)?;
    app.studio.editor.start_study()?;
    let start = std::time::Instant::now();
    while app.studio.editor.comparing() {
        assert!(start.elapsed().as_secs() < 90);
        app.run(1)?;
    }
    app.run(4)?;
    assert_eq!(app.studio.editor.scene, scene);
    click(&mut app, Pos2::new(433., 247.))?;
    assert_eq!(app.studio.editor.scene, scene);
    click(&mut app, Pos2::new(1319., 827.))?;
    let mut changed = scene.clone();
    changed.environment.sun_azimuth -= 8.;
    changed.environment.sun_altitude += 5.;
    assert_eq!(app.studio.editor.scene.environment, changed.environment);
    assert_eq!(app.studio.editor.scene, changed);
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, scene);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn fracture_preview_receives_input_and_preserves_the_authoring_scene() -> Result<()> {
    let path = std::path::PathBuf::from("projects/Stillwater/Canopy.dream");
    let scene = Scene::load(&path)?;
    let mut editor = Editor::new(path, scene.clone(), false);
    editor.options.quality = Quality::Balanced;
    editor.selection = Selection::Object(540);
    editor.drawer = Drawer::Fracture;
    let mut app = Offscreen::new(editor, [1600, 960])?;
    app.run(5)?;
    let origin = app.studio.editor.viewport.left_top();
    assert_eq!(app.studio.renderer.resources.fragment_count(), 17);
    click(&mut app, origin + vec2(34., -19.))?;
    assert_eq!(app.studio.renderer.resources.fragment_count(), 0);
    click(&mut app, origin + vec2(183., -19.))?;
    app.run(8)?;
    assert_eq!(app.studio.renderer.resources.fragment_count(), 17);
    assert!(app.studio.renderer.stats.particles > 0);
    assert_eq!(app.studio.editor.scene, scene);
    app.studio.editor.drawer = Drawer::Assets;
    app.run(3)?;
    assert!(app.studio.renderer.resources.field.is_some());
    assert_eq!(app.studio.renderer.resources.fragment_count(), 0);
    assert!(app.studio.renderer.stats.resident > 90000);
    assert_eq!(app.studio.editor.scene, scene);
    key(&mut app, Key::F5, false)?;
    app.run(2)?;
    let game = app.studio.editor.game.as_ref().unwrap();
    assert_eq!(game.assembly(540).unwrap().fragments.len(), 17);
    assert!(std::ptr::eq(game.assembly(540).unwrap(), game.assembly(541).unwrap()));
    assert!(game.scene.get(540).unwrap().active);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn wire_actions_edit_and_review_without_mutating_the_scene() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Switch.dream");
    let mut switch = Entity::new(1, "Switch", Vec3::ZERO);
    switch.rules = vec![
        Rule {
            when: Trigger::Start,
            action: Action::Message,
            text: "Power available".into(),
            ..Default::default()
        },
        Rule { action: Action::SetVariable, text: "volts".into(), value: 12., ..Default::default() },
        Rule { action: Action::Score, once: true, ..Default::default() },
    ];
    let scene = Scene { terrain: None, entities: vec![switch], ..Default::default() };
    scene.save(&path)?;
    let mut editor = Editor::new(path.clone(), scene.clone(), false);
    editor.options.quality = Quality::Low;
    editor.selection = Selection::Object(1);
    editor.drawer = Drawer::Logic;
    let mut app = Offscreen::new(editor, [1600, 960])?;
    app.run(4)?;
    assert_eq!(app.studio.editor.scene, scene);
    let drag = |app: &mut Offscreen, from: Pos2, to: Pos2| -> Result<()> {
        app.tick(vec![Event::PointerMoved(from)], DT)?;
        app.tick(vec![mouse(from, true)], DT)?;
        for i in 1..=5 {
            app.tick(vec![Event::PointerMoved(from.lerp(to, i as f32 / 5.))], DT)?;
        }
        app.tick(vec![mouse(to, false)], DT)?;
        app.run(2)
    };
    let a = Pos2::new(381., 735.);
    drag(&mut app, a, Pos2::new(559., 775.))?;
    let mut wired = scene.clone();
    wired.entities[0].rules[1].when = Trigger::Start;
    assert_eq!(app.studio.editor.scene, wired);
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, scene);
    key(&mut app, Key::Y, true)?;
    assert_eq!(app.studio.editor.scene, wired);
    drag(&mut app, Pos2::new(288., 735.), Pos2::new(206., 683.))?;
    let rules = &app.studio.editor.scene.entities[0].rules;
    assert!(rules[0].diagram.input.is_some());
    assert_eq!(rules[0].diagram.input, rules[1].diagram.input);
    assert!(rules[2].diagram.input.is_none());
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, wired);
    drag(&mut app, a, Pos2::new(820., 745.))?;
    assert_eq!(app.studio.editor.scene.entities[0].rules.len(), 4);
    let new = &app.studio.editor.scene.entities[0].rules[3];
    assert!(new.diagram.output.is_some() && new.when == Trigger::Start);
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, wired);
    key(&mut app, Key::S, true)?;
    assert_eq!(Scene::load(&path)?, wired);
    key(&mut app, Key::F5, false)?;
    app.run(4)?;
    let g = app.studio.editor.game.as_ref().unwrap();
    assert_eq!(g.variables()["volts"], 12.);
    assert_eq!(g.logic_trace().entries.len(), 2);
    key(&mut app, Key::Escape, false)?;
    app.run(2)?;
    assert_eq!(app.studio.editor.scene, wired);
    app.studio.editor.show_logic_trace();
    app.run(3)?;
    click(&mut app, Pos2::new(302., 667.))?;
    app.run(3)?;
    click(&mut app, Pos2::new(502., 605.))?;
    assert_eq!(app.studio.editor.scene.entities[0].rules.len(), 4);
    assert_eq!(app.studio.editor.scene.entities[0].rules[3].action, Action::SetVariable);
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, wired);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn compare_mesh_levels_and_return_to_authoring() -> Result<()> {
    let path = std::path::PathBuf::from("projects/Stillwater/Canopy.dream");
    let scene = Scene::load(&path)?;
    let mut editor = Editor::new(path, scene.clone(), false);
    editor.options.quality = Quality::Balanced;
    editor.selection = Selection::Object(173);
    editor.drawer = Drawer::Model;
    let mut app = Offscreen::new(editor, [1600, 960])?;
    app.run(5)?;
    let costs = |app: &Offscreen| {
        let rows = app.studio.renderer.geometry_costs.as_ref().unwrap();
        let mut result = [[0u64; 3]; 3];
        for (i, value) in result.iter_mut().enumerate() {
            if let Some(row) = rows.iter().find(|r| r.id == 10 + i as u32) {
                *value = row.lod;
            }
        }
        result
    };
    let amounts = costs(&app);
    assert!(
        amounts[0][0] > amounts[1][1] && amounts[1][1] > amounts[2][2] && amounts[2][2] >= 55626,
        "{amounts:?}"
    );
    for (i, row) in amounts.iter().enumerate() {
        assert_eq!(row[i], row.iter().sum::<u64>());
    }
    let origin = app.studio.editor.viewport.left_top();
    click(&mut app, origin + vec2(225., -19.))?;
    app.run(2)?;
    let solo = costs(&app);
    assert_eq!(solo, [[0; 3], [0; 3], amounts[2]]);
    let p = app.studio.editor.viewport.center();
    let pixels = app.read()?;
    app.tick(vec![Event::PointerMoved(p), mouse(p, true)], DT)?;
    app.tick(vec![Event::PointerMoved(p + vec2(92., 39.))], DT)?;
    app.tick(vec![mouse(p + vec2(92., 39.), false)], DT)?;
    app.run(3)?;
    assert!(pixels.as_raw() != app.read()?.as_raw());
    click(&mut app, origin + vec2(33., -19.))?;
    app.run(3)?;
    assert_eq!(costs(&app), amounts);
    assert_eq!(app.studio.editor.scene, scene);
    app.studio.editor.drawer = Drawer::Assets;
    app.run(2)?;
    assert!(app.studio.renderer.resources.field.is_some());
    assert!(app.studio.renderer.geometry_costs.is_none());
    assert_eq!(app.studio.editor.scene, scene);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn bake_canopy_undo_and_play_install_the_same_ground_mask() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("Drift.dream");
    let mut s = Scene::default();
    s.camera.position = Vec3::new(0., 6., 8.);
    s.camera.aim(Vec3::ZERO);
    let projection = Projection {
        source: 2,
        parts: Intercept::Everything,
        drift: glam::Vec2::ZERO,
        spread: 0.,
        ..Default::default()
    };
    let biome = Biome {
        id: 7,
        name: "Rain of needles".into(),
        domain: Domain::Canopy,
        cover: Cover { projection, ..Default::default() },
        height: 0.51,
        ..Default::default()
    };
    s.terrain = Some(Terrain { size: 24., resolution: 64, biomes: vec![biome], ..Default::default() });
    let mut roof = Entity::new(2, "Crown", Vec3::new(0., 3., 0.)).with_mesh("plane");
    roof.transform.scale = Vec3::new(5., 1., 4.);
    s.entities.push(roof);
    let mut seeds = Entity::new(3, "Sedges", Vec3::ZERO).with_mesh("grass");
    seeds.scatter = Some(Scatter { biome: 7, density: 7., radius: 7., ..Default::default() });
    s.entities.push(seeds);
    s.save(&path)?;
    let mut editor = Editor::new(path.clone(), s, false);
    editor.preview_biome(7, false);
    editor.options.quality = Quality::Low;
    let mut app = Offscreen::new(editor, [1360, 880])?;
    app.run(3)?;
    let count = |app: &Offscreen| app.studio.renderer.resources.placements(3).unwrap().len();
    assert_eq!(count(&app), 0);
    app.studio.editor.project_canopy(7)?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while app.studio.editor.projecting_canopy() && std::time::Instant::now() < until {
        app.run(1)?;
    }
    app.run(3)?;
    assert!(!app.studio.editor.projecting_canopy());
    let n = count(&app);
    assert!(n > 15);
    let lift = app.studio.renderer.resources.field.as_ref().unwrap().height(glam::Vec2::ZERO);
    assert!(lift > 0.2);
    key(&mut app, Key::Z, true)?;
    app.run(2)?;
    assert_eq!(count(&app), 0);
    key(&mut app, Key::Y, true)?;
    app.run(2)?;
    assert_eq!(count(&app), n);
    key(&mut app, Key::S, true)?;
    let scene = Scene::load(&path)?;
    let b = &scene.terrain.as_ref().unwrap().biomes[0];
    assert!(tmp.path().join(&b.cover.image).is_file());
    assert_eq!(b.cover.signature, dreamlight::canopy::signature(&scene, 7)?);
    key(&mut app, Key::F5, false)?;
    app.run(2)?;
    let field = app.studio.editor.game.as_ref().unwrap().field.as_ref().unwrap();
    assert_eq!(field.height(glam::Vec2::ZERO), lift);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn title_navigation_pause_restart_and_change_route() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("Island.dream");
    let mut scene = Scene { name: "Island".into(), ..Default::default() };
    scene.camera.position = Vec3::new(0., 2., 4.);
    scene.camera.aim(Vec3::Y);
    scene.entities.push(Entity::new(1, "Beacon", Vec3::Y).with_mesh("sphere"));
    let mut next = scene.clone();
    next.name = "Pier".into();
    next.save(&root.path().join("Pier.dream"))?;
    scene.player.menu = Some(MainMenu {
        entries: vec![
            MenuEntry::default(),
            MenuEntry {
                title: "Sail to pier".into(),
                file: "Pier.dream".into(),
                yaw: -13.,
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    scene.save(&path)?;
    let mut editor = Editor::new(path, scene.clone(), true);
    editor.show_menu(0)?;
    let mut app = Offscreen::new(editor, [1360, 820])?;
    app.run(3)?;
    assert!(app.studio.editor.game.is_none() && !app.studio.editor.grab);
    assert_eq!(app.studio.editor.menu_index(), Some(0));
    key(&mut app, Key::ArrowDown, false)?;
    app.run(15)?;
    assert_eq!(app.studio.editor.menu_index(), Some(1));
    assert!(app.studio.editor.game.is_none());
    key(&mut app, Key::ArrowDown, false)?;
    key(&mut app, Key::Enter, false)?;
    key(&mut app, Key::ArrowDown, false)?;
    key(&mut app, Key::ArrowLeft, false)?;
    key(&mut app, Key::ArrowDown, false)?;
    key(&mut app, Key::ArrowLeft, false)?;
    key(&mut app, Key::Escape, false)?;
    assert!((app.studio.editor.render_scale - 0.95).abs() < 0.001);
    key(&mut app, Key::Enter, false)?;
    app.run(6)?;
    let e = &app.studio.editor;
    assert!(e.grab && !e.in_menu());
    let g = e.game.as_ref().unwrap();
    assert_eq!(g.scene.name, "Pier");
    assert_eq!(g.scene.camera, next.camera);
    assert!((g.scene.mixer.master - 0.75).abs() < 0.001);
    let ticks = g.ticks;
    key(&mut app, Key::Escape, false)?;
    app.run(3)?;
    assert!(app.studio.editor.paused && !app.studio.editor.grab);
    assert_eq!(app.studio.editor.game.as_ref().unwrap().ticks, ticks);
    key(&mut app, Key::ArrowDown, false)?;
    key(&mut app, Key::Enter, false)?;
    assert!(app.studio.editor.game.as_ref().unwrap().ticks < ticks);
    assert_eq!(app.studio.editor.game.as_ref().unwrap().scene.name, "Pier");
    key(&mut app, Key::Escape, false)?;
    click(&mut app, Pos2::new(220., 521.))?;
    app.run(3)?;
    assert_eq!(app.studio.editor.menu_index(), Some(1));
    assert!(app.studio.editor.game.is_none());
    click(&mut app, Pos2::new(210., 430.))?;
    app.run(3)?;
    assert_eq!(app.studio.editor.game.as_ref().unwrap().scene.name, "Island");
    assert_eq!(app.studio.editor.scene, scene);
    assert!(!app.studio.editor.dirty());
    Ok(())
}

#[test]
#[ignore = "requires the sample and a Vulkan, DX12, or Metal device"]
fn title_canopy_hands_off_both_scenes_without_advancing_the_survey() -> Result<()> {
    let path = std::path::PathBuf::from("projects/Stillwater/Canopy.dream");
    let world = Scene::load(&path)?;
    let mut e = Editor::new(path, world.clone(), true);
    e.show_menu(0)?;
    let mut app = Offscreen::new(e, [1360, 820])?;
    let snap = |app: &Offscreen, label: &str| -> Result<()> {
        if let Some(root) = std::env::var_os("DREAMLIGHT_MENU_CAPTURES") {
            std::fs::create_dir_all(&root)?;
            app.save(&std::path::PathBuf::from(root).join(format!("{label}.png")))?;
        }
        Ok(())
    };
    app.run(12)?;
    snap(&app, "RidgeTitle")?;
    click(&mut app, Pos2::new(131., 678.))?;
    app.run(10)?;
    snap(&app, "Controls")?;
    key(&mut app, Key::Escape, false)?;
    key(&mut app, Key::ArrowDown, false)?;
    app.run(26)?;
    assert_eq!(app.studio.editor.menu_index(), Some(1));
    snap(&app, "SedgeTitle")?;
    assert!(app.studio.editor.game.is_none());
    key(&mut app, Key::Enter, false)?;
    app.run(12)?;
    let g = app.studio.editor.game.as_ref().unwrap();
    assert_eq!((g.scene.name.as_str(), g.ticks, g.score), ("Sedge", 13, 0));
    assert!(g.pilot().is_none());
    assert!(!g.scene.get(961).unwrap().active);
    snap(&app, "SedgeArrival")?;
    key(&mut app, Key::Escape, false)?;
    app.run(4)?;
    snap(&app, "PauseSedge")?;
    click(&mut app, Pos2::new(217., 520.))?;
    app.run(3)?;
    assert!(app.studio.editor.game.is_none());
    key(&mut app, Key::ArrowDown, false)?;
    app.run(23)?;
    assert_eq!(app.studio.editor.menu_index(), Some(2));
    snap(&app, "DuskTitle")?;
    key(&mut app, Key::Enter, false)?;
    app.run(11)?;
    let g = app.studio.editor.game.as_ref().unwrap();
    assert_eq!((g.scene.name.as_str(), g.ticks, g.score), ("Sedge", 12, 0));
    assert!(g.scene.get(961).unwrap().active);
    assert_eq!(g.scene.environment.sky_light, 0.281);
    assert_ne!(g.scene.illumination.file, world.illumination.file);
    snap(&app, "DuskArrival")?;
    key(&mut app, Key::Escape, false)?;
    app.run(5)?;
    click(&mut app, Pos2::new(217., 520.))?;
    app.run(3)?;
    assert!(app.studio.editor.game.is_none());
    key(&mut app, Key::ArrowUp, false)?;
    key(&mut app, Key::ArrowUp, false)?;
    app.run(24)?;
    assert_eq!(app.studio.editor.menu_index(), Some(0));
    click(&mut app, Pos2::new(220., 419.))?;
    app.run(22)?;
    let g = app.studio.editor.game.as_ref().unwrap();
    assert_eq!(g.scene.name, "Canopy");
    assert_eq!(g.score, 0);
    assert_eq!(g.ticks, 22);
    assert_eq!(app.studio.editor.scene, world);
    snap(&app, "RidgeSpawn")?;
    Ok(())
}

#[test]
#[ignore = "requires the sample and a Vulkan, DX12, or Metal device"]
fn finish_each_trip_and_continue_from_the_results_screen() -> Result<()> {
    use dreamlight::replay::{Playback, Tape};
    let root = std::path::Path::new("projects/Stillwater");
    let path = root.join("Canopy.dream");
    let world = Scene::load(&path)?;
    let mut editor = Editor::new(path, world.clone(), true);
    editor.show_menu(0)?;
    let mut app = Offscreen::new(editor, [1360, 820])?;
    let enter = |pressed, repeat| Event::Key {
        key: Key::Enter,
        physical_key: Some(Key::Enter),
        pressed,
        repeat,
        modifiers: Modifiers::NONE,
    };
    app.run(4)?;
    for (slot, route, checks, label) in
        [(0, "Canopy", 12, "Departure"), (1, "Sedge", 9, "Survey"), (2, "Sedge", 9, "Night")]
    {
        app.tick(vec![enter(true, false)], DT)?;
        let g = app.studio.editor.game.as_mut().unwrap();
        assert_eq!((g.scene.name.as_str(), g.ticks), (route, 0));
        if slot != 0 {
            assert_eq!(g.scene.get(961).unwrap().active, slot == 2);
        }
        let mut play = Playback::new(Tape::load(&root.join(format!("{route}.dlplay")))?, &g.scene)?;
        while !play.done() {
            play.advance(g, DT)?;
        }
        assert_eq!(play.checks, checks);
        assert!(g.won && g.playing_sequence.is_none());
        while !g.results_ready() && g.ticks < play.total + 120 {
            g.advance(DT, Default::default());
        }
        assert!(g.results_ready());
        // Repetition from skipping or holding the confirm key cannot
        // dismiss the result. Only a new press may start the next trip.
        app.tick(vec![enter(true, true)], DT)?;
        app.tick(vec![enter(false, false)], DT)?;
        app.run(26)?;
        let e = &app.studio.editor;
        assert!(e.game.as_ref().unwrap().results_ready());
        assert!(!e.grab && !e.paused && e.scene == world);
        if let Some(folder) = std::env::var_os("DREAMLIGHT_MENU_CAPTURES") {
            app.save(&std::path::PathBuf::from(folder).join(format!("{label}Complete.png")))?;
        }
    }
    key(&mut app, Key::Enter, false)?;
    let e = &app.studio.editor;
    let g = e.game.as_ref().unwrap();
    assert!(e.grab && !g.won && g.score == 0 && g.scene.get(961).unwrap().active);
    key(&mut app, Key::Escape, false)?;
    click(&mut app, Pos2::new(217., 520.))?;
    app.run(3)?;
    assert_eq!(app.studio.editor.menu_index(), Some(2));
    assert!(app.studio.editor.game.is_none());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn edit_gravel_without_writing_a_recipe_until_generate() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("Field.dream");
    let mut scene = Scene { name: "Field study".into(), ..Default::default() };
    let recipe = Litter {
        pebble: Pebble { thickness: 0.401, rounding: 0.181, iron: 0.196 },
        width: 0.931,
        ..Litter::preset(Debris::Gravel)
    };
    let asset = dreamlight::project::save_litter(tmp.path(), &recipe)?;
    let mut item = Entity::new(631, "Shale flakes", Vec3::ZERO).with_mesh(&asset);
    item.scatter = Some(Scatter { radius: 3., density: 0.18, variants: recipe.variants, ..Default::default() });
    scene.terrain = Some(Terrain { resolution: 64, size: 24., ..Default::default() });
    scene.entities.push(item);
    scene.save(&path)?;
    let mut editor = Editor::new(path.clone(), scene.clone(), false);
    editor.options.quality = Quality::Balanced;
    editor.selection = Selection::Object(631);
    editor.drawer = Drawer::Model;
    let mut app = Offscreen::new(editor, [1768, 1056])?;
    let save = |app: &Offscreen, name: &str| -> Result<()> {
        if let Some(root) = std::env::var_os("DREAMLIGHT_COVER_CAPTURES") {
            let root = std::path::PathBuf::from(root);
            std::fs::create_dir_all(&root)?;
            app.save(&root.join(format!("{name}.png")))?;
        }
        Ok(())
    };
    let counts = |app: &Offscreen| {
        let mut totals = [0u64; 3];
        for row in app.studio.renderer.geometry_costs.as_ref().unwrap() {
            if (10..=12).contains(&row.id) {
                for (total, count) in totals.iter_mut().zip(row.lod) {
                    *total += count;
                }
            }
        }
        totals
    };
    app.run(11)?;
    save(&app, "Patch")?;
    let patch = counts(&app);
    assert!(patch[0] > patch[1] && patch[1] > patch[2] && patch[2] > 0, "{patch:?}");
    assert_eq!(app.studio.renderer.resources.fragment_count(), 1);
    click(&mut app, egui::pos2(567., 830.))?;
    app.run(10)?;
    save(&app, "Single")?;
    let single = counts(&app);
    assert!(single[0] < patch[0] && single[0] > 0 && single[1] + single[2] == 0, "{patch:?}, {single:?}");
    let pixels = app.read()?;
    // The rounding slider modifies the preview but leaves the recipe and document alone.
    click(&mut app, egui::pos2(1671., 750.))?;
    app.run(10)?;
    save(&app, "Rounded")?;
    let rounded = app.read()?;
    let center = |image: &image::RgbaImage| image::imageops::crop_imm(image, 440, 201, 820, 433).to_image();
    let distance = |a: &image::RgbaImage, b: &image::RgbaImage| -> u64 {
        center(a).as_raw().iter().zip(center(b).as_raw()).map(|(x, y)| u64::from(x.abs_diff(*y))).sum()
    };
    let change = distance(&pixels, &rounded);
    assert!(change > 100_000);
    // Compare against the unmodified sample, then return to the same draft.
    click(&mut app, egui::pos2(642., 830.))?;
    app.run(9)?;
    assert!(distance(&pixels, &app.read()?) < change / 4);
    click(&mut app, egui::pos2(699., 830.))?;
    app.run(9)?;
    assert!(distance(&rounded, &app.read()?) < change / 4);
    // Selecting a different variant leaves both the source and draft intact.
    click(&mut app, egui::pos2(299., 951.))?;
    app.run(4)?;
    assert!(distance(&rounded, &app.read()?) > change);
    save(&app, "Variant")?;
    assert_eq!(app.studio.editor.scene, scene);
    assert_eq!(std::fs::read_dir(tmp.path().join("assets/library"))?.count(), 1);
    assert_eq!(app.studio.renderer.resources.fragment_count(), 1);
    click(&mut app, egui::pos2(1501., 876.))?;
    app.run(9)?;
    save(&app, "Applied")?;
    let saved = &app.studio.editor.scene.get(631).unwrap().mesh.as_ref().unwrap().source;
    assert_ne!(saved, &asset);
    assert!(Litter::load(tmp.path(), saved)?.pebble.rounding > 0.6);
    assert_eq!(std::fs::read_dir(tmp.path().join("assets/library"))?.count(), 2);
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene, scene);
    app.studio.editor.drawer = Drawer::Assets;
    app.run(3)?;
    assert_eq!(app.studio.renderer.resources.fragment_count(), 0);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn capture_editor_and_play_with_the_same_profile_hotkeys() -> Result<()> {
    use dreamlight::{editor::ProfilePage, trace};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Markers.dream");
    let mut scene = Scene::default();
    let center = Vec3::new(0., 1., 0.);
    scene.camera.position = Vec3::new(0., 1.5, 5.);
    scene.camera.aim(center);
    scene.spawn = scene.camera.clone();
    scene.entities.push(Entity::new(1, "Marker", center).with_mesh("cube"));
    scene.save(&path)?;
    let mut e = Editor::new(path, scene.clone(), false);
    e.options.quality = Quality::Low;
    e.drawer = Drawer::Profiler;
    e.profile_page = ProfilePage::Trace;
    let mut app = Offscreen::new(e, [1680, 1010])?;
    for in_game in [false, true] {
        if in_game {
            app.studio.editor.play(&mut app.studio.renderer)?;
        }
        app.run(4)?;
        key(&mut app, Key::F9, false)?;
        app.run(6)?;
        key(&mut app, Key::F7, false)?;
        app.run(4)?;
        key(&mut app, Key::F9, false)?;
        app.studio.renderer.gpu.wait()?;
        app.run(3)?;
        let e = &mut app.studio.editor;
        assert!(e.profile_ready());
        assert!(e.profile_page == ProfilePage::Trace);
        let data = e.profile_frames();
        assert!(data.len() >= 13);
        assert!(data.iter().all(|f| f.ms >= f.submit && f.submit > 0. && f.clock == trace::Clock::Live));
        let marks = data.iter().filter(|f| !f.checkpoint.is_empty()).collect::<Vec<_>>();
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[1].checkpoint, "Mark 1");
        assert!(marks.iter().all(|f| f.objects.iter().any(|o| o.id == 1 && o.name == "Marker")));
        let timestamps =
            app.studio.renderer.gpu.device.features().contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);
        if timestamps {
            assert!(data.iter().any(|f| f.gpu.is_some_and(|t| t.total > 0.)));
        }
        let file = dir.path().join("Profile.jsonl");
        trace::save(&file, data)?;
        let tick = marks[1].tick;
        let pose = marks[1].camera.clone().unwrap();
        if !in_game {
            e.camera.yaw += 5.;
            e.load_profile(&file, Some(tick))?;
            assert_eq!(e.camera, pose);
            assert_eq!(e.scene, scene);
            assert!(e.load_profile(&file, Some(u64::MAX)).is_err());
            assert_eq!(e.camera, pose);
            // The timeline is interactive on the actual desktop renderer.
            // Return restores the pose from before the first visit.
            app.run(3)?;
            if let Some(dir) = std::env::var_os("DREAMLIGHT_PROFILE_CAPTURES") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir)?;
                app.save(&dir.join("Entered.png"))?;
            }
            let top = app.studio.editor.viewport.bottom();
            assert!(top <= 665., "The timeline needs space after its empty state");
            click(&mut app, Pos2::new(432., top + 62.))?;
            assert!(
                (app.studio.editor.camera.yaw - pose.yaw - 5.).abs() < 0.001,
                "camera yaw {} vs {}, {:?}",
                app.studio.editor.camera.yaw,
                pose.yaw,
                app.studio.editor.viewport
            );
            click(&mut app, Pos2::new(346., top + 62.))?;
            assert_eq!(app.studio.editor.camera, pose);
            click(&mut app, Pos2::new(18., top + 161.))?;
            assert_eq!(app.studio.editor.profile_selected().unwrap().tick, 1);
            let spike = app.studio.editor.profile_frames().iter().any(|f| f.ms > 1000. / 60.);
            click(&mut app, Pos2::new(if spike { 292. } else { 171. }, top + 261.))?;
            assert_eq!(app.studio.editor.profile_selected().unwrap().tick, tick);
            click(&mut app, Pos2::new(971., top + 205.))?;
            assert_eq!(app.studio.editor.selection, Selection::Object(1));
            assert_eq!(app.studio.editor.scene, scene);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn aim_inspect_design_and_undo_a_spotlight() -> Result<()> {
    use dreamlight::photometry::Profile;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Studio.dream");
    let mut s = Scene { terrain: None, ..Default::default() };
    s.camera.position = Vec3::new(0., 1., 6.);
    s.camera.aim(Vec3::new(0., 1., 0.));
    s.environment.sun_strength = 0.24;
    let mut plate = Entity::new(1, "Wall", Vec3::new(0., 1., -0.1)).with_mesh("cube");
    plate.transform.scale = Vec3::new(15., 8., 0.2);
    let mut head = Entity::new(2, "Study light", Vec3::new(0.8, 1.4, 2.4));
    head.light = Some(Light { kind: LightKind::Spot, cast_shadows: true, ..Default::default() });
    let mut side = Entity::new(3, "Study fill", Vec3::new(-1.2, 1.8, 2.8));
    side.light = Some(Light { color: Vec3::new(0.36, 0.6, 1.), ..Default::default() });
    s.entities = vec![plate, head, side];
    s.save(&path)?;
    let mut editor = Editor::new(path.clone(), s.clone(), false);
    editor.selection = Selection::Object(2);
    editor.options.quality = Quality::Balanced;
    editor.show_lamps(0.);
    let mut app = Offscreen::new(editor, [1780, 1030])?;
    let save = |app: &Offscreen, shot: &str| -> Result<()> {
        if let Some(folder) = std::env::var_os("DREAMLIGHT_LAMP_CAPTURES") {
            let root = std::path::PathBuf::from(folder);
            std::fs::create_dir_all(&root)?;
            app.save(&root.join(format!("{shot}.png")))?;
        }
        Ok(())
    };
    app.run(6)?;
    save(&app, "Study")?;
    assert_eq!(app.studio.renderer.stats.lights, 2);
    let press = |app: &mut Offscreen, x, y| click(app, egui::pos2(x, y));
    press(&mut app, 1169., 755.)?;
    app.run(2)?;
    assert!(app.studio.editor.options.view == ViewMode::Illuminance);
    press(&mut app, 1124., 787.)?;
    app.run(2)?;
    assert_eq!(app.studio.renderer.stats.lights, 1);
    save(&app, "Solo")?;
    press(&mut app, 1255., 787.)?;
    let target = app.studio.editor.viewport.center();
    click(&mut app, target)?;
    app.run(3)?;
    save(&app, "Aimed")?;
    let rotation = app.studio.editor.scene.get(2).unwrap().transform.rotation;
    assert!(rotation.length() > 8., "aim {rotation}");
    key(&mut app, Key::Z, true)?;
    assert_eq!(app.studio.editor.scene.get(2).unwrap().transform.rotation, Vec3::ZERO);
    press(&mut app, 1408., 725.)?;
    app.run(4)?;
    save(&app, "Design")?;
    press(&mut app, 1156., 901.)?;
    app.run(4)?;
    save(&app, "Assigned")?;
    let key_of =
        |app: &Offscreen| app.studio.editor.scene.get(2).unwrap().light.as_ref().unwrap().profile.clone();
    let beam = key_of(&app);
    assert!(!beam.is_empty());
    assert!(Profile::load(&resolve(dir.path(), &beam)?)?.design.is_some());
    key(&mut app, Key::Z, true)?;
    app.run(2)?;
    assert_eq!(key_of(&app), "");
    assert!(resolve(dir.path(), &beam)?.is_file());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn trace_lamps_from_a_sampled_wall() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Wall.dream");
    let mut s = Scene { terrain: None, ..Default::default() };
    s.camera.position = Vec3::new(0., 1., 6.);
    s.camera.aim(Vec3::new(0., 1., 0.));
    s.environment.sun_strength = 0.15;
    let mut wall = Entity::new(1, "Receiver", Vec3::new(0., 1., -0.1)).with_mesh("cube");
    wall.transform.scale = Vec3::new(15., 8., 0.2);
    s.entities.push(wall);
    for i in 0..91 {
        let pos = Vec3::new((i % 13) as f32 - 6., (i / 13) as f32 - 2., 0.62);
        let mut lamp = Entity::new(i + 2, format!("Cell {i:02}"), pos);
        lamp.light = Some(Light {
            intensity: 0.52,
            range: 1.23,
            color: Vec3::new(1., 0.55, 0.15),
            ..Default::default()
        });
        s.entities.push(lamp);
    }
    s.save(&path)?;
    let mut e = Editor::new(path, s, false);
    e.selection = Selection::Object(2);
    e.options.quality = Quality::Balanced;
    e.show_lamps(0.);
    let mut app = Offscreen::new(e, [1780, 1030])?;
    let save = |app: &Offscreen, name: &str| -> Result<()> {
        if let Some(folder) = std::env::var_os("DREAMLIGHT_LAMP_CAPTURES") {
            let root = std::path::PathBuf::from(folder);
            std::fs::create_dir_all(&root)?;
            app.save(&root.join(format!("{name}.png")))?;
        }
        Ok(())
    };
    app.run(6)?;
    save(&app, "Meters")?;
    click(&mut app, egui::pos2(1305., 755.))?;
    app.run(2)?;
    assert_eq!(app.studio.editor.options.view, ViewMode::LightDensity);
    let p = app.studio.editor.viewport.center();
    let mods = Modifiers { shift: true, ..Default::default() };
    let button =
        |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: mods };
    app.tick(vec![Event::PointerMoved(p), Event::ModifiersChanged(mods)], DT)?;
    app.tick(vec![button(true)], DT)?;
    app.tick(vec![button(false), Event::ModifiersChanged(Modifiers::default())], DT)?;
    app.run(6)?;
    save(&app, "WallTest")?;
    let sample = app.studio.editor.sampled_surface().unwrap().lights.as_ref().unwrap();
    assert_eq!(sample.in_range[0].0, 47);
    assert!(sample.candidates < sample.visible / 2);
    click(&mut app, egui::pos2(298., 430.))?;
    app.run(14)?;
    save(&app, "ListTest")?;
    click(&mut app, egui::pos2(338., 483.))?;
    app.run(4)?;
    save(&app, "Revealed")?;
    assert!(app.studio.editor.selection == Selection::Object(47));
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn save_apply_and_undo_a_lighting_setup() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Studio.dream");
    let mut s = Scene { terrain: None, ..Default::default() };
    s.camera.position = Vec3::new(0., 1.9, 3.3);
    s.camera.aim(Vec3::new(0., 0.6, 0.));
    let mut lantern = Entity::new(1, "Table light", Vec3::new(0.35, 1.4, 1.15));
    lantern.light =
        Some(Light { color: Vec3::new(1., 0.63, 0.32), intensity: 3., range: 3.4, ..Default::default() });
    s.entities.push(lantern);
    s.entities.push(Entity::new(2, "Ball", Vec3::new(0., 0.5, 0.)).with_mesh("sphere"));
    let mut base = Entity::new(3, "Table", Vec3::new(0., -0.1, 0.)).with_mesh("cube");
    base.transform.scale = Vec3::new(8., 0.2, 8.);
    s.entities.push(base);
    s.environment.sky_brightness = 0.14;
    s.environment.sun_strength = 0.3;
    s.environment.sky_light = 0.27;
    s.environment.sun_color = Vec3::new(0.35, 0.65, 1.);
    s.save(&path)?;
    let mut e = Editor::new(path, s, false);
    e.options.quality = Quality::Balanced;
    e.selection = Selection::World;
    let mut app = Offscreen::new(e, [1600, 975])?;
    let save = |app: &Offscreen, name: &str| -> Result<()> {
        if let Some(root) = std::env::var_os("DREAMLIGHT_SETUP_CAPTURES") {
            let root = std::path::PathBuf::from(root);
            std::fs::create_dir_all(&root)?;
            app.save(&root.join(format!("{name}.png")))?;
        }
        Ok(())
    };
    app.run(5)?;
    click(&mut app, egui::pos2(1353., 153.))?;
    app.run(12)?;
    save(&app, "World")?;
    click(&mut app, egui::pos2(1470., 259.))?;
    app.tick(vec![Event::Text("Ember".into())], DT)?;
    click(&mut app, egui::pos2(1310., 321.))?;
    app.run(3)?;
    save(&app, "Options")?;
    click(&mut app, egui::pos2(1360., 418.))?;
    app.run(5)?;
    save(&app, "Library")?;
    let assets = dreamlight::project::scan(dir.path())?;
    let key_of = assets.iter().find(|s| s.ends_with(".dlenv")).expect("setup on disk");
    let preset = dreamlight::lighting::Setup::load(dir.path(), key_of)?;
    assert_eq!(preset.fixtures.len(), 1);
    assert!(preset.post.is_some() && preset.probes.is_none());
    let target = &mut app.studio.editor.scene;
    target.get_mut(1).unwrap().active = false;
    target.environment.sun_strength = 13.;
    app.run(3)?;
    save(&app, "Changed")?;
    click(&mut app, egui::pos2(1349., 216.))?;
    app.run(6)?;
    save(&app, "Applied")?;
    assert!(app.studio.editor.scene.get(1).unwrap().active);
    assert_eq!(app.studio.editor.scene.environment.sun_strength, 0.3);
    key(&mut app, Key::Z, true)?;
    app.run(2)?;
    assert!(!app.studio.editor.scene.get(1).unwrap().active);
    assert_eq!(app.studio.editor.scene.environment.sun_strength, 13.);
    Ok(())
}
