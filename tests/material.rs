use anyhow::Result;
use dreamlight::{
    assets::Maps,
    material::*,
    project,
    render::{Gpu, Options, Renderer},
    scene::*,
};
use glam::{Vec2, Vec3};
use std::{fs, path::Path};

fn validate(code: &str) -> Result<()> {
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let module =
        naga::front::wgsl::parse_str(code).map_err(|e| anyhow::anyhow!("{}", e.emit_to_string(code)))?;
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .map_err(|e| anyhow::anyhow!("{}", e.emit_to_string(code)))?;
    Ok(())
}
#[test]
fn every_preset_compiles_and_values_reuse_the_shader() -> Result<()> {
    validate(include_str!("../shaders/surface_finish.wgsl"))?;
    for preset in Preset::ALL {
        let mut graph = preset.graph();
        let first = Program::compile(Path::new("."), "a.dlgraph", &graph, None)?;
        validate(&first.source)?;
        graph.parameters.x += 0.05;
        graph.nodes.reverse();
        let next = Program::compile(Path::new("."), "a.dlgraph", &graph, None)?;
        assert_ne!(first.parameters, next.parameters);
        assert_eq!(first.source, next.source);
    }
    Ok(())
}
#[test]
fn bad_links_are_atomic_and_each_disconnected_node_can_be_previewed() -> Result<()> {
    let mut g = Preset::Silt.graph();
    let a = g.add(Op::Mix { strength: 0.5 }, Vec2::ZERO)?;
    let b = g.add(Op::Warp { amount: Vec2::splat(0.03) }, Vec2::ZERO)?;
    g.connect(a, b, 1)?;
    let before = g.clone();
    assert!(g.connect(b, a, 2).is_err());
    assert!(g.connect(a, a, 2).is_err());
    assert!(g.connect(1, a, 2).is_err());
    assert!(g.connect(a, b, 10).is_err());
    assert_eq!(g, before);
    g.arrange()?;
    g.remove(a);
    assert_eq!(g.node(b).unwrap().inputs, [0, 0, 0]);
    validate(&Program::compile(Path::new("."), "silt.dlgraph", &g, Some(b))?.source)?;
    Ok(())
}
fn save(root: &Path, key: &str, graph: Graph) -> Result<()> {
    fs::write(root.join(key), serde_json::to_vec_pretty(&Document::draft(graph))?)?;
    Ok(())
}
#[test]
fn subgraphs_share_common_work_and_reject_recursion() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    save(root, "source.dlgraph", Preset::Silt.graph())?;
    let mut graph = Graph::default();
    for (i, channel) in [Output::Color, Output::Height, Output::Roughness].into_iter().enumerate() {
        let id = graph.add(Op::Instance { graph: "source.dlgraph".into(), channel }, Vec2::ZERO)?;
        graph.connect(id, 1, i)?;
    }
    let p = Program::compile(root, "test.dlgraph", &graph, None)?;
    validate(&p.source)?;
    assert_eq!(p.source.matches("=clamp(vec3f(cellular(").count(), 2);
    save(root, "source.dlgraph", graph.clone())?;
    assert!(Program::compile(root, "test.dlgraph", &graph, None).is_err());
    Ok(())
}
#[test]
#[ignore = "requires a graphics device"]
fn bake_and_reopen_all_maps_with_no_runtime_shader_compilation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let gpu = Gpu::headless()?;
    let mut baker = Baker::new(&gpu)?;
    let mut graph = Preset::Silt.graph();
    graph.side = 256;
    let key = "assets/cliff.dlgraph";
    let f = Document::publish(&mut baker, root, key, &graph)?;
    assert_eq!(Document::read(root, key)?, f);
    let maps = Maps::from_path(root, key)?;
    assert!(maps.opacity.is_empty());
    let h = image::open(root.join(&maps.height))?.to_luma8();
    assert!(h.iter().max().unwrap() - h.iter().min().unwrap() > 75);
    let n = image::open(root.join(&maps.normal))?.to_rgb8();
    assert_eq!(n.dimensions(), (256, 256));
    // The edge gradient wraps across to the other side of the bake.
    for &(x, y) in &[(0, 2), (255, 61), (24, 0), (88, 255), (133, 57)] {
        let slope = graph.depth_mm * 0.001 * 256. / graph.metres * 0.5;
        let texel = |i: u32, j: u32| h.get_pixel(i % 256, j % 256)[0] as f32 / 255.;
        let expected = Vec3::new(
            -slope * (texel(x + 1, y) - texel(x + 255, y)),
            slope * (texel(x, y + 1) - texel(x, y + 255)),
            1.,
        )
        .normalize();
        let actual = Vec3::from(n.get_pixel(x, y).0.map(|a| a as f32 / 127.5 - 1.));
        assert!(actual.abs_diff_eq(expected, 0.019), "{actual:?} vs {expected:?}");
    }
    let path = root.join("Ridge.dream");
    let mut s = Scene::default();
    let mut e = Entity::new(7, "Rock", Vec3::ZERO).with_mesh("cube");
    e.mesh.as_mut().unwrap().surface.maps = key.into();
    s.entities.push(e);
    s.camera.position = Vec3::Z * 1.9;
    s.camera.aim(Vec3::ZERO);
    s.save(&path)?;
    let deps = project::Dependencies::gather(&path)?;
    assert!(deps.files.contains(key) && deps.files.contains(&maps.normal));
    let pack = root.join("Ridge.dlpak");
    project::pack(&path, &pack)?;
    let player = project::unpack(&pack)?;
    let opts = Options { quality: Quality::High, ..Default::default() };
    let mut renderer = Renderer::new(gpu, project::root_of(&player.path), [456, 298], opts.quality, "")?;
    renderer.render(&s, &s.camera, &opts)?;
    let sample = renderer.inspect(Vec2::splat(0.5))?;
    assert_eq!(sample.id, 7);
    assert!(sample.base.x > sample.base.z);
    let published = fs::read(root.join(key))?;
    graph.nodes[0].inputs[1] = 899;
    assert!(Document::publish(&mut baker, root, key, &graph).is_err());
    assert_eq!(fs::read(root.join(key))?, published);
    let lichen = Preset::Lichen.graph();
    let mut layer = lichen.clone();
    layer.side = 128;
    Document::publish(&mut baker, root, key, &layer)?;
    let next = Maps::from_path(root, key)?;
    assert_ne!(maps, next);
    assert!(root.join(next.opacity).is_file());
    assert!(root.join(maps.base).is_file());
    let mut blank = Graph::default();
    let output = baker.preview(root, "blank.dlgraph", &blank, None, 64)?;
    assert_eq!(output.normal.get_pixel(31, 25).0, [128, 128, 255, 255]);
    blank.parameters.x += 0.1;
    let repeated = baker.preview(root, "blank.dlgraph", &blank, None, 128)?;
    assert_eq!(output.color.get_pixel(0, 0), repeated.color.get_pixel(4, 9));
    Ok(())
}

#[test]
#[ignore = "requires a graphics device"]
fn live_swatches_share_the_graph_and_image_inputs_are_tracked() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let path = root.join("tint.png");
    image::RgbImage::from_pixel(64, 128, image::Rgb([147, 83, 42])).save(&path)?;
    let mut graph = Graph { side: 128, ..Default::default() };
    let source = graph.add(Op::Texture { path: "tint.png".into(), channel: Component::Color }, Vec2::ZERO)?;
    graph.connect(source, 1, 0)?;
    let mut baker = Baker::new(&Gpu::headless()?)?;
    let data = baker.inspect(root, "paint.dlgraph", &graph, None, 128)?;
    assert_eq!(data.nodes.len(), 1);
    let (id, swatch) = &data.nodes[0];
    assert_eq!(*id, source);
    assert!(swatch.pixels().all(|p| p[0].abs_diff(147) < 4 && p[3] == 255));
    let published = Document::publish(&mut baker, root, "paint.dlgraph", &graph)?;
    assert_eq!(published.bake.unwrap().inputs.len(), 1);
    assert_eq!(dependencies(root, "paint.dlgraph")?, ["tint.png"]);
    image::RgbImage::from_pixel(64, 128, image::Rgb([42, 251, 12])).save(&path)?;
    assert!(dependencies(root, "paint.dlgraph").is_err());
    let data = baker.inspect(root, "silt.dlgraph", &Preset::Silt.graph(), None, 256)?;
    assert_eq!(data.nodes.len(), Preset::Silt.graph().nodes.len() - 1);
    assert!(data.nodes.iter().all(|(_, swatch)| swatch.pixels().all(|p| p[3] == 255)));
    Ok(())
}
