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
