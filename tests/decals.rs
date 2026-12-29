//! Projected materials must preserve the original surface hit, material
//! identity and silhouette. Test overlap with real display attachments.
use anyhow::Result;
use dreamlight::{
    project,
    render::{Gpu, Options, Renderer},
    scene::*,
};
use glam::{Vec2, Vec3};
use std::path::Path;

fn panel_scene() -> Scene {
    let mut s = Scene::default();
    s.camera.position = Vec3::Z * 2.;
    s.camera.aim(Vec3::ZERO);
    s.post.temporal = false;
    let mut panel = Entity::new(17, "Blue panel", Vec3::ZERO).with_mesh("cube");
    panel.transform.scale = Vec3::new(4., 2., 0.08);
    let base = &mut panel.mesh.as_mut().unwrap().surface;
    base.tint = Vec3::new(0.06, 0.12, 0.87);
    base.roughness = 0.8;
    s.entities.push(panel);
    s
}
fn paint(id: Id, tint: Vec3, opacity: f32) -> Entity {
    let mut e = Entity::new(id, "Paint", Vec3::Z * 0.04);
    e.transform.rotation.x = 90.;
    e.transform.scale = Vec3::new(1.2, 0.3, 1.);
    e.decal = Some(Decal {
        tint,
        opacity,
        pigment: Pigment::Paint,
        shape: StampShape::Box,
        weathering: 0.,
        feather: 0.1,
        roughness: 0.36,
        metallic: 0.7,
        ..Default::default()
    });
    e
}
fn maps(root: &Path) -> Result<()> {
    let dir = root.join("chalk");
    std::fs::create_dir(&dir)?;
    for (file, pixel) in [("diff", [193, 21, 17]), ("normal", [192, 128, 238]), ("arm", [86, 53, 44])] {
        image::RgbImage::from_pixel(96, 72, image::Rgb(pixel)).save(dir.join(format!("{file}.png")))?;
    }
    let mask = image::GrayImage::from_fn(96, 72, |x, _| image::Luma([if x >= 48 { 255 } else { 0 }]));
    mask.save(dir.join("alpha.png"))?;
    Ok(())
}
#[test]
fn projected_maps_are_checked_cooked_and_included_in_packages() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let mut s = panel_scene();
    let mut e = paint(21, Vec3::ONE, 1.);
    e.decal.as_mut().unwrap().maps = "chalk".into();
    s.entities.push(e);
    let path = root.join("Hall.dream");
    s.save(&path)?;
    assert!(project::Dependencies::gather(&path).is_err());
    maps(root)?;
    let blocks = dreamlight::render::cook(&path, Quality::High)?;
    assert_eq!(blocks.written, 3);
    let package = root.join("Hall.dlpak");
    project::pack_with_cache(&path, &package, &blocks)?;
    let mounted = project::unpack(&package)?;
    assert_eq!(Scene::load(&mounted.path)?, s);
    assert_eq!(dreamlight::render::cook(&mounted.path, Quality::High)?.written, 0);
    s.get_mut(21).unwrap().decal.as_mut().unwrap().angle = -1.;
    assert!(s.validate().is_err());
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn sorted_overlays_preserve_id_depth_and_other_material_channels() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut s = panel_scene();
    let mut opts = Options { quality: Quality::Balanced, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, root.path(), [483, 327], opts.quality, "")?;
    let mid = Vec2::splat(0.5);
    r.render(&s, &s.camera, &opts)?;
    let base = r.inspect(mid)?;
    let side = r.inspect(Vec2::new(0.09, 0.47))?;
    assert!(base.base.z > 0.80);
    s.entities.push(paint(24, Vec3::X, 1.));
    s.entities.push(paint(25, Vec3::Y, 0.25));
    r.render(&s, &s.camera, &opts)?;
    let p = r.inspect(mid)?;
    assert_eq!(p.id, 17);
    assert_eq!(p.world, base.world);
    assert_eq!(p.normal, base.normal);
    assert_eq!(p.occlusion, base.occlusion);
    assert!((p.roughness - 0.36).abs() < 0.01 && (p.metal - 0.7).abs() < 0.01);
    assert!(p.base.abs_diff_eq(Vec3::new(0.75, 0.25, 0.), 0.01), "{p:?}");
    assert_eq!(side.base, r.inspect(Vec2::new(0.09, 0.47))?.base);
    assert_eq!((r.stats.decals, r.stats.decal_passes), (2, 1));
    s.get_mut(24).unwrap().decal.as_mut().unwrap().order = 1;
    r.render(&s, &s.camera, &opts)?;
    assert!(r.inspect(mid)?.base.abs_diff_eq(Vec3::X, 0.01));
    s.get_mut(24).unwrap().decal.as_mut().unwrap().receiver = Receiver::Terrain;
    s.get_mut(25).unwrap().transform.rotation.x = -90.;
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.inspect(mid)?.base, base.base);
    // Inside the projection, clipped corners still bound the receiver.
    s.get_mut(24).unwrap().decal.as_mut().unwrap().receiver = Receiver::Objects;
    s.camera.position.z = 0.124;
    opts.view = ViewMode::Decals;
    r.render(&s, &s.camera, &opts)?;
    let c = r.capture()?;
    assert!(c.get_pixel(241, 163)[0] > 220, "{:?} {:?} {:?}", c.get_pixel(241, 163), r.inspect(mid)?, r.stats);
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn a_masked_decal_tracks_its_parent_and_changes_surface_response() -> Result<()> {
    let dir = tempfile::tempdir()?;
    maps(dir.path())?;
    let mut s = panel_scene();
    let mut d = paint(21, Vec3::ONE, 1.);
    d.decal = Some(Decal {
        maps: "chalk".into(),
        tint: Vec3::ONE,
        pigment: Pigment::Paint,
        receiver: Receiver::Parent,
        shape: StampShape::Box,
        feather: 0.05,
        weathering: 0.,
        opacity: 1.,
        ..Default::default()
    });
    s.entities.push(d);
    s.reparent(21, 17)?;
    let opt = Options { quality: Quality::High, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, dir.path(), [512, 350], opt.quality, "")?;
    for x in [0., 0.47, -0.37] {
        s.get_mut(17).unwrap().transform.position.x = x;
        s.camera.position.x = x;
        r.render(&s, &s.camera, &opt)?;
        let a = r.inspect(Vec2::new(0.425, 0.5))?;
        let b = r.inspect(Vec2::new(0.575, 0.5))?;
        assert_eq!((a.id, b.id), (17, 17));
        assert!(a.base.z > 0.80 && b.base.z < 0.02);
        assert!(a.normal.x.abs() < 0.02 && b.normal.x > 0.26);
        assert!((b.roughness - 53. / 255.).abs() < 0.02 && b.occlusion < 0.45);
        assert!((b.metal - 44. / 255.).abs() < 0.02);
    }
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn studio_stamps_a_copy_on_a_scaled_parent_and_restores_it() -> Result<()> {
    use dreamlight::editor::{Command, Editor, Selection, studio::Offscreen};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Paint.dream");
    let mut s = panel_scene();
    s.entities[0].transform.rotation.y = 19.;
    s.save(&path)?;
    let mut editor = Editor::new(path.clone(), s, false);
    editor.options.quality = Quality::Low;
    let mut app = Offscreen::new(editor, [1280, 820])?;
    app.run(4)?;
    for (i, x) in [0.5, 0.81].into_iter().enumerate() {
        let studio = &mut app.studio;
        studio.editor.sample_surface(&studio.renderer, Vec2::new(x, 0.5))?;
        let pixel = studio.editor.sampled_surface().unwrap();
        assert_eq!(pixel.id, 17);
        let position = pixel.world.unwrap();
        let normal = pixel.normal;
        studio.editor.requested = Some(Command::ProjectDecal);
        app.run(4)?;
        let editor = &app.studio.editor;
        let id = 18 + i as u32;
        assert_eq!(editor.selection, Selection::Object(id));
        let e = editor.scene.get(id).unwrap();
        assert_eq!(e.parent, 17);
        assert_eq!(e.decal.as_ref().unwrap().receiver, Receiver::Parent);
        let m = editor.scene.poses()[&id].model;
        assert!(m.w_axis.truncate().abs_diff_eq(position, 0.0002));
        assert!(m.inverse().transpose().y_axis.truncate().normalize().dot(normal) > 0.999);
        let size = Vec3::from([Vec3::X, Vec3::Y, Vec3::Z].map(|a| m.transform_vector3(a).length()));
        assert!(size.abs_diff_eq(Vec3::new(0.68, 0.24, 0.68), 0.0002), "{size:?}");
        assert_eq!(app.studio.renderer.stats.decals, i as u32 + 1);
    }
    let studio = &mut app.studio;
    assert_ne!(
        studio.editor.scene.get(18).unwrap().decal.as_ref().unwrap().seed,
        studio.editor.scene.get(19).unwrap().decal.as_ref().unwrap().seed
    );
    studio.editor.requested = Some(Command::Undo);
    app.run(3)?;
    assert!(app.studio.editor.scene.get(19).is_none());
    app.studio.editor.requested = Some(Command::Redo);
    app.run(3)?;
    app.studio.editor.save()?;
    assert_eq!(Scene::load(&path)?, app.studio.editor.scene);
    assert_eq!(app.studio.renderer.stats.decals, 2);
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn procedural_marks_share_a_pass_and_follow_surface_placement() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = panel_scene();
    let mut layer = paint(32, Vec3::X, 1.);
    layer.transform = Transform::default();
    layer.parent = 17;
    let d = layer.decal.as_mut().unwrap();
    d.receiver = Receiver::Parent;
    d.size = Vec3::new(0.12, 0.02, 0.11);
    layer.scatter = Some(Scatter {
        count: 28,
        spacing: 0.31,
        scale: Vec2::ONE,
        align: 1.,
        slope: 180.,
        distance: 9.,
        on_mesh: Some(SurfaceScatter { height: Vec2::new(-100., 100.), ..Default::default() }),
        ..Default::default()
    });
    s.entities.push(layer);
    let mut opts = Options { quality: Quality::Balanced, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, dir.path(), [711, 403], opts.quality, "")?;
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.resources.placements(32).unwrap().len(), 28);
    assert!(r.stats.decals > 8);
    assert_eq!(r.stats.decal_passes, 1);
    let marked = r.capture()?;
    opts.hide_scatter = true;
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.stats.decals, 0);
    assert!(marked != r.capture()?);
    opts.hide_scatter = false;
    let layer = s.get_mut(32).unwrap();
    layer.scatter =
        Some(Scatter { count: 25, radius: 1.8, align: 1., spacing: 0.31, distance: 8., ..Default::default() });
    layer.parent = 0;
    layer.decal.as_mut().unwrap().receiver = Receiver::Terrain;
    s.entities.remove(0);
    s.terrain = Some(Terrain { size: 12., resolution: 64, ..Default::default() });
    s.camera.position = Vec3::new(0., 4., 0.1);
    s.camera.aim(Vec3::ZERO);
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.stats.decals, 25);
    assert_eq!(r.stats.decal_passes, 1);
    let p = r.resources.placements(32).unwrap()[3];
    let uv = s.camera.project(p.model.w_axis.truncate(), 711. / 403.).unwrap();
    let hit = r.inspect(uv)?;
    assert!(hit.base.x > 0.9 && hit.base.y < 0.02, "{hit:?}");
    s.entities[0].scatter.as_mut().unwrap().excluded.push(p.site);
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.stats.decals, 24);
    assert_ne!(hit.base, r.inspect(uv)?.base);
    s.camera.position.y = 10.;
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.stats.decals, 0);
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn projection_borrows_the_right_terrain_slice_without_new_texels() -> Result<()> {
    let dir = tempfile::tempdir()?;
    maps(dir.path())?;
    let mut s = panel_scene();
    s.terrain = Some(Terrain {
        base: -4.,
        size: 12.,
        resolution: 64,
        layers: [String::new(), String::new(), "chalk".into(), String::new()],
        ..Default::default()
    });
    let opts = Options { quality: Quality::High, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, dir.path(), [604, 360], opts.quality, "")?;
    r.render(&s, &s.camera, &opts)?;
    let before = r.stats.textures;
    let mut e = paint(24, Vec3::ONE, 1.);
    e.decal.as_mut().unwrap().maps = "chalk".to_owned();
    s.entities.push(e);
    r.render(&s, &s.camera, &opts)?;
    let p = r.inspect(Vec2::new(0.58, 0.5))?;
    assert!(p.base.x > 0.45 && p.base.y < 0.02 && p.base.z < 0.02, "{p:?}");
    assert_eq!(r.stats.textures, before);
    s.terrain.as_mut().unwrap().layers.swap(0, 2);
    r.render(&s, &s.camera, &opts)?;
    assert_eq!(r.inspect(Vec2::new(0.58, 0.5))?.base, p.base);
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn mixed_material_runs_are_seamless_and_keep_order_on_tile_boundaries() -> Result<()> {
    let dir = tempfile::tempdir()?;
    image::RgbImage::from_pixel(12, 8, image::Rgb([0, 255, 0])).save(dir.path().join("green.png"))?;
    let mut scene = panel_scene();
    let mut green = paint(32, Vec3::ONE, 0.5);
    green.decal.as_mut().unwrap().maps = "green.png".into();
    let mut paints = [paint(31, Vec3::X, 1.), green, paint(33, Vec3::Z, 0.25)];
    for e in &mut paints {
        e.transform.scale = Vec3::new(3.8, 0.2, 1.8);
    }
    scene.entities.extend(paints);
    let opts = Options { quality: Quality::High, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, dir.path(), [773, 451], opts.quality, "")?;
    r.render(&scene, &scene.camera, &opts)?;
    assert_eq!((r.stats.decals, r.stats.decal_passes), (3, 3));
    for x in [239., 240., 287., 288., 335., 336., 478., 479., 480.] {
        let p = r.inspect(Vec2::new((x + 0.5) / 773., 240.5 / 451.))?;
        assert_eq!(p.id, 17);
        assert!(p.base.abs_diff_eq(Vec3::new(0.375, 0.375, 0.25), 0.012), "{x} {p:?}");
    }
    scene.get_mut(32).unwrap().decal.as_mut().unwrap().order = 3;
    r.render(&scene, &scene.camera, &opts)?;
    assert_eq!((r.stats.decals, r.stats.decal_passes), (3, 2));
    let p = r.inspect(Vec2::splat(0.5))?;
    assert!(p.base.abs_diff_eq(Vec3::new(0.375, 0.5, 0.125), 0.012), "{p:?}");
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn a_generated_mark_can_be_detached_and_undone_without_regrowing_siblings() -> Result<()> {
    use dreamlight::editor::{Command, Editor, Selection, studio::Offscreen};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Silt.dream");
    let mut s = Scene {
        terrain: Some(Terrain { size: 16., resolution: 64, ..Default::default() }),
        ..Default::default()
    };
    s.post.temporal = false;
    s.camera.position = Vec3::new(0., 5., 0.02);
    s.camera.aim(Vec3::ZERO);
    let mut d = paint(4519, Vec3::new(0.65, 0.23, 0.1), 0.8);
    d.transform = Transform::default();
    let mark = d.decal.as_mut().unwrap();
    mark.size = Vec3::new(0.44, 0.13, 0.37);
    mark.receiver = Receiver::Terrain;
    mark.shape = StampShape::Patch;
    mark.weathering = 0.08;
    d.scatter = Some(Scatter {
        count: 8,
        radius: 1.47,
        spacing: 0.65,
        slope: 85.,
        distance: 18.,
        seed: 2314,
        align: 1.,
        ..Default::default()
    });
    s.entities.push(d);
    s.save(&path)?;
    let mut editor = Editor::new(path.clone(), s, false);
    editor.options.quality = Quality::Low;
    editor.options.view = ViewMode::Decals;
    let mut app = Offscreen::new(editor, [1423, 853])?;
    app.run(5)?;
    let st = &mut app.studio;
    let mut sites = st.renderer.resources.placements(4519).unwrap().to_vec();
    assert_eq!(sites.len(), 8);
    let q = sites.remove(2);
    let [w, h] = st.renderer.size();
    let uv = st.editor.camera.project(q.model.w_axis.truncate(), w as f32 / h as f32).unwrap();
    st.editor.sample_surface(&st.renderer, uv)?;
    let hit = st.editor.sampled_surface().unwrap();
    assert_eq!(hit.id, 0);
    let base = hit.base;
    let m = hit.decal.unwrap();
    assert_eq!(m.id, 4519);
    assert_eq!(m.site, Some(q.site));
    assert!((m.opacity - 0.8).abs() < 0.01);
    st.editor.requested = Some(Command::ExtractDecal { keep: true });
    app.run(4)?;
    let st = &mut app.studio;
    assert_eq!(st.renderer.resources.placements(4519).unwrap(), sites);
    assert_eq!(st.editor.selection, Selection::Object(4520));
    let single = st.editor.scene.get(4520).unwrap();
    assert!(single.transform.matrix().abs_diff_eq(q.model, 0.0001));
    assert!(single.scatter.is_none() && single.decal.is_some() && single.mesh.is_none());
    let new = st.renderer.inspect(uv)?;
    assert_eq!(new.decal.unwrap().id, 4520);
    assert!(new.decal.unwrap().site.is_none());
    assert_eq!(new.base, base);
    st.editor.requested = Some(Command::Undo);
    app.run(4)?;
    let st = &mut app.studio;
    assert_eq!(st.renderer.resources.placements(4519).unwrap().len(), 8);
    st.editor.sample_surface(&st.renderer, uv)?;
    assert_eq!(st.editor.sampled_surface().unwrap().decal.unwrap().site, Some(q.site));
    st.editor.requested = Some(Command::ExtractDecal { keep: false });
    app.run(3)?;
    let st = &mut app.studio;
    assert_eq!(st.renderer.resources.placements(4519).unwrap(), sites);
    assert!(st.renderer.inspect(uv)?.decal.is_none());
    st.editor.save()?;
    let s = Scene::load(&path)?;
    assert_eq!(s.get(4519).unwrap().scatter.as_ref().unwrap().excluded, vec![q.site]);
    Ok(())
}
