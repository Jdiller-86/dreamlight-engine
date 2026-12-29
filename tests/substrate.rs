//! Ensure scan choices survive packaging, transitions and live material changes.
use anyhow::Result;
use dreamlight::{
    project,
    render::{Gpu, Options, Renderer},
    scene::*,
};
use glam::{Vec2, Vec3};
use image::{Rgba, RgbaImage};
use std::path::Path;

fn fixture(root: &Path) -> Result<Scene> {
    let fill = |name: &str, pixel: [u8; 4]| -> Result<()> {
        RgbaImage::from_pixel(8, 8, Rgba(pixel)).save(root.join(name))?;
        Ok(())
    };
    std::fs::create_dir_all(root.join("grit"))?;
    fill("earth.png", [215, 44, 31, 255])?;
    fill("slate.png", [23, 18, 220, 255])?;
    fill("grit/diff.png", [85, 95, 90, 255])?;
    fill("grit/normal.png", [205, 163, 220, 255])?;
    fill("grit/arm.png", [255, 48, 0, 255])?;
    let mut scene = Scene {
        terrain: Some(Terrain {
            size: 16.,
            resolution: 128,
            layers: ["earth.png", "earth.png", "earth.png", "slate.png"].map(String::from),
            strokes: vec![Stroke {
                tool: Brush::Paint,
                layer: 0,
                amount: 1.,
                radius: 20.,
                hardness: 0.95,
                ..Default::default()
            }],
            detail: GroundDetail {
                geometry: true,
                grain: 1.,
                micro: GrainScan { material: "grit".into(), size: 0.38, coverage: [1., 0., 0., 0.] },
                banks: BankProjection { strength: 1., slope: 41., layer: 4, scale: 1. },
                ..Default::default()
            },
            ..Default::default()
        }),
        ..Default::default()
    };
    scene.post.temporal = false;
    scene.camera.position = Vec3::new(0., 1., 0.25);
    scene.camera.aim(Vec3::ZERO);
    Ok(scene)
}

#[test]
fn fine_material_is_a_portable_dependency() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut scene = fixture(root)?;
    let path = root.join("exposure.dream");
    let pack = root.join("test.dlpak");
    scene.save(&path)?;
    let files = project::Dependencies::gather(&path)?.files;
    for key in ["earth.png", "slate.png", "grit/diff.png", "grit/normal.png", "grit/arm.png"] {
        assert!(files.contains(key));
    }
    project::pack(&path, &pack)?;
    let game = project::unpack(&pack)?;
    assert_eq!(Scene::load(&game.path)?, scene);
    assert_eq!(files, project::Dependencies::gather(&game.path)?.files);
    scene.terrain.as_mut().unwrap().detail.banks.layer = 5;
    assert!(scene.validate().is_err());
    scene.terrain.as_mut().unwrap().detail.banks.layer = 0;
    scene.terrain.as_mut().unwrap().detail.micro.coverage[0] = -0.1;
    assert!(scene.validate().is_err());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn slope_selects_its_own_scan_and_grain_respects_layer_masks() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut scene = fixture(tmp.path())?;
    let options = Options::default();
    let mut renderer = Renderer::new(Gpu::headless()?, tmp.path(), [320, 320], options.quality, "")?;
    let mut read = |s: &Scene| -> Result<_> {
        renderer.render(s, &s.camera, &options)?;
        Ok((renderer.inspect(Vec2::splat(0.5))?, renderer.stats.textures))
    };
    let (dry, bytes) = read(&scene)?;
    assert!(dry.base.x > 0.25 && dry.base.x > dry.base.z * 20. && !dry.unlit, "{dry:?}");
    scene.terrain.as_mut().unwrap().detail.micro.coverage = [0., 1., 1., 1.];
    let (masked, resident) = read(&scene)?;
    assert_eq!(resident, bytes);
    assert_eq!(masked.world, dry.world);
    assert_eq!(masked.base, dry.base);
    assert!(
        masked.normal.y > 0.99 && dry.normal.y < 0.92 && dry.roughness + 0.2 < masked.roughness,
        "{dry:?} -> {masked:?}"
    );
    scene.terrain.as_mut().unwrap().detail.micro.material.clear();
    let (_, cleared) = read(&scene)?;
    assert_eq!(cleared, bytes);
    scene.terrain.as_mut().unwrap().strokes.push(Stroke {
        amount: 3.,
        radius: 2.,
        center: Vec2::new(0., -1.),
        hardness: 0.,
        ..Default::default()
    });
    scene.camera.position = Vec3::new(0., 1.75, 2.);
    scene.camera.aim(Vec3::Y * 1.5);
    let (bank, _) = read(&scene)?;
    assert!(bank.base.z > 0.25 && bank.base.z > bank.base.x * 20. && !bank.unlit, "{bank:?}");
    scene.terrain.as_mut().unwrap().detail.banks.layer = 0;
    let (inherited, _) = read(&scene)?;
    assert_eq!(inherited.world, bank.world);
    assert!(inherited.base.x > 0.25 && inherited.base.x > inherited.base.z * 20.);
    scene.terrain.as_mut().unwrap().detail.banks.layer = 4;
    renderer.render(&scene, &scene.camera, &Options { view: ViewMode::TerrainLayers, ..options })?;
    let mix = renderer.inspect(Vec2::splat(0.5))?.ground.unwrap();
    assert!(mix.layers.x > 0.99 && mix.rendered.unwrap().w > 0.99);
    assert!(dry.ground.unwrap().rendered.is_none());
    Ok(())
}
