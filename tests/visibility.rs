use anyhow::Result;
use dreamlight::{render::*, scene::*};
use glam::Vec3;
use std::path::Path;

// Repeatedly mix rejected and surviving instances in a single draw. The final
// group is incomplete and several visible pairs share depth and deliberately
// differ in ID, so a nondeterministic compaction order is observable.
#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn foreground_masks_mixed_runs_without_losing_ids_or_using_stale_depth() -> Result<()> {
    let mut scene = Scene::default();
    scene.camera.position = Vec3::ZERO;
    scene.camera.pitch = 0.;
    scene.post.temporal = false;
    scene.environment.wind = 1.1;
    let mut wall = Entity::new(1, "Wall", Vec3::new(0., 0., -4.)).with_mesh("cube");
    wall.transform.scale = Vec3::new(4.4, 5., 0.2);
    scene.entities.push(wall);
    for i in 0..1057 {
        let j = i / 2;
        let x = (j % 31) as f32 * 0.395 - 5.88;
        let y = (j / 31) as f32 * 0.4 - 3.2;
        let mut leaf = Entity::new(2 + i, "Detail", Vec3::new(x, y, -8.)).with_mesh("cube");
        leaf.transform.scale = Vec3::splat(0.28);
        let material = &mut leaf.mesh.as_mut().unwrap().surface;
        material.coverage = Coverage::Cutout;
        material.wind = 0.4;
        scene.entities.push(leaf);
    }
    let gpu = Gpu::headless()?;
    let mut r = Renderer::new(gpu, Path::new("."), [503, 299], Quality::High, "")?;
    r.profile(true);
    for (frame, x) in [0., -7., 1.5, -0.5].into_iter().enumerate() {
        scene.entities[0].transform.position.x = x;
        let view = if frame % 2 == 0 { ViewMode::ObjectId } else { ViewMode::BaseColor };
        let mut opts = Options { occlusion: false, time: frame as f32, view, ..Default::default() };
        if frame == 2 {
            r.resize([523, 323], Quality::High, "")?;
        }
        r.render(&scene, &scene.camera, &opts)?;
        let full = r.capture()?;
        opts.occlusion = true;
        r.render(&scene, &scene.camera, &opts)?;
        let pruned = r.capture()?;
        let err = full.as_raw().iter().zip(pruned.as_raw()).filter(|(a, b)| a != b).count();
        assert_eq!(err, 0, "frame {frame}");
        if let Some(t) = r.read_profile()? {
            if frame == 0 && r.gpu.device.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE) {
                assert!(t.hidden > 480 && t.hidden < 1000, "{}", t.hidden);
                assert!(t.hidden_triangles > 0);
            }
            if frame == 1 {
                assert_eq!(t.hidden, 0);
            }
        }
    }
    Ok(())
}
