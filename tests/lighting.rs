use anyhow::Result;
use dreamlight::{
    lighting::Setup,
    project::{self, Dependencies},
    scene::*,
};
use glam::Vec3;
use std::{fs, path::Path};

fn world() -> Scene {
    let mut s = Scene { terrain: None, ..Default::default() };
    for id in [20, 21] {
        let mut e = Entity::new(id, format!("Lamp {id}"), Vec3::Y);
        e.light = Some(Light::default());
        s.entities.push(e);
    }
    s
}

#[test]
fn menu_variant_carries_its_own_dependencies_and_keeps_the_original() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut base = world();
    base.save(&root.join("Outside.dream"))?;
    let profile = project::import(root, Path::new("projects/Stillwater/assets/lighting/sedge_fan.ies"))?;
    let mut night = base.clone();
    night.environment.sun_strength = 0.48;
    night.environment.fog_density = 0.045;
    night.post.exposure = -1.31;
    let lamp = night.get_mut(20).unwrap().light.as_mut().unwrap();
    lamp.profile = profile.clone();
    lamp.intensity = 5.93;
    night.get_mut(21).unwrap().active = false;
    let sky = root.join("Blue.png");
    image::RgbImage::from_pixel(4, 2, image::Rgb([180, 196, 203])).save(&sky)?;
    night.environment.sky = "Blue.png".into();
    let setup = Setup::capture(&night, true, false, true);
    let key = setup.save(root, "After sundown")?;
    assert_eq!(key, setup.save(root, "After sundown")?);
    assert!(project::scan(root)?.contains(&key));
    let entry = MenuEntry { file: "Outside.dream".into(), lighting: key.clone(), ..Default::default() };
    base.player.menu =
        Some(MainMenu { entries: vec![MenuEntry::default(), entry.clone()], ..Default::default() });
    base.save(&root.join("Start.dream"))?;
    let pak = root.join("Lights.dlpak");
    project::pack(&root.join("Start.dream"), &pak)?;
    let packed = project::unpack(&pak)?;
    let scene = Scene::load(&packed.path)?;
    let menu = scene.player.menu.as_ref().unwrap();
    let out = project::root_of(&packed.path);
    assert!(out.join(&profile).is_file());
    assert!(out.join("Blue.png").is_file());
    assert_eq!(night, menu.entries[1].destination(out, &scene)?);
    assert_eq!(scene, menu.entries[0].destination(out, &scene)?);
    assert_eq!(night, Scene::load_lit(&out.join("Outside.dream"), &key)?);
    assert_eq!(scene, base);
    // The source lamp isn't used by either base scene.
    fs::remove_file(root.join(&profile))?;
    assert!(Dependencies::gather(&root.join("Start.dream")).is_err());
    Ok(())
}
#[test]
fn mismatches_leave_the_document_intact_and_unsafe_setups_are_rejected() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut base = world();
    base.illumination.file = "Day.dlgi".into();
    let mut dusk = base.clone();
    dusk.environment.sun_strength = 0.33;
    dusk.post.exposure = -0.33;
    dusk.get_mut(20).unwrap().light.as_mut().unwrap().intensity = 15.;
    dusk.get_mut(21).unwrap().name = "Unrelated".into();
    let original = base.clone();
    let full = Setup::capture(&dusk, true, false, true);
    let key = full.save(root, ".../../../Still safe")?;
    assert!(key.starts_with("assets/library/") && !key.contains(".."));
    assert!(base.relight(root, &key).is_err());
    assert_eq!(original, base);
    let mut global = Setup::capture(&dusk, false, false, false);
    global.apply(&mut base)?;
    assert_eq!(base.environment, dusk.environment);
    assert_eq!(base.entities, original.entities);
    assert_eq!(base.post, original.post);
    assert!(base.illumination.file.is_empty());
    assert_eq!(base.illumination.grid, original.illumination.grid);
    global.environment.sky = "../OtherProject/sky.hdr".into();
    assert!(global.save(root, "Unsafe").is_err());
    let menu = MainMenu {
        entries: vec![MenuEntry { lighting: "../Twilight.dlenv".into(), ..Default::default() }],
        ..Default::default()
    };
    assert!(menu.validate().is_err());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn reference_balls_show_the_saved_sky_without_changing_the_live_frame() -> Result<()> {
    use dreamlight::render::{Gpu, Options, Renderer};
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut s = world();
    s.environment.wind = 0.;
    s.post.temporal = false;
    let sun = Setup::capture(&s, true, false, false).save(root, "sun")?;
    let mut blue = s.clone();
    blue.environment.sun_strength = 0.4;
    blue.environment.sky_brightness = 0.15;
    blue.environment.sky_light = 0.1;
    blue.post.exposure = -0.63;
    let dim = Setup::capture(&blue, true, false, false).save(root, "blue")?;
    let mut r = Renderer::new(Gpu::headless()?, root, [480, 240], Quality::High, "")?;
    r.render(&s, &s.camera, &Options::default())?;
    let original = r.capture()?;
    let a = r.lighting_thumbnail(&sun)?;
    let b = r.lighting_thumbnail(&dim)?;
    let luminance = |img: &image::RgbaImage| img.pixels().map(|p| u64::from(p[1])).sum::<u64>();
    assert!(luminance(&a) > luminance(&b) * 3 / 2);
    if let Some(root) = std::env::var_os("DREAMLIGHT_SETUP_CAPTURES") {
        let root = std::path::PathBuf::from(root);
        std::fs::create_dir_all(&root)?;
        a.save(root.join("Sun.png"))?;
        b.save(root.join("Muted.png"))?;
    }
    assert!(original == r.capture()?);
    assert!(a == r.lighting_thumbnail(&sun)?);
    Ok(())
}
