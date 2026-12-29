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
