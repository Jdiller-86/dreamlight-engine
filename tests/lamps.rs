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
