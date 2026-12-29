//! Exercise the ordered mask stack, retained water and the renderer together.
use anyhow::Result;
use dreamlight::{ecology, scene::*, terrain::Field};
use glam::{Vec2, Vec3};
use std::path::Path;

fn hollow() -> Terrain {
    let bowl = Biome {
        id: 1,
        domain: Domain::Painted,
        name: "Bowl".into(),
        paint: vec![Dab { center: Vec2::ZERO, radius: 4., hardness: 0.13, amount: 1. }],
        height: -0.56,
        ..Default::default()
    };
    let storm = Biome {
        id: 2,
        input: 1,
        relief: Relief::Pool,
        name: "Shower".into(),
        rainfall: Rainfall { rain_mm: 172., absorption: [0.; 4], ..Default::default() },
        ..Default::default()
    };
    let bank =
        Biome { id: 3, domain: Domain::WaterDepth, name: "Mud".into(), wetness: 0.6, ..Default::default() };
    Terrain { size: 16., resolution: 64, biomes: vec![bowl, storm, bank], ..Default::default() }
}

#[test]
fn rain_inside_a_mask_drives_downstream_materials_and_responds_to_sculpting() -> Result<()> {
    let mut t = hollow();
    let f = Field::load(&t, Path::new("."))?;
    let stats = f.mask(2).unwrap().water.unwrap();
    assert!(stats.stored_m3 > 0.1 && stats.drained_m3 < 0.000001);
    assert!((0.12..0.56).contains(&f.depth(Vec2::ZERO)));
    assert_eq!(f.coverage(3, Vec2::ZERO), 1.);
    assert_eq!(f.sample(Vec2::ZERO).wetness, 0.6);
    assert_eq!(f.depth(Vec2::new(3.8, 0.)), 0.);
    assert_eq!(f.sample(Vec2::new(4.2, 1.)).wetness, 0.);
    t.biomes.push(Biome {
        id: 4,
        domain: Domain::Terrain,
        relief: Relief::Level,
        height: 1.,
        ..Default::default()
    });
    let leveled = Field::load(&t, Path::new("."))?;
    let report = leveled.water.as_ref().unwrap().balance;
    assert!((report.drained_m3 - stats.stored_m3).abs() < 1e-5);
    assert_eq!(report.stored_m3, 0.);
    assert_eq!(leveled.depth(Vec2::ZERO), 0.);
    t.biomes[1].enabled = false;
    let dry = Field::load(&t, Path::new("."))?;
    assert!(dry.water.is_none());
    assert_eq!(dry.coverage(3, Vec2::ZERO), 0.);
    t.biomes[1].rainfall.absorption[1] = -0.1;
    assert!(ecology::validate(&t).is_err());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn standing_water_reaches_both_mesh_paths_and_obeys_foreground_depth() -> Result<()> {
    use dreamlight::render::*;
    let mut renderer = Renderer::new(Gpu::headless()?, Path::new("."), [384, 288], Quality::High, "")?;
    let opts = Options { view: ViewMode::WaterDepth, ..Default::default() };
    for adaptive in [false, true] {
        let mut t = hollow();
        t.detail.geometry = adaptive;
        let mut s = Scene { terrain: Some(t), ..Default::default() };
        s.camera.position = Vec3::new(0., 9.0, 0.11);
        s.camera.aim(Vec3::ZERO);
        renderer.render(&s, &s.camera, &opts)?;
        let frame = renderer.capture()?;
        let blue = |img: &image::RgbaImage, x, y| {
            let v = img.get_pixel(x, y);
            v[2] as i16 - v[0] as i16 > 75
        };
        assert!(blue(&frame, 192, 144), "{adaptive} {:?}", frame.get_pixel(192, 144));
        assert!(!blue(&frame, 15, 120));
        let soil = renderer.inspect(Vec2::splat(0.5))?.ground.unwrap();
        assert!(soil.water_depth > 0.1);
        renderer.render(&s, &s.camera, &Options::default())?;
        let wet = renderer.capture()?;
        let mut box_entity = Entity::new(1, "Shore", Vec3::new(0., 0.1, 0.)).with_mesh("cube");
        box_entity.transform.scale = Vec3::splat(0.94);
        s.entities.push(box_entity);
        renderer.render(&s, &s.camera, &opts)?;
        let blocked = renderer.capture()?;
        assert!(!blue(&blocked, 192, 144));
        assert!(blue(&blocked, 224, 144));
        s.entities.clear();
        s.terrain.as_mut().unwrap().biomes[1].enabled = false;
        renderer.render(&s, &s.camera, &opts)?;
        let dry = renderer.capture()?;
        assert!(!blue(&dry, 192, 144));
        renderer.render(&s, &s.camera, &Options::default())?;
        let unlit = renderer.capture()?;
        assert_ne!(wet.get_pixel(192, 144), unlit.get_pixel(192, 144));
    }
    Ok(())
}

#[test]
fn scrubbed_contacts_keep_impressions_and_expire_ripples() {
    let seq = Sequence {
        duration: 5.,
        contacts: vec![ContactEvent { time: 1., marks: vec![Imprint::default()], ..Default::default() }],
        ..Default::default()
    };
    let mut marks = vec![];
    let mut taps = vec![];
    for (time, expected, active) in [(0., 0, 0), (1.25, 1, 1), (3., 1, 0), (1.25, 1, 1), (0.8, 0, 0)] {
        seq.seek_surface(time, 0, &mut marks, &mut taps);
        assert_eq!((marks.len(), taps.len()), (expected, active));
        if active > 0 {
            assert_eq!(taps[0].time, 1.);
        }
    }
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn the_water_shader_responds_to_recent_contacts_inside_the_basin_only() -> Result<()> {
    use dreamlight::render::*;
    let mut renderer = Renderer::new(Gpu::headless()?, Path::new("."), [384, 288], Quality::High, "")?;
    let mut scene = Scene { terrain: Some(hollow()), ..Default::default() };
    scene.camera.position = Vec3::new(0., 1.15, 3.15);
    scene.camera.aim(Vec3::new(0., -0.18, 0.));
    scene.post.temporal = false;
    let mut capture = |s: &Scene| -> Result<image::RgbaImage> {
        renderer.render(s, &s.camera, &Options { time: 3., ..Default::default() })?;
        renderer.capture()
    };
    let quiet = capture(&scene)?;
    let tap = Touch::new(&Imprint::default(), 2.71);
    scene.touches.push(Touch { time: 0., ..tap });
    assert_eq!(capture(&scene)?, quiet);
    scene.touches[0] = Touch { center: Vec2::new(6., 0.), ..tap };
    assert_eq!(capture(&scene)?, quiet);
    scene.touches[0] = tap;
    let disturbed = capture(&scene)?;
    let count = quiet.pixels().zip(disturbed.pixels()).filter(|(a, b)| a != b).count();
    assert!((120..16000).contains(&count), "{count} pixels");
    assert_eq!(capture(&scene)?, disturbed);
    Ok(())
}
