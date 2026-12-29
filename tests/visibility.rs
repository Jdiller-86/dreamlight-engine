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

// An opaque plane is coplanar with the flat ground. Depth ties must
// pick the same owner in both paths, including with the GPU depth pyramid.
#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn terrain_prepass_preserves_contacts_and_exact_depth_ties() -> Result<()> {
    let mut scene = Scene {
        terrain: Some(Terrain {
            resolution: 64,
            size: 16.,
            tint: Vec3::new(0.12, 0.5, 0.12),
            ..Default::default()
        }),
        ..Default::default()
    };
    scene.camera.position = Vec3::new(0., 4.5, 3.);
    scene.camera.aim(Vec3::ZERO);
    scene.post.temporal = false;
    scene.environment.wind = 0.;
    let mut flat = Entity::new(1, "Sheet", Vec3::ZERO).with_mesh("plane");
    flat.transform.scale = Vec3::splat(4.);
    flat.mesh.as_mut().unwrap().surface.tint = Vec3::new(1., 0.1, 0.1);
    scene.entities.push(flat);
    let mut tufts = Entity::new(2, "Ground cover", Vec3::ZERO).with_mesh("cube");
    tufts.mesh.as_mut().unwrap().surface.coverage = Coverage::Cutout;
    tufts.scatter =
        Some(Scatter { count: 981, radius: 2.1, scale: glam::Vec2::splat(0.075), ..Default::default() });
    scene.entities.push(tufts);
    let mut renderer = Renderer::new(Gpu::headless()?, Path::new("."), [601, 361], Quality::High, "")?;
    renderer.geometry_costs = Some(Vec::new());
    for adaptive in [false, true] {
        let terrain = scene.terrain.as_mut().unwrap();
        terrain.detail.geometry = adaptive;
        if adaptive {
            terrain.detail.grain = 0.75;
            terrain.detail.clods = [0.01; 4];
            scene.entities[1].scatter.as_mut().unwrap().contact = Contact::Drape;
            renderer.resize([575, 375], Quality::High, "")?;
        }
        for view in [ViewMode::ObjectId, ViewMode::BaseColor, ViewMode::Normals, ViewMode::Lit] {
            let mut opt = Options { view, terrain_prepass: false, ..Default::default() };
            renderer.render(&scene, &scene.camera, &opt)?;
            let before = renderer.capture()?;
            let total = renderer.stats.triangles;
            assert_eq!(renderer.stats.terrain_prepass_triangles, 0);
            for hzb in [false, true] {
                opt.occlusion = hzb;
                opt.terrain_prepass = true;
                renderer.render(&scene, &scene.camera, &opt)?;
                let after = renderer.capture()?;
                let cost = renderer.stats.terrain_prepass_triangles;
                assert!(cost > 0 && renderer.stats.triangles == total + cost);
                assert_eq!(
                    renderer.geometry_costs.as_ref().unwrap().iter().map(|m| m.triangles()).sum::<u64>(),
                    total + cost
                );
                let changed = before.pixels().zip(after.pixels()).filter(|(a, b)| a != b).count();
                assert_eq!(changed, 0, "{view:?} adaptive={adaptive} HZB={hzb}");
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a GPU"]
fn dense_canopy_clusters_preserve_visibility_and_object_totals() -> Result<()> {
    let path = Path::new("projects/Stillwater");
    let mut s = Scene::load(&path.join("Canopy.dream"))?;
    s.post.temporal = false;
    s.environment.wind = 1.25;
    let mut r = Renderer::new(Gpu::headless()?, path, [808, 443], Quality::High, &s.environment.sky)?;
    r.geometry_costs = Some(Vec::new());
    let mut saved = 0;
    for (k, (yaw, pitch)) in [(0., 11.), (53., 24.), (-80., -6.), (177., -27.)].into_iter().enumerate() {
        let cam = Camera { yaw, pitch, roll: k as f32 * 7., ..s.camera.clone() };
        for view in [ViewMode::ObjectId, ViewMode::Shadows, ViewMode::Lit] {
            let mut opt = Options { time: k as f32 * 0.1, view, spatial_cutouts: false, ..Default::default() };
            r.invalidate_shadows();
            r.render(&s, &cam, &opt)?;
            let baseline = r.stats.triangles + r.stats.shadow_triangles;
            let full = r.capture()?;
            r.invalidate_shadows();
            opt.spatial_cutouts = true;
            r.render(&s, &cam, &opt)?;
            let reduced = r.capture()?;
            let rows = r.geometry_costs.as_ref().unwrap();
            assert_eq!(rows.iter().map(GeometryCost::triangles).sum::<u64>(), r.stats.triangles);
            assert_eq!(rows.iter().map(GeometryCost::casters).sum::<u64>(), r.stats.shadow_triangles);
            assert_eq!(r.stats.triangles + r.stats.shadow_triangles + r.stats.sector_triangles, baseline);
            saved += r.stats.sector_triangles;
            let different = full.pixels().zip(reduced.pixels()).filter(|(a, b)| a != b).count();
            let maximum =
                full.as_raw().iter().zip(reduced.as_raw()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            eprintln!(
                "{view:?} yaw {yaw}    {different} pixels   peak {maximum}   {} rejected",
                r.stats.sector_triangles
            );
            assert!(different == 0);
        }
    }
    assert!(saved > 100_000);
    Ok(())
}
