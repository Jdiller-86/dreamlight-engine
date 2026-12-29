//! Physical contact, editable soil profiles and GPU page residency.
use anyhow::Result;
use dreamlight::{
    physics::STEP,
    project,
    render::{Gpu, Options, Renderer},
    runtime::{Game, Input},
    scene::*,
};
use glam::{Vec2, Vec3};
use std::path::Path;

fn flat() -> Scene {
    let mut s = Scene {
        terrain: Some(Terrain {
            detail: GroundDetail { geometry: true, ..Default::default() },
            resolution: 128,
            size: 32.,
            ..Default::default()
        }),
        ..Default::default()
    };
    s.spawn.position = Vec3::new(0., s.player.eye_height + 0.01, 5.);
    s.soil.footsteps = true;
    for layer in &mut s.soil.layers {
        layer.clips = vec!["first.wav".into(), "second.wav".into()];
    }
    s.post.temporal = false;
    s
}
fn walk(g: &mut Game, count: usize) {
    for _ in 0..count {
        assert_eq!(g.advance(STEP, Input { movement: Vec3::Z, ..Default::default() }), 1);
    }
}

#[test]
fn contact_and_foley_use_grounded_displacement() -> Result<()> {
    let scene = flat();
    let mut g = Game::start(&scene, Path::new("."), None)?;
    walk(&mut g, 143);
    let m = &g.scene.impressions;
    assert!(m.len() >= 6);
    assert_eq!(g.sounds.len(), m.len());
    assert!(scene.impressions.is_empty());
    assert_eq!(scene.terrain, g.scene.terrain);
    assert_eq!(g.scene, Scene::decode(&g.scene.encode()?)?);
    for (i, step) in m.iter().enumerate() {
        let left = i % 2 == 0;
        assert_eq!(step.kind, if left { Print::Left } else { Print::Right });
        assert_eq!(step.center.x < 0., left);
        assert_eq!(step.length, scene.soil.length);
        let sound = &g.sounds[i].sound.clip;
        assert!(sound == "first.wav" || sound == "second.wav");
        if i > 0 {
            assert_ne!(sound, &g.sounds[i - 1].sound.clip);
            assert!(step.center.y < m[i - 1].center.y - 0.5);
        }
    }
    let before = m.len();
    g.advance(STEP, Input { jump: true, ..Default::default() });
    walk(&mut g, 18);
    assert!(!g.grounded);
    assert_eq!(before, g.scene.impressions.len(), "Airborne stride left a mark");
    for _ in 0..75 {
        g.advance(STEP, Input::default());
    }
    assert!(g.grounded);
    assert_eq!(before + 2, g.scene.impressions.len(), "Land on both feet");
    assert!(g.scene.impressions[before].pressure > 1.4);
    g.advance(STEP, Input { toggle_flight: true, ..Default::default() });
    walk(&mut g, 42);
    assert_eq!(before + 2, g.scene.impressions.len(), "Flying left a mark");
    Ok(())
}

#[test]
fn walking_on_a_boardwalk_does_not_mark_the_underlying_soil() -> Result<()> {
    let mut scene = flat();
    let mut deck = Entity::new(1, "Walkway", Vec3::new(0., 0.10, 0.));
    deck.body = Some(Body { extents: Vec3::new(1.5, 0.10, 14.), ..Default::default() });
    scene.entities.push(deck);
    scene.spawn.position.y += 0.20;
    let mut g = Game::start(&scene, Path::new("."), None)?;
    walk(&mut g, 130);
    assert!(g.grounded && g.camera.position.z < 0.);
    assert!(g.scene.impressions.is_empty());
    assert!(g.sounds.len() > 4 && g.sounds.iter().all(|cue| cue.sound.clip == "step"));
    Ok(())
}

#[test]
fn track_audio_and_authored_stamps_survive_cooking() -> Result<()> {
    let folder = tempfile::tempdir()?;
    let scene_path = folder.path().join("Clip.dream");
    let archive = folder.path().join("Clip.dlpak");
    let mut scene = flat();
    scene.impressions.push(Imprint { kind: Print::Paw, ..Default::default() });
    scene.save(&scene_path)?;
    assert!(project::pack(&scene_path, &archive).is_err());
    for (src, dst) in [("loam_2", "first"), ("duff_1", "second")] {
        std::fs::copy(
            format!("projects/Stillwater/assets/sounds/tracks/{src}.wav"),
            folder.path().join(format!("{dst}.wav")),
        )?;
    }
    project::pack(&scene_path, &archive)?;
    let loaded = project::unpack(&archive)?;
    assert_eq!(Scene::load(&loaded.path)?, scene);
    for key in &scene.soil.layers[0].clips {
        let clip =
            kira::sound::static_sound::StaticSoundData::from_file(loaded.path.parent().unwrap().join(key))?;
        assert!(clip.frames.len() > 8000);
    }
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn resident_pages_displace_geometry_and_restore_it_on_erase() -> Result<()> {
    let mut scene = flat();
    scene.camera.position = Vec3::new(0., 1., 0.1);
    scene.camera.aim(Vec3::ZERO);
    let options = Options::default();
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [512, 512], options.quality, "")?;
    let sample = |r: &mut Renderer, s: &Scene| -> Result<_> {
        r.render(s, &s.camera, &options)?;
        r.inspect(Vec2::splat(0.5))
    };
    let pristine = sample(&mut r, &scene)?;
    let rev = r.resources.terrain_revision;
    assert_eq!(r.stats.soil_pages, 0);
    let stamp = Imprint { center: Vec2::new(0., 0.075), length: 0.33, pressure: 1.4, ..Default::default() };
    scene.impressions.push(stamp);
    let marked = sample(&mut r, &scene)?;
    assert_eq!(r.stats.soil_pages, 4);
    assert_eq!(r.stats.soil_uploads, 4);
    assert!(marked.base.length() < pristine.base.length() * 0.91, "{marked:#?}");
    assert!(marked.world.unwrap().y < pristine.world.unwrap().y - 0.006, "{marked:#?}");
    let pixel = marked.world.unwrap();
    let probe = r.ground_samples(&[Vec2::new(pixel.x, pixel.z)])?[0];
    assert!((pixel.y - probe.height).abs() < 0.0001 && probe.pressure > 0., "{pixel:?} vs {probe:?}");
    assert!(r.ground_samples(&[Vec2::splat(f32::NAN)]).is_err());
    let camera = scene.camera.clone();
    scene.camera.position += Vec3::X * 1.52;
    sample(&mut r, &scene)?;
    assert_eq!(r.stats.soil_uploads, 0);
    scene.camera.position += Vec3::Z * 12.;
    sample(&mut r, &scene)?;
    assert_eq!(r.stats.soil_pages, 0);
    scene.camera = camera;
    let back = sample(&mut r, &scene)?;
    assert_eq!(back.base, marked.base);
    assert_eq!(back.world, marked.world);
    for layer in &mut scene.soil.layers {
        layer.sink *= 0.25;
    }
    let hard = sample(&mut r, &scene)?;
    assert_eq!(r.stats.soil_uploads, 4);
    assert!(hard.world.unwrap().y > marked.world.unwrap().y + 0.004);
    scene.impressions.clear();
    let healed = sample(&mut r, &scene)?;
    assert_eq!(healed.base, pristine.base);
    assert_eq!(healed.world, pristine.world);
    assert_eq!(rev, r.resources.terrain_revision, "Track edits recooked the landscape");
    Ok(())
}

#[test]
fn autofocus_follows_the_near_trail_and_restores_far_focus() -> Result<()> {
    let mut scene = flat();
    scene.spawn.lens = Some(Lens { focus: 8., aperture: 0.52 });
    scene.player.autofocus = 12.;
    let mut g = Game::start(&scene, Path::new("."), None)?;
    g.camera.pitch = -77.;
    let focus = |g: &Game| g.camera.lens.as_ref().unwrap().focus;
    g.advance(STEP, Input::default());
    assert!(focus(&g) < 8. && focus(&g) > 2.1);
    for _ in 0..48 {
        g.advance(STEP, Input::default());
    }
    assert!((focus(&g) - 1.71).abs() < 0.07);
    g.camera.pitch = 11.;
    for _ in 0..56 {
        g.advance(STEP, Input::default());
    }
    assert!((focus(&g) - 8.).abs() < 0.01);
    g.camera.pitch = -77.;
    g.scene.player.autofocus = 0.;
    let manual = g.camera.lens.clone();
    g.advance(STEP, Input::default());
    assert_eq!(manual, g.camera.lens);
    Ok(())
}

#[test]
fn walk_take_survives_seeking_retiming_and_replay() -> Result<()> {
    let mut scene = flat();
    scene.impressions.push(Imprint { kind: Print::Paw, ..Default::default() });
    let mut g = Game::start(&scene, Path::new("."), None)?;
    g.start_walk_take();
    for _ in 0..57 {
        g.advance(STEP * 2., Input { movement: Vec3::Z, ..Default::default() });
    }
    let mut take = g.finish_walk_take("Measured stride").unwrap();
    assert!(g.walk_take_time().is_none());
    assert!(!take.contacts.is_empty());
    let total = take.contacts.len();
    assert_eq!(g.sounds.len(), total);
    assert_eq!(g.scene.impressions.len(), total + 1);
    let first = &take.contacts[0];
    assert_eq!(first.sound.as_ref().unwrap(), &g.sounds[0].sound);
    assert_eq!(take.cues(&scene, 0., first.time).len(), 0);
    assert_eq!(take.cues(&scene, first.time, first.time + STEP)[0].position, first.position);
    let mut playback = scene.impressions.clone();
    take.seek_contacts(take.duration, 1, &mut playback);
    assert_eq!(playback, g.scene.impressions);
    take.seek_contacts(first.time - 0.001, 1, &mut playback);
    assert_eq!(playback, scene.impressions);
    take.seek_contacts(first.time, 1, &mut playback);
    assert_eq!(playback.len(), 2);
    take.seek_contacts(0., 1, &mut playback);
    assert_eq!(playback.len(), 1);
    take.autoplay = true;
    take.contacts[0].time += 0.032;
    take.contacts[0].marks[0].pressure = 2.;
    scene.sequences.push(take);
    let recorded = Scene::decode(&scene.encode()?)?;
    let mut view = Game::start(&recorded, Path::new("."), None)?;
    for _ in 0..118 {
        view.advance(STEP, Input::default());
    }
    assert_eq!(view.sounds.len(), total);
    assert_eq!(view.scene.impressions.len(), 1 + total);
    assert_eq!(view.scene.impressions[1].pressure, 2.);
    assert_eq!(recorded.impressions.len(), 1);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn terrain_coating_respects_height_preserves_picking_and_accounts_for_all_draws() -> Result<()> {
    let mut scene = flat();
    let terrain = scene.terrain.as_mut().unwrap();
    terrain.relief = 0.;
    terrain.tint = Vec3::new(1., 0.15, 0.03);
    scene.camera.position = Vec3::new(0., 1.6, 1.85);
    scene.camera.aim(Vec3::new(0., 0.05, 0.));
    let mut stone = Entity::new(73, "Slate", Vec3::ZERO);
    stone.transform.scale = Vec3::new(0.7, 0.10, 0.7);
    stone.mesh = Some(Mesh {
        surface: Surface { tint: Vec3::new(0.005, 0.9, 0.93), ..Default::default() },
        ..Default::default()
    });
    scene.entities.push(stone);
    let options = Options::default();
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [448, 448], options.quality, "")?;
    r.geometry_costs = Some(Vec::new());
    let sample = |r: &mut Renderer, s: &Scene| -> Result<_> {
        r.render(s, &s.camera, &options)?;
        let details = r.geometry_costs.as_ref().unwrap();
        assert_eq!(details.iter().map(|e| e.triangles()).sum::<u64>(), r.stats.triangles);
        assert_eq!(details.iter().map(|e| e.casters()).sum::<u64>(), r.stats.shadow_triangles);
        assert_eq!(details.iter().find(|e| e.id == 73).unwrap().instances, 1);
        assert_eq!(r.pick(Vec2::splat(0.5))?, 73);
        r.inspect(Vec2::splat(0.5))
    };
    let before = sample(&mut r, &scene)?;
    scene.get_mut(73).unwrap().mesh.as_mut().unwrap().surface.ground_blend = 0.6;
    let coated = sample(&mut r, &scene)?;
    assert_eq!(before.world, coated.world);
    assert!(
        coated.base.x > before.base.x + 0.018 && coated.base.z < before.base.z * 0.5,
        "{:?} -> {:?}",
        before.base,
        coated.base
    );
    scene.get_mut(73).unwrap().transform.position.y = 0.9;
    scene.camera.position.y += 0.9;
    let clear = sample(&mut r, &scene)?;
    assert_eq!(clear.base, before.base);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn cached_shadows_follow_camera_turns_and_lens_changes() -> Result<()> {
    let mut world = flat();
    world.environment.wind = 0.;
    world.environment.sun_azimuth = 75.;
    world.environment.sun_altitude = 39.;
    world.environment.shadow_distance = 36.;
    world.camera.position = Vec3::new(0., 2.4, 0.);
    world.camera.pitch = -17.;
    world.camera.fov = 45.;
    for i in 0..20 {
        let (x, z) = (i as f32 * std::f32::consts::TAU / 20.).sin_cos();
        let mut post = Entity::new(20 + i, "Post", Vec3::new(x * 6., 1.5, z * 6.)).with_mesh("cube");
        post.transform.scale = Vec3::new(0.45, 3., 0.46);
        world.entities.push(post);
    }
    let opt = Options { view: ViewMode::Shadows, quality: Quality::Balanced, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [400, 235], opt.quality, "")?;
    let mut cam = world.camera.clone();
    r.render(&world, &cam, &opt)?;
    let mut changed = 0;
    for (yaw, roll, fov, redraw) in [
        (1., 0., 45., false),
        (86., 0., 45., true),
        (87., 0., 45., false),
        (87., 0., 94., true),
        (87., 84., 94., true),
        (220., -5., 50., true),
    ] {
        cam.yaw = yaw;
        cam.roll = roll;
        cam.fov = fov;
        r.render(&world, &cam, &opt)?;
        assert_eq!(r.stats.shadow_draws > 0, redraw, "yaw {yaw} FOV {fov}");
        let current = r.capture()?;
        changed += current.pixels().filter(|p| p[0] >= 243).count();
        r.invalidate_shadows();
        r.render(&world, &cam, &opt)?;
        assert!(current == r.capture()?, "shadow cache diverged on yaw {yaw} FOV {fov}");
    }
    assert!(changed > 1500);
    Ok(())
}

#[test]
fn flooded_terrain_uses_a_separate_variation_bank_and_keeps_the_fallback() -> Result<()> {
    let mut scene = flat();
    scene.environment.water = true;
    scene.soil.splashes = vec!["a.wav".into(), "b.wav".into()];
    for (level, bank, wet) in [(0.0005, true, false), (0.04, true, true), (0.04, false, false)] {
        scene.environment.water_height = level;
        if !bank {
            scene.soil.splashes.clear();
        }
        let mut game = Game::start(&scene, Path::new("."), None)?;
        walk(&mut game, 143);
        assert!(game.sounds.len() >= 6);
        for c in &game.sounds {
            assert_eq!(matches!(c.sound.clip.as_str(), "a.wav" | "b.wav"), wet);
        }
        assert!(game.sounds.windows(2).all(|pair| pair[0].sound.clip != pair[1].sound.clip));
        assert_eq!(game.scene, Scene::decode(&game.scene.encode()?)?);
        assert_eq!(scene.touches.len(), 0);
        assert!(game.scene.touches.len() < game.scene.impressions.len());
    }
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn pressure_page_growth_and_incremental_overlaps_match_a_cold_frame() -> Result<()> {
    use image::GenericImageView;
    let mut scene = flat();
    scene.camera.position = Vec3::new(0.46, 1.27, 0.98);
    scene.camera.aim(Vec3::new(0.46, 0., 0.5));
    scene.environment.wind = 0.;
    let options = Options { view: ViewMode::Pressure, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [547, 383], options.quality, "")?;
    let focal = Imprint {
        center: Vec2::new(0.46, 0.5),
        kind: Print::Pad,
        length: 0.17,
        pressure: 1.25,
        ..Default::default()
    };
    scene.impressions.push(focal.clone());
    r.render(&scene, &scene.camera, &options)?;
    let a = r.capture()?;
    assert_eq!(r.stats.soil_pages, 1);
    let first_bytes = r.stats.soil_bytes;
    for row in 0..5 {
        for col in 0..7 {
            scene
                .impressions
                .push(Imprint { center: Vec2::new(col as f32 - 3.5, row as f32 - 4.5), ..focal.clone() });
        }
    }
    r.render(&scene, &scene.camera, &options)?;
    assert_eq!(r.stats.soil_uploads, 35);
    assert!(r.stats.soil_bytes > first_bytes);
    let b = r.capture()?;
    assert!(b.view(210, 145, 105, 110).pixels().eq(a.view(210, 145, 105, 110).pixels()));
    for i in 0..6 {
        let mut press = focal.clone();
        press.center.x += 0.011 * i as f32;
        press.yaw = i as f32 * 40.;
        scene.impressions.push(press);
        r.render(&scene, &scene.camera, &options)?;
        assert_eq!(r.stats.soil_uploads, 1);
        assert!((100..8700).contains(&r.stats.soil_texels));
    }
    scene.impressions.remove(scene.impressions.len() - 3);
    r.render(&scene, &scene.camera, &options)?;
    let incremental = r.capture()?;
    assert!(incremental.as_raw() != b.as_raw());
    drop(r);
    let mut fresh = Renderer::new(Gpu::headless()?, Path::new("."), [547, 383], options.quality, "")?;
    fresh.render(&scene, &scene.camera, &options)?;
    assert!(incremental.as_raw() == fresh.capture()?.as_raw());
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn ground_probe_matches_depth_through_lattice_collapses_and_uses_loaded_pad_planes() -> Result<()> {
    let mut scene = flat();
    let d = &mut scene.terrain.as_mut().unwrap().detail;
    d.clods = [0.037; 4];
    d.rounding = 0.98;
    scene.camera.position = Vec3::new(0.13, 0.68, 1.53);
    scene.camera.aim(Vec3::new(-0.18, 0., -0.08));
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [448, 352], Quality::High, "")?;
    for quality in [Quality::High, Quality::Balanced, Quality::Low] {
        let options = Options { quality, ..Default::default() };
        r.render(&scene, &scene.camera, &options)?;
        let mut pixels = Vec::new();
        let mut locations = Vec::new();
        for j in 0..7 {
            for i in 0..4 {
                let uv = Vec2::new(0.073 + i as f32 * 0.283, 0.223 + j as f32 * 0.114);
                if let Some(v) = r.inspect(uv)?.world {
                    locations.push(Vec2::new(v.x, v.z));
                    pixels.push(v);
                }
            }
        }
        let samples = r.ground_samples(&locations)?;
        assert!(samples.len() >= 20);
        for (world, probe) in pixels.iter().zip(samples) {
            assert!((world.y - probe.height).abs() < 0.00025, "{quality:?} at {world:?}   {probe:?}");
        }
    }
    scene.camera.position = Vec3::new(0.1, 0.34, 0.4);
    scene.camera.aim(Vec3::ZERO);
    let options = Options::default();
    let probe = [Vec2::new(0.072, 0.)];
    r.render(&scene, &scene.camera, &options)?;
    let before = r.ground_samples(&probe)?[0];
    scene.impressions.push(Imprint {
        kind: Print::Pad,
        length: 0.243,
        pressure: 1.4,
        bearing: Some(Vec3::new(-0.07, before.height - 0.011, 0.21)),
        ..Default::default()
    });
    r.render(&scene, &scene.camera, &options)?;
    let seated = r.ground_samples(&probe)?[0];
    assert!(
        (seated.height - (before.height - 0.011 - 0.07 * 0.072 - 0.00118)).abs() < 0.001,
        "{seated:?} vs {before:?}"
    );
    assert!(seated.pressure > 0.25);
    scene.impressions.clear();
    r.render(&scene, &scene.camera, &options)?;
    assert_eq!(r.ground_samples(&probe)?[0].height, before.height);
    Ok(())
}

#[test]
#[ignore = "requires a GPU"]
fn footprint_edits_refresh_the_same_shadows_as_a_full_redraw() -> Result<()> {
    let mut scene = flat();
    scene.environment.wind = 0.;
    scene.environment.sun_azimuth = 87.;
    scene.environment.sun_altitude = 17.;
    scene.environment.shadow_distance = 45.;
    scene.camera.position = Vec3::new(0.35, 1.82, 2.47);
    scene.camera.aim(Vec3::new(0.05, 0., 0.17));
    scene.soil.layers.iter_mut().for_each(|l| l.sink = 0.037);
    for (i, contact) in [Contact::Drape, Contact::Settle].into_iter().enumerate() {
        let mut chips = Entity::new(276 + i as u32, "Wood", Vec3::ZERO).with_mesh("cube");
        chips.scatter = Some(Scatter {
            count: 110,
            radius: 1.45,
            scale: Vec2::new(0.06, 0.136),
            contact,
            seed: 900 + i as u32,
            ..Default::default()
        });
        scene.entities.push(chips);
    }
    let opt = Options { view: ViewMode::Shadows, ..Default::default() };
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [672, 476], opt.quality, "")?;
    r.render(&scene, &scene.camera, &opt)?;
    let clear = r.capture()?;
    let full = r.stats.shadow_pixels;
    let mut visible = false;
    let mark = |x: f32, z: f32| Imprint {
        kind: Print::Impact,
        center: Vec2::new(x, z),
        length: 0.62,
        pressure: 1.3,
        ..Default::default()
    };
    for (i, list) in [
        vec![mark(0., 0.)],
        vec![mark(0., 0.), mark(0.39, 0.29)],
        vec![mark(0.8, -0.27), mark(0.39, 0.29)],
        vec![mark(0.8, -0.27)],
        vec![],
    ]
    .into_iter()
    .enumerate()
    {
        scene.impressions = list;
        r.render(&scene, &scene.camera, &opt)?;
        let local = r.capture()?;
        assert!(r.stats.shadow_patches >= 2, "{i} {:?}", r.stats);
        assert!(r.stats.shadow_pixels < full / 2);
        visible |= clear != local;
        r.invalidate_shadows();
        r.render(&scene, &scene.camera, &opt)?;
        let compare = r.capture()?;
        let diff = local.as_raw().iter().zip(compare.as_raw()).filter(|(a, b)| a != b).count();
        assert_eq!(diff, 0, "Shadow change {i} escaped the refresh window");
    }
    assert!(visible);
    assert!(r.capture()? == clear);
    Ok(())
}
