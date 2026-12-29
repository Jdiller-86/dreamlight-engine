//! Independent GLB surface settings survive the package and the draw stream.
use anyhow::Result;
use dreamlight::{assets, project, scene::*};
use glam::Vec3;
use std::{fs, path::Path};

fn station(root: &Path) -> Result<Scene> {
    fs::copy("projects/Stillwater/assets/instruments/tram_station.glb", root.join("dock.glb"))?;
    let mut world = Scene::default();
    let mut dock = Entity::new(8, "West anchorage", Vec3::ZERO).with_mesh("dock.glb");
    let m = dock.mesh.as_mut().unwrap();
    m.surface.roughness = 0.42;
    let (link, local) = m.edit_binding("Timber");
    assert_eq!(local.roughness, 0.42);
    *link = "oak.material".into();
    m.surface.roughness = 0.71;
    assert_eq!(m.binding("Oxide").1.roughness, 0.71);
    assert_eq!(m.binding("Timber").1.roughness, 0.42);
    let timber = Surface { metallic: 0.8, roughness: 0.23, maps: "oak.png".into(), ..Default::default() };
    fs::write(root.join("oak.material"), serde_json::to_vec(&timber)?)?;
    image::RgbImage::from_pixel(4, 4, image::Rgb([239, 52, 18])).save(root.join("oak.png"))?;
    world.entities.push(dock);
    let p = Vec3::new(0.04, 0.8, -0.17);
    world.camera.position = p + Vec3::new(0., 1.44, 0.1);
    world.camera.aim(p);
    Ok(world)
}

#[test]
fn linked_surface_files_follow_the_slot_into_the_package() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut s = station(root)?;
    let model = assets::load(root, "dock.glb")?;
    assert!(model.parts.iter().any(|p| p.material.slot.as_ref() == "Timber"));
    let p = root.join("Dock.dream");
    let packed = root.join("Dock.dlpak");
    s.save(&p)?;
    project::pack(&p, &packed)?;
    let mount = project::unpack(&packed)?;
    let dir = mount.path.parent().unwrap();
    for key in ["dock.glb", "oak.material", "oak.png"] {
        assert!(dir.join(key).is_file());
    }
    assert_eq!(Scene::load(&mount.path)?, s);
    fs::remove_file(root.join("oak.png"))?;
    assert!(project::pack(&p, &packed).is_err());
    let mesh = s.get_mut(8).unwrap().mesh.as_mut().unwrap();
    mesh.slots.remove("Timber");
    assert_eq!(mesh.binding("Timber").1.roughness, 0.71);
    s.save(&p)?;
    project::pack(&p, &packed)?;
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn imported_surface_hits_resolve_to_the_correct_slot() -> Result<()> {
    use dreamlight::editor::{Editor, studio::Offscreen};
    use glam::Vec2;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let s = station(root)?;
    let mut app = Offscreen::new(Editor::new(root.join("Dock.dream"), s, false), [1140, 756])?;
    app.run(3)?;
    let center = Vec2::splat(0.5);
    let hit = app.studio.renderer.inspect(center)?;
    assert_eq!(hit.slot.as_deref(), Some("Timber"));
    assert_eq!(hit.id, 8);
    assert!((hit.roughness - 0.23).abs() < 0.015);
    assert!((hit.metal - 0.8).abs() < 0.015);
    assert!(hit.base.x > 3. * hit.base.y);
    app.studio.editor.scene.get_mut(8).unwrap().mesh.as_mut().unwrap().slots.clear();
    app.run(2)?;
    let inherited = app.studio.renderer.inspect(center)?;
    assert_eq!(inherited.slot, hit.slot);
    assert!((inherited.roughness - 0.71).abs() < 0.015);
    assert!(inherited.metal < 0.01);
    // Repeat through a GPU-resident population, with its generated site id.
    let layer = app.studio.editor.scene.get_mut(8).unwrap();
    let scatter = Scatter { count: 1, radius: 0.1, scale: Vec2::ONE, clumping: 0., ..Default::default() };
    let point = dreamlight::terrain::scatter(&scatter, glam::Mat4::IDENTITY, None)[0];
    layer.scatter = Some(scatter);
    *layer.mesh.as_mut().unwrap().edit_binding("Timber").0 = "oak.material".into();
    let cam = &mut app.studio.editor.camera;
    cam.position = point.model.transform_point3(Vec3::new(0.04, 2.24, -0.07));
    cam.aim(point.model.transform_point3(Vec3::new(0.04, 0.8, -0.17)));
    app.run(3)?;
    let planted = app.studio.renderer.inspect(center)?;
    assert_eq!(planted.id, 8);
    assert_eq!(planted.instance, Some(0));
    assert_eq!(planted.site, Some(point.site));
    assert_eq!(planted.slot, hit.slot);
    assert!((planted.roughness - hit.roughness).abs() < 0.015);
    Ok(())
}

#[test]
fn importer_distinguishes_glazing_from_silhouette_maps() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let model = assets::load(root, "assets/instruments/cable_car.glb")?;
    let pane = &model.parts.iter().find(|p| p.material.slot.as_ref() == "Insulated glass").unwrap().material;
    assert!(pane.blend && pane.base.w > 0.1 && pane.base.w < 0.9);
    let leaves = assets::load(root, "assets/models/celandine_01/celandine_01.gltf")?;
    assert!(leaves.parts.iter().all(|m| !m.material.blend && m.material.cutoff > 0.));
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn glass_has_depth_motion_and_selection_after_linear_composition() -> Result<()> {
    use dreamlight::render::{Gpu, Options, Renderer};
    use glam::Vec2;
    let root = tempfile::tempdir()?;
    let mut scene = Scene { terrain: None, ..Default::default() };
    scene.environment.fog_density = 0.;
    scene.environment.wetness = 0.;
    scene.environment.water = false;
    scene.camera.position = Vec3::new(0., 0., 5.);
    scene.camera.aim(Vec3::ZERO);
    scene.post.temporal = true;
    // Draw order deliberately opposes distance order. At 0.5 per face, the
    // front closed shell transmits 1/4 of whatever is behind it.
    for (id, z, color) in [(1, 2., Vec3::Y), (2, 0., Vec3::X), (3, -2., Vec3::Z)] {
        let mut panel = Entity::new(id, "Layer", Vec3::Z * z).with_mesh("cube");
        panel.transform.scale = Vec3::new(2., 2., 0.1);
        let s = &mut panel.mesh.as_mut().unwrap().surface;
        s.unlit = true;
        s.tint = color;
        if id != 3 {
            s.coverage = Coverage::Blend;
            s.opacity = 0.5;
        }
        scene.entities.push(panel);
    }
    let mut opt = Options { quality: Quality::Balanced, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, root.path(), [352, 224], opt.quality, &scene.environment.sky)?;
    r.geometry_costs = Some(vec![]);
    r.render(&scene, &scene.camera, &opt)?;
    let center = Vec2::splat(0.5);
    let v = r.inspect(center)?;
    assert_eq!(v.id, 1);
    assert!((v.world.unwrap().z - 2.05).abs() < 0.02);
    assert!(v.radiance.abs_diff_eq(Vec3::new(0.1875, 0.75, 0.0625), 0.018), "{:?}", v.radiance);
    let totals = r.geometry_costs.as_ref().unwrap();
    assert_eq!(totals.iter().map(|c| c.triangles()).sum::<u64>(), r.stats.triangles);
    assert!(totals.iter().filter(|c| c.id != 3).all(|c| c.casters() == 0));
    let front = scene.get_mut(1).unwrap();
    front.transform.position.x += 0.1;
    front.mesh.as_mut().unwrap().surface.coverage = Coverage::Glass;
    opt.time += 1. / 60.;
    r.render(&scene, &scene.camera, &opt)?;
    let v = r.inspect(center)?;
    assert_eq!(r.pick(center)?, 1);
    assert!(v.radiance.is_finite() && v.radiance.x > 0.02);
    assert!(v.motion.x > 0.005 && v.motion.y.abs() < 0.001, "{:?}", v.motion);
    scene.get_mut(1).unwrap().mesh.as_mut().unwrap().surface.opacity = 0.;
    r.render(&scene, &scene.camera, &opt)?;
    assert_eq!(r.pick(center)?, 2);
    scene.get_mut(3).unwrap().transform.position.z = 2.63;
    r.render(&scene, &scene.camera, &opt)?;
    let v = r.inspect(center)?;
    assert_eq!(v.id, 3);
    assert!(v.radiance.z > 0.97 && v.radiance.x < 0.01);
    Ok(())
}
