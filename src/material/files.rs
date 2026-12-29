//! The source document is the commit point. Write immutable texture sets
//! first so failed compiles, canceled edits and concurrent readers keep
//! seeing the previous complete material.
use super::*;
use crate::{
    assets::Maps,
    project,
    scene::{atomic_write, resolve},
};
use image::{GrayImage, ImageEncoder, RgbaImage, codecs::png::PngEncoder};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const VERSION: u32 = 1;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub version: u32,
    pub graph: Graph,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bake: Option<Receipt>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub maps: String,
    pub signature: String,
    pub inputs: BTreeMap<String, String>,
    pub alpha: bool,
}
fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}
fn input_hash(root: &Path, key: &str) -> Result<String> {
    Ok(digest(&fs::read(resolve(root, key)?)?))
}
fn graph_hash(graph: &Graph) -> Result<String> {
    Ok(digest(&serde_json::to_vec(graph)?))
}
fn writable(root: &Path, key: &str) -> Result<PathBuf> {
    project::portable(key)?;
    let root = root.canonicalize()?;
    let mut path = root.clone();
    for part in Path::new(key).parent().unwrap().components() {
        path.push(part);
        if !path.exists() {
            fs::create_dir(&path)?;
        }
        ensure!(path.canonicalize()?.starts_with(&root), "Output leaves the project");
    }
    path.push(Path::new(key).file_name().context("Choose a file")?);
    ensure!(!path.is_symlink(), "Choose an ordinary file for the surface");
    Ok(path)
}
fn output_root(id: &str) -> Result<String> {
    ensure!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()), "Invalid baked surface identifier");
    Ok(format!("assets/baked.dlmaps/{id}"))
}
fn png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut data = vec![];
    // Alpha and height are separate maps. Omitting their duplicate copies
    // also lets ordinary image tools display the diffuse and ARM maps.
    let rgb = image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b, _] = img.get_pixel(x, y).0;
        image::Rgb([r, g, b])
    });
    PngEncoder::new(&mut data).write_image(&rgb, img.width(), img.height(), image::ExtendedColorType::Rgb8)?;
    Ok(data)
}
fn channel(img: &RgbaImage, n: usize) -> Result<Vec<u8>> {
    let pixels = GrayImage::from_fn(img.width(), img.height(), |x, y| image::Luma([img.get_pixel(x, y)[n]]));
    let mut data = vec![];
    PngEncoder::new(&mut data).write_image(&pixels, img.width(), img.height(), image::ExtendedColorType::L8)?;
    Ok(data)
}
impl Document {
    pub fn draft(graph: Graph) -> Self {
        Self { version: VERSION, graph, bake: None }
    }
    pub fn read(root: &Path, key: &str) -> Result<Self> {
        ensure!(project::ext(key) == "dlgraph", "Expected a .dlgraph file");
        let path = resolve(root, key)?;
        ensure!(path.metadata()?.len() < 4 * 1024 * 1024, "Surface file is too large");
        let doc: Self = serde_json::from_slice(&fs::read(path)?).with_context(|| format!("Read {key}"))?;
        ensure!(doc.version == VERSION, "Unsupported surface file version {}", doc.version);
        doc.graph.validate()?;
        Ok(doc)
    }
    fn receipt(&self) -> Result<&Receipt> {
        let r = self.bake.as_ref().context("Bake this surface before applying it")?;
        ensure!(r.signature == graph_hash(&self.graph)?, "The graph has changed. Bake it again before use.");
        Ok(r)
    }
    /// Publish the graph and baked maps together. The playable renderer only
    /// needs the resulting ordinary maps. No scene-supplied shader is run.
    pub fn publish(baker: &mut Baker, root: &Path, key: &str, graph: &Graph) -> Result<Self> {
        ensure!(project::ext(key) == "dlgraph", "Save as a .dlgraph file");
        let path = writable(root, key)?;
        if path.exists() {
            Self::read(root, key)?;
        }
        let program = Program::compile(root, key, graph, None)?;
        let inputs = program
            .dependencies
            .iter()
            .map(|s| Ok((s.clone(), input_hash(root, s)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        // A project may have been checked out with preserved file timestamps.
        // Never publish an older preview cached for the same path.
        baker.reset_inputs();
        let images = baker.raster(root, graph, &program, graph.side)?;
        let mut files = vec![
            ("diff", png(&images.color)?),
            ("normal", png(&images.normal)?),
            ("arm", png(&images.armh)?),
            ("height", channel(&images.armh, 3)?),
        ];
        if program.alpha {
            files.push(("alpha", channel(&images.color, 3)?));
        }
        let mut hash = blake3::Hasher::new();
        for (name, data) in &files {
            hash.update(name.as_bytes()).update(data);
        }
        let maps = hash.finalize().to_hex()[..32].to_owned();
        let output = output_root(&maps)?;
        for (name, data) in files {
            let image = writable(root, &format!("{output}/{name}.png"))?;
            if !image.exists() || fs::read(&image)? != data {
                atomic_write(&image, &data)?;
            }
        }
        for (file, hash) in &inputs {
            ensure!(
                input_hash(root, file)? == *hash,
                "{file} changed during bake. Retry to use the new version."
            );
        }
        let receipt = Receipt { maps, signature: graph_hash(graph)?, inputs, alpha: program.alpha };
        let doc = Self { version: VERSION, graph: graph.clone(), bake: Some(receipt) };
        let mut bytes = serde_json::to_vec_pretty(&doc)?;
        bytes.push(b'\n');
        atomic_write(&path, &bytes)?;
        Ok(doc)
    }
}
pub fn maps(root: &Path, key: &str) -> Result<Maps> {
    let doc = Document::read(root, key)?;
    let r = doc.receipt()?;
    let dir = output_root(&r.maps)?;
    let file = |name: &str| format!("{dir}/{name}.png");
    Ok(Maps {
        base: file("diff"),
        normal: file("normal"),
        arm: file("arm"),
        ao: file("arm"),
        height: file("height"),
        opacity: if r.alpha { file("alpha") } else { String::new() },
        ..Default::default()
    })
}
pub fn dependencies(root: &Path, key: &str) -> Result<Vec<String>> {
    let doc = Document::read(root, key)?;
    let r = doc.receipt()?;
    let program = Program::compile(root, key, &doc.graph, None)?;
    ensure!(
        program.dependencies.iter().eq(r.inputs.keys()),
        "The inputs of {key} have changed. Bake it again."
    );
    for (name, digest) in &r.inputs {
        ensure!(input_hash(root, name)? == *digest, "{name} changed. Bake {key} again.");
    }
    Ok(program.dependencies.into_iter().collect())
}
