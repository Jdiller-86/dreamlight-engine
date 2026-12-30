use anyhow::Result;
use dreamlight::{
    assets,
    editor::{Command, Editor, Selection, studio::Offscreen},
    project,
    runtime::Game,
    scene::*,
    terrain::{
        self,
        surface::{self, Host},
    },
};
use glam::{Mat4, Vec2, Vec3};
use std::path::Path;

fn foundation() -> Scatter {
    Scatter {
        on_mesh: Some(SurfaceScatter::default()),
        align: 1.,
        slope: 180.,
        scale: Vec2::ONE,
        ..Default::default()
    }
}

#[test]
fn area_and_orientation_survive_anisotropic_transforms_and_slope_filters() -> Result<()> {
    let model = assets::load(Path::new("."), "cube")?;
    let mesh = Mesh::default();
    let pose = Mat4::from_scale(Vec3::new(3., 1., 2.));
    let run = |rule: &Scatter| {
        surface::scatter(rule, Mat4::IDENTITY, None, Host { mesh: &mesh, model: &model, pose, stand: None })
    };
    let mut rule = Scatter { count: 22_000, offset: 0.06, ..foundation() };
    let all = run(&rule);
    assert_eq!(all.area, 22.);
    assert_eq!(all.points.len(), 22000);
    let mut count = [0i32; 3];
    for p in &all.points {
        let n = p.model.y_axis.truncate();
        let at = p.model.w_axis.truncate();
        let i = n.abs().max_position();
        count[i] += 1;
        assert!((n[i] * at[i] - [1.56, 0.56, 1.06][i]).abs() < 0.0001);
    }
    for (v, expected) in count.iter().zip([4000, 12000, 6000]) {
        assert!((v - expected).abs() < 300);
    }
    rule.count = 200;
    rule.on_mesh.as_mut().unwrap().min_slope = 89.;
    rule.slope = 91.;
    rule.bearing = Bearing { direction: Heading::Downhill, spread: 0., ..Default::default() };
    let walls = run(&rule);
    assert_eq!(walls.points.len(), 200);
    for p in &walls.points {
        assert!(p.model.x_axis.truncate().abs_diff_eq(-Vec3::Y, 0.0001));
        assert!(p.model.y_axis.y.abs() < 0.00001);
    }
    rule.on_mesh.as_mut().unwrap().min_slope = 179.;
    rule.slope = 180.;
    let underside = run(&rule);
    assert!(underside.points.len() > 100);
    assert!(underside.points.iter().all(|p| p.model.y_axis.y < -0.9999));
    rule.on_mesh.as_mut().unwrap().slot = "Absent".into();
    assert!(run(&rule).points.is_empty());
    assert!(terrain::scatter(&rule, Mat4::IDENTITY, None).is_empty());
    Ok(())
}

#[test]
fn bark_decorations_follow_the_bent_triangle_on_a_bank() -> Result<()> {
    let root = Path::new(".");
    let mut model = assets::load(root, "cube")?;
    let mut field = terrain::Field::load(&Terrain { size: 8., resolution: 32, ..Default::default() }, root)?;
    // A curved bank distinguishes warping three corners from sampling the terrain
    // at the interpolated site. The two top triangles share one sloping plane.
    for z in 0..field.stride {
        for x in 0..field.stride {
            let p = field.point(x, z);
            field.cells[z * field.stride + x].height = 0.5 * p.x + 0.4 * p.x * p.x;
        }
    }
    let rule = Scatter { count: 100, slope: 40., offset: 0., ..foundation() };
    let mesh = Mesh { contact: Contact::Rooted, ..Default::default() };
    let run = |model: &assets::Model| {
        surface::scatter(
            &rule,
            Mat4::IDENTITY,
            Some(&field),
            Host { mesh: &mesh, model, pose: Mat4::IDENTITY, stand: None },
        )
    };
    for p in run(&model).points {
        assert!((p.model.w_axis.y - 0.5).abs() < 1e-5);
    }
    model.parts[0].material.bark = Some(0.8);
    let sites = run(&model).points;
    assert_eq!(sites.len(), 100);
    let t = 0.5 / 4.85;
    let gain = 1. - t * t * (3. - 2. * t);
    let normal = Vec3::new(-0.5 * gain, 1., 0.).normalize();
    for p in sites {
        let q = p.model.w_axis;
        assert!((q.y - (0.5 + gain * (0.5 * q.x + 0.1))).abs() < 1e-5);
        assert!(p.model.y_axis.truncate().abs_diff_eq(normal, 1e-5));
    }
    Ok(())
}

#[test]
fn instance_density_omissions_and_parent_exceptions_survive_recooks() -> Result<()> {
    let model = assets::load(Path::new("."), "plane")?;
    let mesh = Mesh { source: "plane".into(), ..Default::default() };
    let stand = Scatter { count: 3, scale: Vec2::ONE, radius: 9., ..Default::default() };
    let mut points = terrain::scatter(&stand, Mat4::IDENTITY, None);
    points[1].model *= Mat4::from_scale(Vec3::splat(2.));
    let run = |rule: &Scatter, points: &[_]| {
        surface::scatter(
            rule,
            Mat4::IDENTITY,
            None,
            Host { mesh: &mesh, model: &model, pose: Mat4::IDENTITY, stand: Some((&stand, points)) },
        )
        .points
    };
    let mut rule = Scatter { density: 25., ..foundation() };
    let before = run(&rule, &points);
    assert_eq!(before.len(), 150);
    let gone = before[102].site;
    rule.excluded.push(gone);
    let after: Vec<_> = before.into_iter().filter(|p| p.site != gone).collect();
    assert_eq!(run(&rule, &points), after);
    assert_eq!(run(&rule, &points[1..]), after[25..]);
    rule.density = 400.;
    rule.spacing = 0.16;
    let spaced = run(&rule, &points);
    assert!(spaced.len() > 70);
    for (i, p) in spaced.iter().enumerate() {
        assert!(spaced[i + 1..].iter().all(|q| q.model.w_axis.distance(p.model.w_axis) >= 0.15999));
    }
    Ok(())
}

fn scene() -> Scene {
    let mut parent = Entity::new(1, "Host", Vec3::Y).with_mesh("cube");
    parent.transform.scale = Vec3::new(2., 0.51, 2.);
    let mut child = Entity::new(2, "Sprouts", Vec3::ZERO).with_mesh("sphere");
    child.parent = 1;
    child.scatter =
        Some(Scatter { count: 19, slope: 5., scale: Vec2::splat(0.14), spacing: 0.2, ..foundation() });
    child.body = Some(Body { shape: Collider::Sphere, ..Default::default() });
    Scene { entities: vec![child, parent], terrain: None, ..Default::default() }
}

#[test]
fn support_hierarchy_prefabs_and_headless_physics_share_one_placement() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = scene();
    s.validate()?;
    let cooked = surface::cook(&s, dir.path(), None, s.get(2).unwrap())?;
    assert_eq!(cooked.len(), 19);
    let game = Game::start(&s, dir.path(), None)?;
    let origin = cooked[0].model.w_axis.truncate();
    let hit = game.physics.cast(origin + Vec3::Y, -Vec3::Y, 1.5).unwrap();
    assert_eq!(hit.id, 2);
    assert!((hit.point.y - origin.y - 0.07).abs() < 0.001);
    let prefab = dir.path().join("Stone.prefab");
    project::save_prefab(&s, 1, &prefab)?;
    let entities: Vec<Entity> = serde_json::from_slice(&std::fs::read(&prefab)?)?;
    let copy = project::instantiate(&mut s, &entities, Vec3::new(4., 1., 0.))?;
    assert!(s.entities.iter().any(|e| e.parent == copy && e.scatter.is_some()));
    let duplicate = project::duplicate(&mut s, 2)?;
    assert_eq!(s.get(duplicate).unwrap().parent, 1);
    assert!(s.reparent(duplicate, 0).is_err());
    s.reparent(duplicate, copy)?;
    s.validate()?;
    let child = s.get_mut(duplicate).unwrap();
    child.parent = 0;
    assert!(s.validate().is_err());
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn studio_regenerates_on_parent_edits_and_undo_removes_the_new_layer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Stone.dream");
    let mut s = scene();
    s.camera.position = Vec3::new(1.2, 2.25, 2.9);
    s.camera.aim(Vec3::Y);
    s.save(&path)?;
    let mut ed = Editor::new(path.clone(), s, false);
    ed.selection = Selection::Object(1);
    ed.options.quality = Quality::Low;
    let mut app = Offscreen::new(ed, [1360, 920])?;
    app.run(4)?;
    let before = app.studio.renderer.resources.placements(2).unwrap().to_owned();
    app.studio.editor.requested = Some(Command::AddSurface(Debris::Moss));
    app.run(4)?;
    assert_eq!(app.studio.editor.selection, Selection::Object(3));
    assert!(!app.studio.renderer.resources.placements(3).unwrap().is_empty());
    assert!(app.studio.renderer.resources.surface_stats(3).unwrap().area > 10.);
    app.studio.editor.save()?;
    assert_eq!(Scene::load(&path)?.get(3).unwrap().parent, 1);
    app.studio.editor.requested = Some(Command::Undo);
    app.run(3)?;
    assert!(app.studio.editor.scene.get(3).is_none());
    app.studio.editor.scene.get_mut(1).unwrap().transform.position += Vec3::X;
    app.run(3)?;
    let after = app.studio.renderer.resources.placements(2).unwrap();
    for (a, b) in before.iter().zip(after) {
        assert!((a.model.w_axis + Vec3::X.extend(0.)).abs_diff_eq(b.model.w_axis, 0.0001));
    }
    let parent = app.studio.editor.scene.get_mut(1).unwrap();
    parent.scatter = Some(Scatter { count: 3, ..Default::default() });
    app.run(3)?;
    let stand = app.studio.renderer.resources.placements(2).unwrap().to_owned();
    assert!(stand.iter().all(|p| p.site.support.is_some()));
    app.studio.editor.scene.get_mut(1).unwrap().scatter.as_mut().unwrap().seed += 1;
    app.run(3)?;
    let updated = app.studio.renderer.resources.placements(2).unwrap();
    assert_ne!(updated, stand);
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn stains_reach_only_their_support_and_follow_visibility() -> Result<()> {
    use dreamlight::render::{Gpu, Options, Renderer};
    let dir = tempfile::tempdir()?;
    let mut s = scene();
    s.camera.position = Vec3::new(0., 2.72, 0.01);
    s.camera.aim(Vec3::Y);
    s.post.temporal = false;
    let host = &mut s.get_mut(1).unwrap().mesh.as_mut().unwrap().surface;
    host.tint = Vec3::new(0.64, 0.1, 0.025);
    host.unlit = true;
    let mask = Stain {
        radius: 2.5,
        strength: 1.,
        feather: 0.09,
        tint: Vec3::new(0.01, 0.85, 0.02),
        ..Default::default()
    };
    let layer = s.get_mut(2).unwrap();
    let scatter = layer.scatter.as_mut().unwrap();
    scatter.scale = Vec2::ONE;
    scatter.offset = 0.001;
    scatter.stain = Some(mask);
    layer.mesh = Some(Mesh { source: "plane".into(), ..Default::default() });
    // Keep the receiving mesh visible while still rendering its contact marks.
    scatter.distance = 0.1;
    let mut opts = Options { quality: Quality::Low, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, dir.path(), [384, 224], opts.quality, "")?;
    r.render(&s, &s.camera, &opts)?;
    assert!(r.stats.stain_bytes > 0);
    let center = Vec2::splat(0.5);
    let a = r.inspect(center)?;
    assert_eq!(a.id, 1);
    let green = r.capture()?;
    let pixel = green.get_pixel(192, 112);
    assert!(pixel[1] > pixel[0] + 50, "{pixel:?}");
    opts.hide_scatter = true;
    r.render(&s, &s.camera, &opts)?;
    let red = r.capture()?;
    let pixel = red.get_pixel(192, 112);
    assert!(pixel[0] > pixel[1] + 50, "{pixel:?}");
    opts.hide_scatter = false;
    s.get_mut(2).unwrap().visible = false;
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.stats.stain_bytes, 0);
    assert_eq!(r.capture()?.get_pixel(192, 112), pixel);
    s.get_mut(2).unwrap().visible = true;
    let mut neighbor = s.get(1).unwrap().clone();
    neighbor.id = 3;
    neighbor.transform.position.y += 0.1;
    s.entities.push(neighbor);
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.inspect(center)?.id, 3);
    let pixel = *r.capture()?.get_pixel(192, 112);
    assert!(pixel[0] > pixel[1] + 50, "{pixel:?}");
    Ok(())
}
