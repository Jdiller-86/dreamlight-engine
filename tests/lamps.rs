use anyhow::Result;
use dreamlight::{photometry::Profile, project, render::*, scene::*};
use glam::{Quat, Vec3};
use std::{fs, path::Path};

fn lamp(kind: LightKind, id: Id, at: Vec3) -> Entity {
    let mut e = Entity::new(id, "Beam", at);
    e.light = Some(Light {
        kind,
        range: 8.,
        intensity: 15.,
        color: Vec3::ONE,
        cast_shadows: true,
        ..Default::default()
    });
    e
}
fn studio() -> Scene {
    let mut s = Scene { terrain: None, ..Default::default() };
    s.post.temporal = false;
    s.post.bloom = 0.;
    s.post.contact_light.enabled = false;
    s.environment.sun_strength = 0.;
    s.environment.sky_light = 0.;
    s.environment.reflection = 0.;
    s.environment.fog_density = 0.;
    s
}
#[test]
fn measured_web_survives_import_pack_and_move() -> Result<()> {
    let root = tempfile::tempdir()?;
    let original = Path::new("projects/Stillwater/assets/lighting/sedge_fan.ies");
    let key = project::import(root.path(), original)?;
    assert!(project::scan(root.path())?.contains(&key));
    let mut s = studio();
    let mut spot = lamp(LightKind::Spot, 12, Vec3::ZERO);
    spot.light.as_mut().unwrap().profile.clone_from(&key);
    s.entities.push(spot);
    let src = root.path().join("Lamps.dream");
    s.save(&src)?;
    let path = root.path().join("test.dlpak");
    project::pack(&src, &path)?;
    let packed = project::unpack(&path)?;
    let level = Scene::load(&packed.path)?;
    assert_eq!(s.entities, level.entities);
    let data = resolve(project::root_of(&packed.path), &key)?;
    assert_eq!(fs::read(original)?, fs::read(&data)?);
    assert_eq!(Profile::load(&data)?.peak, 51.);
    fs::write(resolve(root.path(), &key)?, "TILT=another.ies")?;
    assert!(project::Dependencies::gather(&src).is_err());
    s.entities[0].light.as_mut().unwrap().profile = "../out.ies".into();
    assert!(s.validate().is_err());
    Ok(())
}

fn center(r: &mut Renderer, s: &Scene, view: ViewMode) -> Result<u8> {
    r.render(s, &s.camera, &Options { view, ..Default::default() })?;
    let img = r.capture()?;
    Ok(img.get_pixel(img.width() / 2, img.height() / 2).0[0])
}
#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn shadow_follows_occluder_on_all_six_faces_and_a_spot() -> Result<()> {
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [311, 209], Quality::High, "")?;
    let mut s = studio();
    // The camera sees the receiver to one side of the blocker. The shadow
    // test includes a move, an opt-out and a move back in a single renderer.
    for dir in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
        let side = if dir.x == 0. { Vec3::X } else { Vec3::Z };
        s.camera.position = dir * 3. + side * 2.1;
        s.camera.aim(Vec3::ZERO);
        let mut wall = Entity::new(1, "Receiver", -dir * 0.1).with_mesh("cube");
        wall.transform.scale = Vec3::splat(4.) - dir.abs() * 3.8;
        let mut block = Entity::new(2, "Blind", dir).with_mesh("cube");
        block.transform.scale = Vec3::splat(0.38);
        let mut source = lamp(LightKind::Point, 3, dir * 2.);
        source.transform.set_quat(Quat::from_rotation_arc(Vec3::NEG_Z, -dir));
        s.entities = vec![wall, block, source];
        for kind in [LightKind::Point, LightKind::Spot] {
            s.entities[2].light.as_mut().unwrap().kind = kind;
            let blocked = center(&mut r, &s, ViewMode::Lit)?;
            assert_eq!(r.stats.local_faces, if kind == LightKind::Point { 6 } else { 1 });
            assert!(r.stats.local_triangles > 0);
            s.entities[1].transform.position = dir - side;
            let lit = center(&mut r, &s, ViewMode::Lit)?;
            s.entities[1].transform.position = dir;
            s.entities[1].mesh.as_mut().unwrap().cast_shadows = false;
            let ignored = center(&mut r, &s, ViewMode::Lit)?;
            s.entities[1].mesh.as_mut().unwrap().cast_shadows = true;
            let again = center(&mut r, &s, ViewMode::Lit)?;
            eprintln!("{kind:?} {dir}  {blocked} → {lit} / {ignored} → {again}");
            assert!(
                lit > blocked.saturating_add(90) && ignored.abs_diff(lit) <= 2 && blocked.abs_diff(again) <= 2
            );
        }
    }
    s.entities[2].light.as_mut().unwrap().cast_shadows = false;
    assert!(center(&mut r, &s, ViewMode::Lit)? > 90);
    assert_eq!(r.stats.local_faces, 0);
    assert_eq!(r.stats.local_triangles, 0);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn fan_roll_changes_the_beam_and_capacity_never_splits_a_cube() -> Result<()> {
    let root = Path::new("projects/Stillwater");
    let mut r = Renderer::new(Gpu::headless()?, root, [319, 199], Quality::High, "")?;
    let mut s = studio();
    s.camera.position = Vec3::new(0.75, 0., 1.);
    s.camera.aim(Vec3::new(0.75, 0., -2.));
    let mut wall = Entity::new(1, "Receiver", Vec3::new(0., 0., -2.1)).with_mesh("cube");
    wall.transform.scale = Vec3::new(6., 6., 0.2);
    let mut source = lamp(LightKind::Spot, 2, Vec3::ZERO);
    let light = source.light.as_mut().unwrap();
    light.angle = 104.;
    light.profile = "assets/lighting/sedge_fan.ies".into();
    s.entities = vec![wall, source];
    let horizontal = center(&mut r, &s, ViewMode::Lit)?;
    s.entities[1].transform.rotation.z = -90.;
    let vertical = center(&mut r, &s, ViewMode::Lit)?;
    assert!(horizontal > vertical.saturating_add(60), "{horizontal}, {vertical}");
    s.entities[1].transform.rotation.z = 0.;
    s.entities[1].light.as_mut().unwrap().profile.clear();
    let direct = center(&mut r, &s, ViewMode::Lit)?;
    assert!(direct > horizontal, "{direct}, {horizontal}");
    s.entities.remove(1);
    for i in 2..=4 {
        s.entities.push(lamp(LightKind::Point, i, Vec3::ZERO));
    }
    center(&mut r, &s, ViewMode::Lit)?;
    assert_eq!(r.stats.local_faces, 12);
    assert_eq!(r.stats.unshadowed_lamps, 1);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn angular_seams_preserve_power_and_distinguish_shadowed_mist() -> Result<()> {
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [391, 219], Quality::High, "")?;
    let mut s = studio();
    s.camera.position = Vec3::new(0., 1.4, 4.);
    s.camera.aim(Vec3::ZERO);
    let mut wall = Entity::new(1, "Receiver", -Vec3::Z * 0.1).with_mesh("cube");
    wall.transform.scale = Vec3::new(6., 6., 0.2);
    let mut blind = Entity::new(2, "Halfway", Vec3::new(1., 0., 1.)).with_mesh("cube");
    blind.transform.scale = Vec3::splat(0.35);
    let lamp = lamp(LightKind::Point, 3, Vec3::new(2., 0., 2.));
    s.entities = vec![wall, blind, lamp];
    for x in [1.98, 1.999, 2., 2.001, 2.02] {
        s.entities[2].transform.position.x = x;
        s.entities[1].visible = true;
        let blocked = center(&mut r, &s, ViewMode::Illuminance)?;
        s.entities[1].visible = false;
        let lit = center(&mut r, &s, ViewMode::Illuminance)?;
        let vis = center(&mut r, &s, ViewMode::LocalShadows)?;
        assert!(
            blocked <= 13 && lit > 34 && vis.abs_diff(186) <= 3,
            "x={x} lux {blocked}/{lit} visibility {vis}"
        );
    }
    s.environment.air.enabled = true;
    s.environment.air.range = 10.;
    s.environment.air.lights = 3.;
    s.environment.fog_color = Vec3::ZERO;
    s.environment.fog_start = 0.;
    s.environment.fog_falloff = 0.;
    s.environment.fog_density = 0.074;
    s.entities[1].transform.position = Vec3::new(1., 0., 2.);
    s.entities[1].transform.scale = Vec3::new(0.18, 5., 5.);
    let open = center(&mut r, &s, ViewMode::Scattering)?;
    s.entities[1].visible = true;
    let blocked = center(&mut r, &s, ViewMode::Scattering)?;
    eprintln!("Scatter open {open}   blocked {blocked}");
    assert!(open > blocked.saturating_add(35));
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn clustered_and_direct_lights_match_on_surfaces_and_through_the_fog() -> Result<()> {
    let mut s = studio();
    s.camera.position = Vec3::new(-0.4, 0.1, 0.3);
    s.camera.aim(Vec3::new(0., 0., -6.));
    s.camera.roll = -13.8;
    s.camera.fov = 75.;
    s.environment.air.enabled = true;
    s.environment.air.range = 26.;
    s.environment.air.lights = 1.;
    s.environment.fog_density = 0.04;
    s.environment.fog_color = Vec3::ZERO;
    let mut receiver = Entity::new(1, "Wall", Vec3::new(0., 0., -6.25)).with_mesh("cube");
    receiver.transform.scale = Vec3::new(41., 20., 0.5);
    s.entities.push(receiver);
    let mut r =
        Renderer::new(Gpu::headless()?, Path::new("projects/Stillwater"), [335, 205], Quality::High, "")?;
    let mut rng = dreamlight::terrain::Rng(0x4118);
    for i in 0..285 {
        let pos = Vec3::new(rng.range(-6., 6.), rng.range(-4., 4.), rng.range(-6.15, 0.6));
        let mut b = lamp(if i % 5 == 1 { LightKind::Spot } else { LightKind::Point }, i + 2, pos);
        let l = b.light.as_mut().unwrap();
        l.range = rng.range(0.09, 3.4);
        l.cast_shadows = i < 3;
        l.color = Vec3::new(rng.range(0.01, 0.15), rng.range(0.05, 0.45), rng.range(0.1, 0.7));
        l.intensity = rng.range(0.04, 0.54);
        if i % 4 == 0 {
            l.profile = "assets/lighting/sedge_fan.ies".into();
        }
        s.entities.push(b);
    }
    for (view, temporal) in [
        (ViewMode::Lit, false),
        (ViewMode::Lit, true),
        (ViewMode::Illuminance, false),
        (ViewMode::Scattering, false),
    ] {
        s.post.temporal = temporal;
        let mut samples = Vec::new();
        for clustered_lights in [false, true] {
            r.reset_history();
            for i in 0..if temporal { 6 } else { 1 } {
                r.render(
                    &s,
                    &s.camera,
                    &Options { view, clustered_lights, time: i as f32 / 60., ..Default::default() },
                )?;
            }
            let sample = r.inspect(glam::Vec2::new(0.51, 0.46))?.lights.unwrap();
            assert_eq!(sample.visible, r.stats.lights);
            assert!(sample.visible > 80);
            assert_eq!(clustered_lights, r.stats.light_index_bytes > 0);
            if clustered_lights {
                assert!(sample.candidates < sample.visible / 2);
            } else {
                assert_eq!(sample.visible, sample.candidates);
            }
            assert!(!sample.in_range.is_empty());
            samples.push((sample.in_range, r.capture()?.into_raw()));
        }
        assert_eq!(samples[0].0, samples[1].0);
        let changed = samples[0].1.iter().zip(&samples[1].1).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 0, "{view:?}, temporal {temporal}");
    }
    s.entities.truncate(3);
    r.render(&s, &s.camera, &Options::default())?;
    assert_eq!(r.stats.light_index_bytes, 0);
    assert_eq!(r.stats.light_grid, [0; 3]);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn atlas_keeps_still_beams_and_erases_vacated_tiles() -> Result<()> {
    let mut r = Renderer::new(Gpu::headless()?, Path::new("."), [488, 292], Quality::High, "")?;
    let mut s = studio();
    s.environment.wind = 0.;
    s.camera.position = Vec3::new(0., 0., 2.8);
    s.camera.aim(Vec3::new(0., 0., -2.1));
    let mut wall = Entity::new(1, "Wall", Vec3::new(0., 0., -2.6)).with_mesh("cube");
    wall.transform.scale = Vec3::new(7., 4., 0.15);
    wall.mesh.as_mut().unwrap().cast_shadows = false;
    let mut block = Entity::new(2, "Block", Vec3::new(-0.61, 0., -1.5)).with_mesh("cube");
    block.transform.scale = Vec3::splat(0.32);
    let mut a = lamp(LightKind::Spot, 3, Vec3::new(-1.02, 0., 0.));
    a.light.as_mut().unwrap().angle = 54.;
    let mut b = lamp(LightKind::Spot, 4, Vec3::new(1.02, 0., 0.));
    b.light.as_mut().unwrap().angle = 54.;
    s.entities = vec![wall, block, a, b];
    let mut opt = Options::default();
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.reused_faces, 0);
    let first = r.capture()?;
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.reused_faces, 2);
    assert_eq!(r.stats.local_triangles, 0);
    assert_eq!(r.capture()?.as_raw(), first.as_raw());
    // Keep one tile while the other beam swivels off the only caster.
    s.get_mut(3).unwrap().transform.rotation.y = 35.;
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.reused_faces, 1);
    assert_eq!(r.stats.local_triangles, 0);
    let partial = r.capture()?;
    assert!(partial != first);
    opt.cache_lamps = false;
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.reused_faces, 0);
    assert!(partial == r.capture()?);
    opt.cache_lamps = true;
    // Restore, then move a non-walker and check the ordinary caster list.
    s.get_mut(3).unwrap().transform.rotation.y = 0.;
    r.render(&s, &s.camera, &opt)?;
    assert!(first == r.capture()?);
    s.get_mut(2).unwrap().transform.position.y = 2.;
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.reused_faces, 0);
    let changed = r.capture()?;
    opt.cache_lamps = false;
    r.render(&s, &s.camera, &opt)?;
    assert!(changed == r.capture()?);
    // Wind can reuse depth for advancing time, then settles on pause.
    opt.cache_lamps = true;
    s.environment.wind = 0.2;
    r.render(&s, &s.camera, &opt)?;
    opt.time = 0.016;
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.reused_faces, 2);
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.reused_faces, 0);
    // Removing all requests must also release the old slots.
    opt.solo_light = Some(5);
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.local_faces, 0);
    opt.solo_light = None;
    r.render(&s, &s.camera, &opt)?;
    assert_eq!(r.stats.reused_faces, 0);
    Ok(())
}
