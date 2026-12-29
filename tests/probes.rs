//! Exercise the native editor and asset pack with a small real HDR bake.
use anyhow::Result;
use dreamlight::{
    editor::{Editor, Selection, studio::Offscreen},
    project,
    render::volume::{Volume, signature},
    scene::*,
};
use glam::{UVec3, Vec3};
use std::time::{Duration, Instant};

fn drain(app: &mut Offscreen) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(60);
    while app.studio.editor.bake_progress().is_some() {
        assert!(Instant::now() < deadline, "Bake worker did not report completion");
        app.tick(vec![], 1. / 60.)?;
    }
    app.run(2)
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn lighting_survives_save_and_export_but_discards_stale_results() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let scene_path = root.join("Sunset.dream");
    let mut world = Scene {
        terrain: Some(Terrain { resolution: 64, size: 24., ..Default::default() }),
        ..Default::default()
    };
    world.illumination.grid = ProbeGrid {
        origin: Vec3::new(-1., 0.65, -1.),
        resolution: 16,
        counts: UVec3::splat(2),
        ..Default::default()
    };
    world.illumination.reflections = vec![ReflectionProbe {
        position: Vec3::new(0., 0.7, 1.4),
        half_size: Vec3::splat(5.),
        ..Default::default()
    }];
    world.illumination.face_size = 32;
    world.camera.position = Vec3::new(0., 0.7, 4.);
    world.camera.aim(Vec3::new(0., 0.7, 0.));
    let mut block = Entity::new(1, "Polished nickel", Vec3::new(0., 0.7, 0.)).with_mesh("cube");
    let surface = &mut block.mesh.as_mut().unwrap().surface;
    surface.metallic = 1.;
    surface.roughness = 0.045;
    world.entities.push(block);
    // A green light panel behind the camera should appear on the mirror.
    // A moving red panel obstructs it in the scene, but is absent in the bake.
    for (id, z, color) in [(2, 6., Vec3::Y), (3, 4.85, Vec3::X)] {
        let mut card = Entity::new(id, "Sign", Vec3::new(0., 0.7, z)).with_mesh("cube");
        card.transform.scale = Vec3::new(4., 4., 0.15);
        let s = &mut card.mesh.as_mut().unwrap().surface;
        s.tint = Vec3::ZERO;
        s.emission = color * 9.;
        s.unlit = true;
        if id == 3 {
            card.body = Some(Body { motion: MotionType::Kinematic, ..Default::default() });
        }
        world.entities.push(card);
    }
    world.save(&scene_path)?;
    let mut editor = Editor::new(scene_path.clone(), world, false);
    editor.options.quality = Quality::Balanced;
    editor.selection = Selection::Lighting;
    editor.show_probes = true;
    let mut app = Offscreen::new(editor, [1104, 704])?;
    app.run(3)?;
    app.studio.editor.start_bake()?;
    assert!(app.studio.editor.start_bake().is_err());
    assert_eq!(app.studio.editor.bake_progress().unwrap().1, 9);
    drain(&mut app)?;
    let key = app.studio.editor.scene.illumination.file.clone();
    assert!(!key.is_empty());
    let cache = app.studio.renderer.probes(&key).expect("renderer bound the completed volume");
    assert_eq!(cache.signature, signature(&app.studio.editor.scene));
    assert!(cache.probes.iter().all(|p| p.sh[0][3] > 0.01 && p.sh[0][3] < 1.));
    assert!(cache.probes.iter().any(|p| p.sh[0][0] > 0.));
    let atlas = cache.reflections.as_ref().unwrap().file.clone();
    let center = glam::Vec2::splat(0.5);
    let hit = app.studio.renderer.inspect(center)?;
    assert_eq!(hit.id, 1);
    assert!(hit.radiance.y > 4. && hit.radiance.x < 1., "{:?}", hit.radiance);
    let old = signature(&app.studio.editor.scene);
    app.studio.editor.scene.illumination.reflections[0].gain = 0.;
    app.run(2)?;
    assert_eq!(old, signature(&app.studio.editor.scene));
    assert!(app.studio.renderer.inspect(center)?.radiance.y < hit.radiance.y * 0.7);
    app.studio.editor.scene.illumination.reflections[0].gain = 1.;
    app.studio.editor.scene.illumination.reflections[0].half_size = Vec3::splat(4.5);
    assert_eq!(old, signature(&app.studio.editor.scene));
    app.studio.editor.save()?;
    let package = root.join("test.dlpak");
    project::pack(&scene_path, &package)?;
    let open = project::unpack(&package)?;
    let scene = Scene::load(&open.path)?;
    let reopened = Volume::load(project::root_of(&open.path), &scene.illumination.file)?;
    assert_eq!(reopened.signature, signature(&scene));
    let asset = project::root_of(&open.path).join(&atlas);
    assert_eq!(std::fs::read(&asset)?, std::fs::read(root.join(&atlas))?);
    std::fs::write(&asset, b"short")?;
    assert!(Volume::load(project::root_of(&open.path), &scene.illumination.file).is_err());
    app.studio.editor.scene.illumination.file.clear();
    app.studio.editor.start_bake()?;
    app.studio.editor.cancel_bake();
    drain(&mut app)?;
    assert!(app.studio.editor.scene.illumination.file.is_empty());
    app.studio.editor.start_bake()?;
    app.studio.editor.scene.environment.sun_altitude += 1.;
    drain(&mut app)?;
    assert!(app.studio.editor.scene.illumination.file.is_empty());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn nearby_emissive_surface_returns_light_to_diffuse_ground() -> Result<()> {
    use dreamlight::render::{Gpu, Options, Renderer};
    let root = tempfile::tempdir()?;
    let mut scene = Scene { terrain: None, ..Default::default() };
    scene.camera.position = Vec3::new(0., 1.25, 1.65);
    scene.camera.aim(Vec3::new(0., 0., -0.29));
    scene.environment.sun_strength = 0.;
    scene.environment.sky_light = 0.;
    scene.environment.water = false;
    scene.environment.fog_density = 0.;
    scene.post.temporal = false;
    scene.post.contact_light = ContactLight { enabled: true, radius: 0.97, thickness: 0.28, strength: 1. };
    let mut floor = Entity::new(1, "Floor", Vec3::new(0., -0.1, 0.)).with_mesh("cube");
    floor.transform.scale = Vec3::new(6., 0.2, 6.);
    floor.mesh.as_mut().unwrap().surface.roughness = 1.;
    let mut panel = Entity::new(2, "Luminous panel", Vec3::new(0., 0.62, -0.58)).with_mesh("cube");
    panel.transform.scale = Vec3::new(2.8, 1.24, 0.16);
    panel.mesh.as_mut().unwrap().surface.emission = Vec3::X * 2.;
    scene.entities.extend([floor, panel]);
    let options = Options { quality: Quality::High, ..Default::default() };
    let mut renderer =
        Renderer::new(Gpu::headless()?, root.path(), [512, 320], options.quality, &scene.environment.sky)?;
    let mut sample = |scene: &Scene| -> Result<Vec3> {
        renderer.render(scene, &scene.camera, &options)?;
        let hit = renderer.inspect(glam::Vec2::splat(0.5))?;
        assert_eq!(hit.id, 1);
        Ok(hit.radiance)
    };
    let color = sample(&scene)?;
    assert!(color.x > 0.018 && color.y < 0.001 && color.z < 0.001, "{color:?}");
    scene.post.contact_light.strength = 0.;
    assert!(sample(&scene)?.max_element() < 0.001);
    scene.post.contact_light.strength = 1.;
    scene.entities[1].transform.position.z -= 2.;
    assert!(sample(&scene)?.max_element() < 0.001);
    Ok(())
}
