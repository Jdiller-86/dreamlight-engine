//! Interchange and native editor tests for the display transform.
use anyhow::Result;
use dreamlight::{
    editor::{Command, Editor, studio::Offscreen},
    grade::Cube,
    project,
    render::{Gpu, Options, Renderer},
    scene::*,
};
use glam::{Vec2, Vec3};
use std::{fs, path::Path};

fn swap(root: &Path) -> Result<String> {
    let source = tempfile::tempdir()?;
    let table = source.path().join("Swap.cube");
    fs::write(&table, "LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n")?;
    project::import(root, &table)
}

#[test]
fn exported_grade_includes_curves_and_mix_and_travels_with_a_packed_scene() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let source = swap(root)?;
    let mut grade = ColorGrade { amount: 0.75, lut: source.clone(), ..Default::default() };
    grade.curves[2].insert(1, Vec2::new(0.5, 0.65));
    assert!(grade.export(root, &root.join(&source)).is_err());
    grade.export(root, &root.join("Combined.cube"))?;
    let table = Cube::load(root, "Combined.cube")?;
    let input = Vec3::new(0.125, 0.5, 0.75);
    let expected = input.lerp(Vec3::new(0.75, 0.65, 0.125), 0.75);
    assert!(table.sample(input).abs_diff_eq(expected, 1e-5));
    let mut scene = Scene::default();
    scene.post.grade = grade;
    let path = root.join("Scene.dream");
    let packed = root.join("Scene.dlpak");
    scene.save(&path)?;
    project::pack(&path, &packed)?;
    let open = project::unpack(&packed)?;
    assert_eq!(Scene::load(&open.path)?, scene);
    assert!(root.join(&source).exists());
    assert!(project::root_of(&open.path).join(&source).is_file());
    assert!(!project::root_of(&open.path).join("Combined.cube").exists());
    fs::write(root.join(&source), "LUT_3D_SIZE 2\n0 0 0")?;
    assert!(project::pack(&path, &packed).is_err());
    let mut bad = ColorGrade::default();
    bad.curves[0].insert(1, Vec2::ZERO);
    assert!(bad.validate().is_err());
    Ok(())
}
#[test]
#[ignore = "requires a graphics device"]
fn full_split_and_exported_looks_have_the_expected_pixels() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut world = Scene { terrain: None, ..Default::default() };
    let mut opt = Options { quality: Quality::Balanced, ..Default::default() };
    world.camera.position = Vec3::Z * 2.;
    world.camera.aim(Vec3::ZERO);
    world.environment.fog_density = 0.;
    world.post.temporal = false;
    let mut panel = Entity::new(8, "Swatch", Vec3::ZERO).with_mesh("cube");
    panel.transform.scale = Vec3::new(7., 4., 0.2);
    let m = &mut panel.mesh.as_mut().unwrap().surface;
    m.unlit = true;
    m.tint = Vec3::new(0.72, 0.11, 0.026);
    world.entities.push(panel);
    let mut r = Renderer::new(Gpu::headless()?, root, [344, 196], opt.quality, "")?;
    r.render(&world, &world.camera, &opt)?;
    let a = r.capture()?;
    let raw = r.inspect(Vec2::splat(0.5))?;
    assert_eq!(raw.id, 8);
    world.post.grade.lut = swap(root)?;
    opt.grade_split = true;
    r.render(&world, &world.camera, &opt)?;
    let b = r.capture()?;
    assert_eq!(a.get_pixel(70, 98), b.get_pixel(70, 98));
    let src = a.get_pixel(251, 98);
    let dst = b.get_pixel(251, 98);
    assert!(src[0] > src[2] + 75 && dst[0].abs_diff(src[2]) < 2 && dst[2].abs_diff(src[0]) < 2);
    assert_eq!(r.inspect(Vec2::splat(0.5))?.radiance, raw.radiance);
    opt.grade_split = false;
    world.post.grade.amount = 0.78;
    world.post.grade.curves[0].insert(1, Vec2::new(0.27, 0.37));
    r.render(&world, &world.camera, &opt)?;
    let live = r.capture()?;
    world.post.grade.export(root, &root.join("Look.cube"))?;
    world.post.grade = ColorGrade { lut: "Look.cube".into(), ..Default::default() };
    let path = root.join("Swatch.dream");
    world.save(&path)?;
    let pak = root.join("Swatch.dlpak");
    project::pack(&path, &pak)?;
    let mount = project::unpack(&pak)?;
    r.reload(project::root_of(&mount.path));
    world = Scene::load(&mount.path)?;
    r.render(&world, &world.camera, &opt)?;
    let exported = r.capture()?;
    assert!(live.as_raw().iter().zip(exported.as_raw()).all(|(p, q)| p.abs_diff(*q) <= 2));
    world.post.grade.amount = 0.;
    r.render(&world, &world.camera, &opt)?;
    assert!(a == r.capture()?);
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn curve_edit_is_one_undoable_drag_and_survives_save() -> Result<()> {
    use egui::{Event, Modifiers, PointerButton, Pos2};
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("Look.dream");
    let scene = Scene { terrain: None, ..Default::default() };
    scene.save(&path)?;
    let mut editor = Editor::new(path.clone(), scene.clone(), false);
    editor.options.quality = Quality::Balanced;
    let mut app = Offscreen::new(editor, [1104, 730])?;
    app.run(3)?;
    app.studio.editor.show_grading();
    app.run(6)?;
    let rect = app.studio.editor.grade_plot().unwrap();
    let start = rect.center();
    let end = start + egui::vec2(-19., -30.);
    let button = |pos: Pos2, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    for events in [
        vec![Event::PointerMoved(start)],
        vec![button(start, true)],
        vec![Event::PointerMoved(start + egui::vec2(2., -15.))],
        vec![Event::PointerMoved(end)],
        vec![button(end, false)],
    ] {
        app.tick(events, 1. / 60.)?;
    }
    let e = &mut app.studio.editor;
    let curve = &e.scene.post.grade.curves[0];
    assert_eq!(curve.len(), 3, "{curve:?}");
    assert!(curve[1].y > 0.61 && curve[1].x < 0.49);
    e.save()?;
    assert_eq!(Scene::load(&path)?, e.scene);
    e.requested = Some(Command::Undo);
    app.run(2)?;
    assert_eq!(app.studio.editor.scene, scene);
    Ok(())
}

#[test]
fn metering_parameters_are_bounded_and_survive_a_project_save() -> Result<()> {
    let mut scene = Scene::default();
    assert!(!serde_json::to_value(&scene)?["post"].as_object().unwrap().contains_key("local_exposure"));
    scene.post.local_exposure.enabled = true;
    scene.post.local_exposure.shadows = 1.68;
    let copy: Scene = serde_json::from_slice(&serde_json::to_vec(&scene)?)?;
    assert_eq!(scene.post, copy.post);
    assert!(!copy.post.local_exposure.active(ViewMode::Normals));
    scene.post.local_exposure.edges = 1.02;
    assert!(scene.validate().is_err());
    scene.post.local_exposure.edges = 0.3;
    scene.post.local_exposure.detail = f32::NAN;
    assert!(scene.validate().is_err());
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn exposure_recovers_both_ends_without_changing_radiance_or_debug_views() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut world = Scene { terrain: None, ..Default::default() };
    world.environment.fog_density = 0.;
    world.camera.position = Vec3::Z * 2.;
    world.camera.aim(Vec3::ZERO);
    world.post = Post {
        bloom: 0.,
        vignette: 0.,
        contrast: 1.,
        temporal: false,
        sharpness: 0.,
        fxaa: false,
        tonemap: Tone::Filmic,
        ..Default::default()
    };
    for (id, x, luma) in [(20, -2., 0.02_f32), (21, 2., 1.55)] {
        let mut swatch = Entity::new(id, "Meter", Vec3::X * x).with_mesh("cube");
        swatch.transform.scale = Vec3::new(4., 5., 0.1);
        let s = &mut swatch.mesh.as_mut().unwrap().surface;
        s.unlit = true;
        s.tint = Vec3::splat(luma.min(1.));
        s.emission = Vec3::splat((luma - 1.).max(0.));
        world.entities.push(swatch);
    }
    let mut opt = Options { quality: Quality::Balanced, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, tmp.path(), [515, 253], opt.quality, "")?;
    let render = |r: &mut Renderer, w: &Scene, settings: &Options| -> Result<_> {
        r.render(w, &w.camera, settings)?;
        r.capture()
    };
    let plain = render(&mut r, &world, &opt)?;
    let p = Vec2::new(0.25, 0.5);
    let dark = r.inspect(p)?.radiance;
    opt.view = ViewMode::BaseColor;
    let base = render(&mut r, &world, &opt)?;
    world.post.local_exposure =
        LocalExposure { enabled: true, shadows: 1.6, highlights: 1.1, detail: 0., ..Default::default() };
    assert_eq!(base, render(&mut r, &world, &opt)?);
    opt.view = ViewMode::Lit;
    let adjusted = render(&mut r, &world, &opt)?;
    assert_eq!(dark, r.inspect(p)?.radiance);
    assert!(adjusted.get_pixel(100, 125)[0] > plain.get_pixel(100, 125)[0] + 8);
    assert!(adjusted.get_pixel(407, 125)[0] + 8 < plain.get_pixel(407, 125)[0]);
    opt.view = ViewMode::Exposure;
    let map = render(&mut r, &world, &opt)?;
    let lift = map.get_pixel(100, 125);
    let lower = map.get_pixel(407, 125);
    assert!(lift[0] > lift[2] && lower[2] > lower[0]);
    opt.view = ViewMode::Lit;
    world.post.local_exposure.enabled = false;
    assert_eq!(render(&mut r, &world, &opt)?, plain);
    world.post.local_exposure.enabled = true;
    for size in [[17, 19], [127, 257], [513, 511], [515, 253]] {
        r.resize(size, opt.quality, "")?;
        let img = render(&mut r, &world, &opt)?;
        assert_eq!(img.dimensions(), (size[0], size[1]));
        if size == [515, 253] {
            assert_eq!(img, adjusted);
        }
    }
    Ok(())
}
