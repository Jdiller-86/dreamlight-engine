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
