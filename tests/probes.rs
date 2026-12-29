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
    let block = Entity::new(1, "Wall", Vec3::new(0., 0.7, 0.)).with_mesh("cube");
    world.entities.push(block);
    world.save(&scene_path)?;
    let mut editor = Editor::new(scene_path.clone(), world, false);
    editor.options.quality = Quality::Balanced;
    editor.selection = Selection::Lighting;
    editor.show_probes = true;
    let mut app = Offscreen::new(editor, [1104, 704])?;
    app.run(3)?;
    app.studio.editor.start_bake()?;
    assert!(app.studio.editor.start_bake().is_err());
    assert_eq!(app.studio.editor.bake_progress().unwrap().1, 8);
    drain(&mut app)?;
    let key = app.studio.editor.scene.illumination.file.clone();
    assert!(!key.is_empty());
    let cache = app.studio.renderer.probes(&key).expect("renderer bound the completed volume");
    assert_eq!(cache.signature, signature(&app.studio.editor.scene));
    assert!(cache.probes.iter().all(|p| p.sh[0][3] > 0.01 && p.sh[0][3] < 1.));
    assert!(cache.probes.iter().any(|p| p.sh[0][0] > 0.));
    app.studio.editor.save()?;
    let package = root.join("test.dlpak");
    project::pack(&scene_path, &package)?;
    let open = project::unpack(&package)?;
    let scene = Scene::load(&open.path)?;
    let reopened = Volume::load(project::root_of(&open.path), &scene.illumination.file)?;
    assert_eq!(reopened.signature, signature(&scene));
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
