use anyhow::Result;
use dreamlight::{ecology, scene::*, terrain::Field};
use glam::{Vec2, Vec3};
use std::path::Path;

fn basin() -> Terrain {
    Terrain {
        size: 16.,
        resolution: 64,
        biomes: vec![
            Biome {
                id: 1,
                name: "Mound".into(),
                domain: Domain::Painted,
                paint: vec![Dab { center: Vec2::ZERO, radius: 6., amount: 1., hardness: 0.1 }],
                height: 1.83,
                material: Some(1),
                ..Default::default()
            },
            Biome {
                id: 2,
                name: "Rain".into(),
                domain: Domain::Corridor,
                band: Vec2::new(0., 1.45),
                feather: 0.4,
                points: vec![Vec2::new(-6., 0.), Vec2::new(6., 0.)],
                relief: Relief::Erode,
                erosion: Erosion { cycles: 20, ..Default::default() },
                ..Default::default()
            },
            Biome {
                id: 3,
                name: "Gravel".into(),
                domain: Domain::Scour,
                material: Some(3),
                sediment: Vec2::new(0., 0.012),
                ..Default::default()
            },
            Biome {
                id: 4,
                name: "Silt".into(),
                domain: Domain::Deposits,
                material: Some(2),
                sediment: Vec2::new(0., 0.012),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}
#[test]
fn sediment_is_conserved_inside_the_mask_and_moves_downhill() -> Result<()> {
    let mut t = basin();
    let load = |t: &Terrain| Field::load(t, Path::new("."));
    let f = load(&t)?;
    let again = load(&t)?;
    let stats = f.mask(2).unwrap().transport.unwrap();
    assert!(stats.removed_m3 > 0.1);
    assert!((stats.removed_m3 - stats.deposited_m3).abs() < 0.00001, "{stats:?}");
    assert!(stats.cut_m <= t.biomes[1].erosion.depth + 0.000001);
    let mut gain = 0.;
    t.biomes[1].enabled = false;
    let original = load(&t)?;
    for (i, s) in f.cells.iter().enumerate() {
        assert_eq!(s.sediment, again.cells[i].sediment);
        let height = original.cells[i].height;
        assert!((s.height - height - s.sediment).abs() < 1e-6);
        gain += s.sediment * height;
        let allowed = f.mask(2).unwrap().data[i];
        if allowed == 0. {
            assert_eq!(s.sediment, 0.);
        }
        assert!(s.sediment >= -allowed * t.biomes[1].erosion.depth - 1e-6);
        assert!(s.sediment <= allowed * t.biomes[1].erosion.fill + 1e-6);
        let cut = f.mask(3).unwrap().data[i];
        let fill = f.mask(4).unwrap().data[i];
        assert_eq!(cut * fill, 0.);
        if fill > 0.995 {
            assert!(s.weights.z > 0.99);
        }
        if cut > 0.995 {
            assert!(s.weights.w > 0.99);
        }
    }
    assert!(gain < 0., "Debris should lose gravitational potential");
    assert!(f.mask(3).unwrap().mean > 0. && f.mask(4).unwrap().mean > 0.);
    assert_eq!(original.mask(4).unwrap().mean, 0.);
    Ok(())
}
#[test]
fn dry_armored_and_flat_ground_stays_still_and_settings_roundtrip() -> Result<()> {
    let world = Scene { terrain: Some(basin()), ..Default::default() };
    assert_eq!(Scene::decode(&world.encode()?)?, world);
    for case in 0..4 {
        let mut t = basin();
        match case {
            0 => t.biomes[1].erosion.hardness = [1.; 4],
            1 => t.biomes[1].erosion.rain_mm = 0.,
            2 => t.biomes[1].erosion.fill = 0.,
            _ => t.biomes[0].enabled = false,
        }
        let f = Field::load(&t, Path::new("."))?;
        assert!(f.cells.iter().all(|c| c.sediment.abs() < 1e-7));
    }
    let mut invalid = basin();
    invalid.biomes[1].erosion.cycles = 0;
    assert!(ecology::validate(&invalid).is_err());
    invalid.biomes[1].erosion.cycles = 1;
    invalid.biomes[1].erosion.hardness[2] = 1.1;
    assert!(ecology::validate(&invalid).is_err());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn sediment_preview_and_pixel_sampler_agree_in_both_terrain_paths() -> Result<()> {
    use dreamlight::render::*;
    let root = Path::new(".");
    let mut renderer = Renderer::new(Gpu::headless()?, root, [384, 288], Quality::High, "")?;
    for adaptive in [true, false] {
        let mut t = basin();
        t.detail.geometry = adaptive;
        let mut s = Scene { terrain: Some(t), ..Default::default() };
        s.camera.position = Vec3::new(0., 10., 0.05);
        s.camera.aim(Vec3::ZERO);
        renderer.render(&s, &s.camera, &Options { view: ViewMode::Sediment, ..Default::default() })?;
        let f = renderer.resources.field.as_ref().unwrap();
        let (mut lo, mut hi) = (0., 0.);
        for i in 1..32 {
            let sample = renderer.inspect(Vec2::new(i as f32 / 32., 0.5))?;
            let Some(soil) = sample.ground else { continue };
            use glam::Vec3Swizzles;
            let point = sample.world.unwrap().xz();
            assert!((soil.sediment - f.sample(point).sediment).abs() < 1e-6);
            lo = f32::min(lo, soil.sediment);
            hi = f32::max(hi, soil.sediment);
        }
        assert!(lo < -0.004 && hi > 0.004, "{adaptive}: {lo} {hi}");
    }
    Ok(())
}
