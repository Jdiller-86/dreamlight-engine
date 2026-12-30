use anyhow::Result;
use dreamlight::{render::*, scene::*};
use glam::Vec3;
use std::path::Path;

fn fog_test() -> Scene {
    Scene {
        camera: Camera { position: Vec3::ZERO, pitch: 0., ..Default::default() },
        environment: Environment {
            air: Air { enabled: true, range: 12., ..Default::default() },
            sun_strength: 0.,
            sky_light: 0.,
            fog_color: Vec3::ONE,
            fog_density: 0.,
            fog_start: 0.,
            fog_falloff: 0.,
            ..Default::default()
        },
        ..Default::default()
    }
}
#[test]
fn fog_defaults_roundtrip_and_bounds() -> Result<()> {
    let s = Scene::default();
    let bytes = s.encode()?;
    let text = String::from_utf8(bytes)?;
    assert!(!text.contains("\"mist\"") && !text.contains("\"air\""));
    let mut s = fog_test();
    let mut e = Entity::new(1, "Volume", -Vec3::Z * 3.);
    e.mist = Some(Mist::default());
    s.entities.push(e);
    assert_eq!(Scene::decode(&s.encode()?)?, s);
    s.environment.air.scale = 0.;
    assert!(s.validate().is_err());
    s.environment.air.scale = 4.;
    s.entities[0].mist.as_mut().unwrap().density = -1.;
    assert!(s.validate().is_err());
    Ok(())
}

fn center(r: &mut Renderer, s: &Scene) -> Result<[u8; 4]> {
    r.render(s, &s.camera, &Options { view: ViewMode::Scattering, ..Default::default() })?;
    let im = r.capture()?;
    Ok(im.get_pixel(im.width() / 2, im.height() / 2).0)
}
#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn optical_depth_matches_a_homogeneous_column_and_opaque_depth() -> Result<()> {
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [337, 201], Quality::High, "")?;
    let mut s = fog_test();
    assert!(center(&mut r, &s)?[0] <= 1);
    s.environment.fog_density = 0.1;
    // For constant source radiance L and extinction sigma, the visible air
    // contributes L*(1-exp(-sigma*d)). Scattering view maps that to display.
    let display = |d: f32| {
        let light = 0.22 * (1. - (-d * 0.1).exp());
        ((1. - (-3. * light).exp()).sqrt() * 255.).round() as i32
    };
    for d in [12., 6., 2., 0.75] {
        s.entities.clear();
        if d < 12. {
            let mut e = Entity::new(1, "Blocker", -Vec3::Z * (d + 0.5)).with_mesh("cube");
            e.transform.scale = Vec3::new(10., 10., 1.);
            s.entities.push(e);
        }
        let actual = center(&mut r, &s)?[0];
        assert!((actual as i32 - display(d)).abs() <= 3, "{d} m: {actual} vs {}", display(d));
    }
    Ok(())
}
#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn shaped_volumes_follow_hierarchy_clear_and_scatter_point_light() -> Result<()> {
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [337, 201], Quality::High, "")?;
    let mut s = fog_test();
    s.environment.air.enabled = false;
    let parent = Entity::new(1, "Cloud bank", Vec3::new(0., 0., -4.));
    let mut cloud = Entity::new(2, "Mist", Vec3::ZERO);
    cloud.parent = 1;
    cloud.transform.scale = Vec3::new(3., 3., 4.);
    cloud.mist = Some(Mist { density: 0.42, tint: Vec3::X, detail: 0., ..Default::default() });
    let mut clearing = Entity::new(3, "Clearing", Vec3::ZERO);
    clearing.parent = 1;
    clearing.transform.scale = Vec3::splat(7.);
    clearing.mist =
        Some(Mist { shape: FogShape::Box, clear: 1., detail: 0., feather: 0.1, ..Default::default() });
    s.entities = vec![parent, cloud, clearing];
    assert!(center(&mut r, &s)?[0] <= 1);
    s.entities.swap(1, 2);
    assert!(center(&mut r, &s)?[0] <= 1);
    s.get_mut(3).unwrap().visible = false;
    let tint = center(&mut r, &s)?;
    assert!(tint[0] > 120 && tint[1] < 2 && tint[2] < 2, "{tint:?}");
    s.get_mut(1).unwrap().transform.position.x = 3.;
    assert!(center(&mut r, &s)?[0] <= 1);
    s.get_mut(1).unwrap().transform.position.x = 0.;
    s.environment.fog_color = Vec3::ZERO;
    let mut bulb = Entity::new(4, "Lamp", Vec3::new(0., 0.4, -4.));
    bulb.light = Some(Light::default());
    s.entities.push(bulb);
    assert!(center(&mut r, &s)?[0] > 110);
    s.environment.air.lights = 0.;
    assert!(center(&mut r, &s)?[0] <= 1);
    assert_eq!(r.stats.mist, 1);
    assert!(r.stats.voxel_bytes > 0);
    s.get_mut(1).unwrap().active = false;
    assert!(center(&mut r, &s)?[0] <= 1);
    assert_eq!(r.stats.voxel_bytes, 0);
    s.get_mut(1).unwrap().active = true;
    s.environment.air.lights = 1.;
    assert!(center(&mut r, &s)?[0] > 110);
    Ok(())
}

#[test]
#[ignore = "renders a full temporal cycle in the Canopy project on a GPU"]
fn sunlight_stays_still_between_the_trees_after_departure() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let mut scene = Scene::load(&root.join("Canopy.dream"))?;
    let shot = scene.sequences.iter().find(|s| s.name == "Departure").unwrap();
    shot.apply(shot.duration, &mut scene.camera, &mut scene.entities);
    scene.camera.lens = None;
    scene.post.aperture = 0.;
    scene.environment.wind = 0.;
    let opts = Options { quality: Quality::High, time: shot.duration, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, root, [1280, 684], opts.quality, &scene.environment.sky)?;
    for _ in 0..20 {
        r.render(&scene, &scene.camera, &opts)?;
    }
    // The mean over the entire beam barely changed even when individual
    // cells flashed. Track peak-to-peak luminance in small patches instead.
    let mut ranges = [(255_f32, 0_f32); 28 * 19];
    for _ in 0..20 {
        r.render(&scene, &scene.camera, &opts)?;
        let image = r.capture()?;
        for (i, (min, max)) in ranges.iter_mut().enumerate() {
            let x = 273 + i as u32 % 28 * 6;
            let y = 77 + i as u32 / 28 * 6;
            let mut sum = 0.;
            for row in y..y + 6 {
                for col in x..x + 6 {
                    let [r, g, b, _] = image.get_pixel(col, row).0;
                    sum += 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
                }
            }
            *min = min.min(sum / 36.);
            *max = max.max(sum / 36.);
        }
    }
    let mut brightness = ranges.map(|(a, b)| (a + b) * 0.5);
    brightness.sort_by(f32::total_cmp);
    let n = ranges.len();
    assert!(brightness[9 * n / 10] - brightness[n / 10] > 15., "missing light / shadow contrast");
    let mut swing = ranges.map(|(a, b)| b - a);
    swing.sort_by(f32::total_cmp);
    assert!(
        swing[n / 2] < 2. && swing[9 * n / 10] < 6.,
        "beam variation {:?}",
        [swing[n / 2], swing[9 * n / 10]]
    );
    Ok(())
}
