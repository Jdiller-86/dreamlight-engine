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
