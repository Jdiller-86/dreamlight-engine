//! Cook, corrupt, rebuild, pack and render a non-power-of-two texture.
use anyhow::Result;
use dreamlight::{project, render, scene::*};
use glam::{Vec2, Vec3};
use std::{fs, path::Path};

fn example(root: &Path) -> Result<Scene> {
    let dir = root.join("scan");
    fs::create_dir(&dir)?;
    for (name, value) in [
        ("diff", [222, 58, 24, 255]),
        ("normal", [128, 127, 254, 255]),
        ("arm", [240, 168, 1, 255]),
        ("height", [130, 130, 130, 255]),
    ] {
        image::RgbaImage::from_pixel(100, 76, image::Rgba(value)).save(dir.join(format!("{name}.png")))?;
    }
    let mut scene = Scene::default();
    let mut e = Entity::new(5, "Test material", Vec3::ZERO).with_mesh("cube");
    e.mesh.as_mut().unwrap().surface.maps = "scan".into();
    scene.entities.push(e);
    scene.camera.position = Vec3::new(0., 0.15, 1.39);
    scene.camera.aim(Vec3::ZERO);
    scene.save(&root.join("Surface.dream"))?;
    Ok(scene)
}
#[test]
fn cache_reuses_unaffected_channels_and_excludes_stale_blocks() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    example(root)?;
    let p = root.join("Surface.dream");
    let cook = || render::cook(&p, Quality::High);
    let initial = cook()?;
    assert_eq!(initial.written, 2, "The displacement channel stays uncompressed");
    assert!(initial.encoded < initial.original / 3);
    assert_eq!(cook()?.written, 0);
    let path = root.join(initial.files().first().unwrap());
    let mut bytes = fs::read(&path)?;
    bytes[119] ^= 1;
    fs::write(&path, &bytes)?;
    assert_eq!(cook()?.written, 1, "A corrupted block must be regenerated");
    assert_ne!(fs::read(&path)?, bytes);
    image::RgbaImage::from_pixel(100, 76, image::Rgba([52, 208, 119, 255])).save(root.join("scan/diff.png"))?;
    let next = cook()?;
    assert_eq!(next.written, 1);
    assert_eq!(initial.files().intersection(next.files()).count(), 1);
    let pak = root.join("cached.dlpak");
    project::pack_with_cache(&p, &pak, &next)?;
    let mounted = project::unpack(&pak)?;
    let loaded = project::root_of(&mounted.path);
    assert!(loaded.join("scan/height.png").is_file());
    for item in next.files() {
        assert!(loaded.join(item).is_file());
    }
    for old in initial.files().difference(next.files()) {
        assert!(!loaded.join(old).exists());
    }
    assert_eq!(render::cook(&mounted.path, Quality::High)?.written, 0);
    let cancel = render::Progress::default();
    cancel.stop();
    assert!(render::cook_progress(&p, Quality::Low, &cancel).is_err());
    project::pack(&p, &pak)?;
    let compact = project::unpack(&pak)?;
    assert!(!project::root_of(&compact.path).join(".dreamlight").exists());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn gpu_blocks_and_fallback_have_the_same_material() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let s = example(root)?;
    let p = root.join("Surface.dream");
    let mut editor = dreamlight::editor::Editor::new(p.clone(), s.clone(), false);
    editor.start_cook()?;
    let mut app = dreamlight::editor::studio::Offscreen::new(editor, [1060, 724])?;
    for _ in 0..24 {
        app.run(1)?;
        if app.studio.editor.cook_progress().is_none() {
            break;
        }
    }
    assert!(app.studio.editor.cook_progress().is_none());
    assert_eq!(app.studio.editor.scene, s);
    let report = render::cook(&p, Quality::High)?;
    assert_eq!(report.written, 0, "Studio completed the asynchronous cook");
    let r = &mut app.studio.renderer;
    if !r.gpu.device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC) {
        return Ok(());
    }
    let view = |r: &mut render::Renderer, blocks: bool| -> Result<_> {
        r.resources.use_blocks = blocks;
        r.reload(root);
        r.render(&s, &s.camera, &render::Options::default())?;
        let hit = r.inspect(Vec2::splat(0.5))?;
        assert_eq!(hit.id, 5);
        assert!(hit.base.x > hit.base.y * 3.);
        let count = r.resources.texture_costs.iter().filter(|t| t.compressed).count();
        Ok((r.stats.textures, count, hit.base))
    };
    let source = view(r, false)?;
    let packed = view(r, true)?;
    assert_eq!((source.1, packed.1), (0, 2));
    assert!(packed.0 < source.0 * 2 / 3);
    assert!((source.2 - packed.2).abs().max_element() < 0.015);
    for name in report.files() {
        fs::write(root.join(name), b"damaged")?;
    }
    assert_eq!(view(r, true)?, source);
    Ok(())
}
