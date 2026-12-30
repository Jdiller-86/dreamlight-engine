//! A four-corner glTF with a second UV set and an alternate triangle list.
use anyhow::Result;
use dreamlight::assets::{self, coverage};
use serde_json::{Value, json};
use std::{fs, path::Path};
fn card(dir: &Path, indices: [u16; 3]) -> Result<Value> {
    let xy = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let mut bytes = vec![];
    for [x, y] in xy {
        bytes.extend(bytemuck::bytes_of(&[x, y, 0f32]));
    }
    bytes.extend(bytemuck::cast_slice::<f32, u8>(&[0.; 8]));
    bytes.extend(bytemuck::cast_slice::<[f32; 2], u8>(&xy));
    bytes.extend(bytemuck::cast_slice::<u16, u8>(&[0, 1, 2, 0, 2, 3]));
    bytes.extend(bytemuck::cast_slice::<u16, u8>(&indices));
    fs::write(dir.join("card.bin"), &bytes)?;
    let map = json!({"index":0,"extensions":{"KHR_texture_transform":{"texCoord":1,"rotation":std::f32::consts::FRAC_PI_2,"scale":[0.5,0.25],"offset":[0.25,0.4]}}});
    Ok(json!({
        "asset":{"version":"2.0"},
        "extensionsRequired":["KHR_texture_transform"],"extensionsUsed":["KHR_texture_transform"],
        "buffers":[{"uri":"card.bin","byteLength":bytes.len()}],
        "bufferViews":[
            {"buffer":0,"byteLength":48},
            {"buffer":0,"byteOffset":48,"byteLength":32},
            {"buffer":0,"byteOffset":80,"byteLength":32},
            {"buffer":0,"byteOffset":112,"byteLength":12},
            {"buffer":0,"byteOffset":124,"byteLength":6}],
        "accessors":[
            {"bufferView":0,"count":4,"type":"VEC3","componentType":5126,"min":[0,0,0],"max":[1,1,0]},
            {"bufferView":1,"count":4,"type":"VEC2","componentType":5126},
            {"bufferView":2,"count":4,"type":"VEC2","componentType":5126},
            {"bufferView":3,"count":6,"type":"SCALAR","componentType":5123},
            {"bufferView":4,"count":3,"type":"SCALAR","componentType":5123}],
        "images":[{"uri":"data:image/png;base64,AA=="}],
        "textures":[{"source":0}],
        "materials":[{"name":"Crown","pbrMetallicRoughness":{"baseColorTexture":map},"normalTexture":map}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":1,"TEXCOORD_1":2},"indices":3,
                "material":0,"extras":{"dreamlight_lods":[4]}}]}],
        "nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0
    }))
}
#[test]
fn alternate_triangle_lists_respect_material_uv_transforms() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let model = root.join("card.gltf");
    fs::write(&model, serde_json::to_vec(&card(root, [0, 2, 3])?)?)?;
    let data = assets::load(root, "card.gltf")?;
    let g = &data.parts[0].geometry;
    assert_eq!(g.indices.len(), 6);
    assert_eq!(g.lods, [vec![0, 2, 3], vec![0, 2, 3]]);
    for (actual, expected) in g.vertices.iter().zip([[0.25, 0.4], [0.25, 0.9], [0., 0.9], [0., 0.4]]) {
        assert!(glam::Vec2::from(actual.uv).abs_diff_eq(expected.into(), 0.00001));
    }
    let mask = coverage::silhouette(&model, "Crown", 1, 64)?;
    assert!(mask.iter().all(|&p| p == 255));
    assert!(coverage::silhouette(&model, "Missing", 1, 64).is_err());
    assert!(coverage::silhouette(&model, "Crown", 0, 64).is_err());
    Ok(())
}
#[test]
fn out_of_range_or_mistyped_lods_fail_before_rendering() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let model = root.join("card.gltf");
    fs::write(&model, serde_json::to_vec(&card(root, [0, 2, 4])?)?)?;
    assert!(assets::load(root, "card.gltf").is_err());
    let mut test = card(root, [0, 1, 3])?;
    for bad in [json!([0]), json!([1000]), json!([4, 4, 4]), json!([4, 3]), json!(false)] {
        test["meshes"][0]["primitives"][0]["extras"]["dreamlight_lods"] = bad;
        fs::write(&model, serde_json::to_vec(&test)?)?;
        assert!(assets::load(root, "card.gltf").is_err());
    }
    Ok(())
}

mod conifers {
    use dreamlight::{
        geometry::{Geometry, grow},
        scene::{Species, TreeForm},
    };
    use glam::Vec3;
    use std::collections::HashSet;

    fn levels(g: &Geometry) -> [&[u32]; 3] {
        [&g.indices, &g.lods[0], &g.lods[1]]
    }

    #[test]
    fn generated_conifers_retain_supports_and_wind_anchors_at_all_distances() {
        for form in TreeForm::ALL.iter().copied() {
            let species = Species::preset(form);
            for index in 0..species.variants {
                let [trunk, branches, needles] = grow(&species, species.seed_at(index));
                assert!(!needles.indices.is_empty(), "no growth in variant {index}");
                assert_eq!(needles.vertices.len() % 9, 0);
                for g in [&trunk, &branches, &needles] {
                    for v in &g.vertices {
                        assert!(v.p().is_finite());
                        assert!(Vec3::from(v.normal).is_normalized());
                        assert!(v.uv.iter().chain(&v.tangent).chain(&v.color).all(|x| x.is_finite()));
                    }
                    let [full, medium, far] = levels(g);
                    assert!(full.len() > medium.len() && medium.len() >= far.len() && !far.is_empty());
                    for indices in levels(g) {
                        assert!(indices.len().is_multiple_of(3));
                        assert!(indices.iter().all(|&i| (i as usize) < g.vertices.len()));
                    }
                }
                // The centre of each leaf must be inside an actual retained ring,
                // with identical wind response. A geometry count alone would pass
                // even if the simplified mesh dropped a whole limb.
                for (woody, leaves) in levels(&branches).into_iter().zip(levels(&needles)) {
                    let rings: HashSet<u32> = woody.iter().copied().collect();
                    let mut supported = HashSet::new();
                    for &a in &rings {
                        let i = a as usize;
                        let v = branches.vertices[i];
                        if i == 0 || v.uv[1] != branches.vertices[i - 1].uv[1] {
                            let ring: Vec<_> = branches.vertices[i..]
                                .iter()
                                .take_while(|q| q.uv[1] == v.uv[1] && q.color[3] == v.color[3])
                                .enumerate()
                                .filter(|(k, _)| rings.contains(&(a + *k as u32)))
                                .map(|(_, p)| p.p())
                                .collect();
                            if ring.len() > 3 {
                                let closed = ring.first().unwrap().distance(*ring.last().unwrap()) < 0.0002;
                                let span = ring.len() - usize::from(closed);
                                let p = ring[..span].iter().copied().sum::<Vec3>() / span as f32;
                                supported.insert((v.color[3].to_bits(), (p * 1000.).round().as_ivec3()));
                            }
                        }
                    }
                    let drawn: HashSet<_> = leaves.iter().filter(|&&x| x % 9 == 1).map(|x| x / 9).collect();
                    assert_eq!(drawn.len(), needles.vertices.len() / 9);
                    for s in drawn {
                        // On healthy trees the tip rosette is rooted directly
                        // in the trunk with no branch deflection.
                        let v = needles.vertices[s as usize * 9 + 1];
                        if species.form != TreeForm::Snag && v.color[3] == -1. {
                            assert!(s as usize + 12 >= needles.vertices.len() / 9);
                            continue;
                        }
                        let key = (v.p() * 1000.).round().as_ivec3();
                        let w = v.color[3].to_bits();
                        assert!(
                            supported.contains(&(w, key))
                                || supported
                                    .iter()
                                    .any(|(b, p)| *b == w && (*p - key).abs().max_element() <= 1),
                            "spray {s} at {:?} lost its branch",
                            v.p()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn pruning_leaves_preserves_the_woody_structure() {
        for form in TreeForm::ALL.iter().copied() {
            let mut species = Species::preset(form);
            let seed = species.seed_at(3);
            let [trunk, branches, needles] = grow(&species, seed);
            assert!(!needles.vertices.is_empty());
            species.density = 0.;
            let [stem, bare, empty] = grow(&species, seed);
            assert!(empty.indices.is_empty() && empty.vertices.is_empty());
            for (full, pruned) in [(trunk, stem), (branches, bare)] {
                assert_eq!(full.indices, pruned.indices);
                assert_eq!(full.vertices.len(), pruned.vertices.len());
                for (a, b) in full.vertices.iter().zip(&pruned.vertices) {
                    assert_eq!(a.position, b.position);
                    assert_eq!(a.color, b.color);
                }
            }
        }
    }

    #[test]
    fn bark_seam_shares_an_exact_position_and_tangent_across_the_whole_stem() {
        for form in TreeForm::ALL.iter().copied() {
            let mut tree = Species::preset(form);
            tree.branches = 0;
            tree.deadwood = 0.;
            for k in 0..tree.variants {
                let [bark, _, _] = grow(&tree, tree.seed_at(k));
                let rows = if form == TreeForm::Redwood { 95 } else { 38 };
                let columns = bark.vertices.len() / rows;
                assert_eq!(rows * columns, bark.vertices.len());
                for row in bark.vertices.chunks_exact(columns) {
                    let left = row.first().unwrap();
                    let right = row.last().unwrap();
                    assert_eq!(left.position, right.position);
                    assert_eq!(left.normal, right.normal);
                    assert_eq!(left.tangent, right.tangent);
                    assert_eq!(left.color, right.color);
                    let repeats = right.uv[0] - left.uv[0];
                    assert!((repeats - repeats.round()).abs() < 0.00001 && repeats >= 0.9999);
                    assert_eq!(left.uv[1], right.uv[1]);
                    assert!(row.iter().all(|v| v.p().is_finite() && Vec3::from(v.normal).is_normalized()));
                }
            }
        }
    }

    #[test]
    fn a_relief_scan_displaces_lower_bark_and_preserves_the_seam() -> anyhow::Result<()> {
        use dreamlight::{assets, project};
        use image::{GrayImage, Luma};
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let maps = root.join("rind");
        std::fs::create_dir(&maps)?;
        let tree =
            Species { variants: 1, branches: 0, deadwood: 0., rind_map: "rind".into(), ..Default::default() };
        let scan = GrayImage::from_pixel(128, 128, Luma([127]));
        scan.save(maps.join("diff.png"))?;
        scan.save(maps.join("height.png"))?;
        let key = project::save_species(root, &tree)?;
        let flat = assets::load(root, &key)?;
        let stepped = GrayImage::from_fn(128, 128, |x, y| Luma([if x / 21 == y / 23 { 28 } else { 188 }]));
        stepped.save(maps.join("height.png"))?;
        let carved = assets::load(root, &key)?;
        let a = &flat.parts[0].geometry;
        let b = &carved.parts[0].geometry;
        assert_eq!(a.indices, b.indices);
        let mut displaced = 0;
        for (u, v) in a.vertices.iter().zip(&b.vertices) {
            assert_eq!(u.uv, v.uv);
            assert_eq!(u.position[1], v.position[1]);
            if u.position[1] >= 13. {
                assert_eq!(u.position, v.position);
            }
            if (0.0..5.).contains(&u.position[1]) && v.p().distance(u.p()) > 0.002 {
                displaced += 1;
            }
        }
        assert!(displaced > 500);
        let stride = b.vertices.iter().position(|v| v.position[1] != b.vertices[0].position[1]).unwrap();
        for row in b.vertices.chunks(stride) {
            assert_eq!(row[0].position, row[stride - 1].position);
            assert_eq!(row[0].tangent, row[stride - 1].tangent);
            assert!(row.windows(2).all(|p| p[0].uv[0] < p[1].uv[0]));
        }
        Ok(())
    }

    #[test]
    fn changing_bark_preserves_the_canopy_and_attachment_sites() {
        let (mut tree, seed) = (Species::default(), 98332);
        let [before, arms, leaves] = grow(&tree, seed);
        tree.rind = 0.;
        tree.collars = 0.;
        let [after, wood, foliage] = grow(&tree, seed);
        assert!(before.vertices.len() > after.vertices.len());
        for (a, b) in [(arms, wood), (leaves, foliage)] {
            assert_eq!(a.indices, b.indices);
            assert_eq!(a.lods, b.lods);
            assert_eq!(bytemuck::cast_slice::<_, u8>(&a.vertices), bytemuck::cast_slice::<_, u8>(&b.vertices));
        }
    }
    #[test]
    fn growth_controls_change_the_expected_level_of_detail() {
        let mut tree = Species::preset(TreeForm::Snag);
        let seed = tree.seed_at(2);
        let [trunk, full, foliage] = grow(&tree, seed);
        tree.ramification = 0.;
        let [stem, sparse, some] = grow(&tree, seed);
        assert_eq!(trunk.indices, stem.indices);
        assert!(full.indices.len() > sparse.indices.len());
        assert!(foliage.indices.len() > some.indices.len());
        tree.branches = 0;
        let [_, bare, none] = grow(&tree, seed);
        assert!(bare.indices.is_empty() && none.indices.is_empty());
        tree.spray_size = 0.;
        assert!(tree.validate().is_err());
        tree.spray_size = 1.;
        tree.crookedness = f32::NAN;
        assert!(tree.validate().is_err());
    }
}

fn sheet(dir: &Path) -> Result<(Value, dreamlight::scene::Scene)> {
    use dreamlight::scene::*;
    use glam::Vec3;
    let mut model = card(dir, [0, 2, 3])?;
    let ext = "KHR_materials_diffuse_transmission";
    model["extensionsUsed"] = json!([ext]);
    model["extensionsRequired"] = json!([ext]);
    // The color alpha is deliberately zero. Only the separate scalar
    // texture's alpha is allowed to influence the amount.
    for (name, color) in [("amount", [180, 212, 17, 128]), ("back", [255, 140, 92, 0])] {
        image::RgbaImage::from_pixel(80, 80, image::Rgba(color)).save(dir.join(format!("{name}.png")))?;
    }
    model["images"] = json!([{"uri":"back.png"},{"uri":"amount.png"}]);
    model["textures"] = json!([{"source":0},{"source":1}]);
    model["materials"] = json!([{
        "name":"Leaf","doubleSided":true,
        "pbrMetallicRoughness":{"metallicFactor":0.0,"baseColorFactor":[0.01,0.01,0.85,1.0]},
        "extensions":{(ext):{"diffuseTransmissionFactor":0.8,"diffuseTransmissionColorFactor":[1.0,0.5,0.0],
              "diffuseTransmissionTexture":{"index":1,"texCoord":1},"diffuseTransmissionColorTexture":{"index":0,"texCoord":1}}}
    }]);
    fs::write(dir.join("sheet.gltf"), serde_json::to_vec(&model)?)?;
    let mut scene = Scene::default();
    scene.environment.sun_azimuth = 15.;
    scene.environment.sun_altitude = 12.;
    scene.environment.sky_light = 0.02;
    scene.entities.push(Entity::new(11, "Thin sheet", Vec3::ZERO).with_mesh("sheet.gltf"));
    scene.camera.position = Vec3::new(0.5, 0.5, 0.92);
    scene.camera.aim(Vec3::new(0.5, 0.5, 0.));
    scene.save(&dir.join("Sheet.dream"))?;
    Ok((model, scene))
}

#[test]
fn required_thin_material_cooks_and_packs_both_textures() -> Result<()> {
    use dreamlight::{project, render, scene::*};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let (mut model, mut scene) = sheet(root)?;
    let entry = root.join("Sheet.dream");
    let package = root.join("Sheet.dlpak");
    let blocks = render::cook(&entry, Quality::High)?;
    assert_eq!(blocks.written, 1);
    project::pack_with_cache(&entry, &package, &blocks)?;
    let mount = project::unpack(&package)?;
    let dir = project::root_of(&mount.path);
    let data = assets::load(dir, "sheet.gltf")?;
    let mat = &data.parts[0].material;
    assert_eq!(mat.thin.as_ref().unwrap().amount, 0.8);
    assert_eq!(mat.maps.translucency, "back.png");
    assert_eq!(mat.maps.transmission_mask, "amount.png");
    assert!(dir.join("amount.png").is_file() && dir.join("back.png").is_file());
    assert_eq!(render::cook(&mount.path, Quality::High)?.written, 0);
    image::RgbaImage::from_pixel(80, 80, image::Rgba([0, 0, 0, 142])).save(root.join("amount.png"))?;
    assert_eq!(render::cook(&entry, Quality::High)?.written, 1);
    let mut invalid = ThinLayer::default();
    invalid.filter.x = 1.03;
    scene.entities[0].mesh.as_mut().unwrap().surface.thin = Some(invalid);
    assert!(scene.validate().is_err());
    for (key, bad) in [
        ("diffuseTransmissionTexture", json!({"index":1,"texCoord":0})),
        ("diffuseTransmissionTexture", json!({"index":2,"texCoord":1})),
        ("diffuseTransmissionColorFactor", json!([0.1, 1.1, 0.5])),
        ("diffuseTransmissionFactor", json!(-0.1)),
    ] {
        let field = &mut model["materials"][0]["extensions"]["KHR_materials_diffuse_transmission"][key];
        let before = std::mem::replace(field, bad);
        fs::write(root.join("sheet.gltf"), serde_json::to_vec(&model)?)?;
        assert!(assets::load(root, "sheet.gltf").is_err());
        model["materials"][0]["extensions"]["KHR_materials_diffuse_transmission"][key] = before;
    }
    model["extensionsRequired"] = json!(["unknown_compression"]);
    fs::write(root.join("sheet.gltf"), serde_json::to_vec(&model)?)?;
    assert!(assets::load(root, "sheet.gltf").is_err());
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan, DX12, or Metal device"]
fn backlight_color_and_weight_are_independent_of_coverage_and_orientation() -> Result<()> {
    use dreamlight::{
        editor::{Editor, studio::Offscreen},
        scene::*,
    };
    use glam::{Vec2, Vec3};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let (_, scene) = sheet(root)?;
    let mut app = Offscreen::new(Editor::new(root.join("Sheet.dream"), scene, false), [1152, 704])?;
    app.run(3)?;
    let center = Vec2::splat(0.5);
    let hit = app.studio.renderer.inspect(center)?;
    assert_eq!(hit.id, 11);
    assert!((hit.transmission - 0.4).abs() < 0.01);
    assert!(hit.transmission_color.unwrap().abs_diff_eq(Vec3::new(1., 0.1311, 0.), 0.006));
    assert_eq!(hit.emission, Vec3::ZERO);
    assert!(hit.radiance.x > 2. * hit.radiance.y && hit.radiance.x > 0.2, "{:?}", hit.radiance);
    // Keep the sun above the horizon and align the camera to it.
    let to_sun = app.studio.editor.scene.environment.to_sun();
    let p = Vec3::new(0.5, 0.5, 0.);
    app.studio.editor.camera.position = p - to_sun * 0.92;
    app.studio.editor.camera.aim(p);
    app.run(2)?;
    let aligned = app.studio.renderer.inspect(center)?;
    assert!(aligned.radiance.x > hit.radiance.x * 0.9, "{:?}", aligned.radiance);
    let cam = &mut app.studio.editor.camera;
    cam.position = Vec3::new(0.5, 0.5, -0.92);
    cam.aim(Vec3::new(0.5, 0.5, 0.));
    app.run(3)?;
    let front = app.studio.renderer.inspect(center)?;
    assert_eq!(front.id, hit.id);
    assert!(front.normal.dot(hit.normal) < -0.99);
    assert!(front.radiance.z > 2. * front.radiance.x, "{:?}", front.radiance);
    app.studio.editor.scene.entities[0].mesh.as_mut().unwrap().surface.thin =
        Some(ThinLayer { amount: 0., ..Default::default() });
    app.run(2)?;
    let disabled = app.studio.renderer.inspect(center)?;
    assert_eq!(disabled.transmission, 0.);
    assert!(disabled.transmission_color.is_none());
    assert!(disabled.radiance.z > front.radiance.z * 1.4);
    let surface = &mut app.studio.editor.scene.entities[0].mesh.as_mut().unwrap().surface;
    surface.thin = None;
    let emission = Vec3::new(0.1, 3.7, 23.);
    surface.emission = emission;
    app.run(2)?;
    let glowing = app.studio.renderer.inspect(center)?;
    assert!(glowing.transmission_color.unwrap().abs_diff_eq(hit.transmission_color.unwrap(), 0.007));
    assert!((glowing.emission / emission).abs_diff_eq(Vec3::ONE, 0.038));
    assert!(glowing.radiance.z > 22.);
    assert!((glowing.radiance.y - front.radiance.y - 3.7).abs() < 0.14);
    Ok(())
}
