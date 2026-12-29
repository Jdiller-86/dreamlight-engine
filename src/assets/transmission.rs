//! glTF diffuse transmission is independent of alpha coverage. The color
//! filter occupies RGB and the linear amount its own alpha channel.
use super::*;
const EXT: &str = "KHR_materials_diffuse_transmission";

pub(crate) fn open(path: &Path) -> Result<gltf::Gltf> {
    let file = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut model = gltf::Gltf::from_reader_without_validation(file)?;
    let mut doc = model.document.into_json();
    // The gltf crate exposes this extension as JSON but does not know
    // its schema. Validate the core document and every other requirement.
    doc.extensions_required.retain(|k| k != EXT);
    model.document = gltf::Document::from_json(doc)?;
    for m in model.document.materials() {
        if let Some(spec) = Spec::read(&m)? {
            for tex in spec.textures() {
                ensure!(
                    tex.index < model.document.textures().len(),
                    "Missing diffuse transmission texture {}",
                    tex.index
                );
            }
        }
    }
    Ok(model)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Image {
    index: usize,
    #[serde(default)]
    tex_coord: u32,
    extensions: Option<serde_json::Value>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    #[serde(default)]
    diffuse_transmission_factor: f32,
    diffuse_transmission_color_factor: Option<Vec3>,
    diffuse_transmission_texture: Option<Image>,
    diffuse_transmission_color_texture: Option<Image>,
}

impl Spec {
    fn read(m: &gltf::Material<'_>) -> Result<Option<Self>> {
        let Some(raw) = m.extension_value(EXT) else { return Ok(None) };
        let s: Spec = serde_json::from_value(raw.clone()).context("Invalid diffuse transmission")?;
        ensure!(s.params().valid(), "Invalid diffuse transmission factor or color");
        Ok(Some(s))
    }
    fn textures(&self) -> impl Iterator<Item = &Image> {
        self.diffuse_transmission_texture.iter().chain(self.diffuse_transmission_color_texture.iter())
    }
    fn params(&self) -> ThinLayer {
        ThinLayer {
            amount: self.diffuse_transmission_factor,
            filter: self.diffuse_transmission_color_factor.unwrap_or(Vec3::ONE),
        }
    }
}

pub(super) fn mappings(m: &gltf::Material<'_>, out: &mut Vec<UvMapping>) -> Result<()> {
    if let Some(spec) = Spec::read(m)? {
        for tex in spec.textures() {
            out.push(UvMapping::auxiliary(
                tex.tex_coord,
                tex.extensions.as_ref().and_then(|x| x.get("KHR_texture_transform")),
            )?);
        }
    }
    Ok(())
}

pub(super) fn load(
    m: &gltf::Material<'_>,
    doc: &gltf::Document,
    images: &[String],
    maps: &mut Maps,
) -> Result<Option<ThinLayer>> {
    let Some(spec) = Spec::read(m)? else { return Ok(None) };
    let path = |img: &Image| -> Result<String> {
        let index =
            doc.textures().nth(img.index).context("Missing diffuse transmission texture")?.source().index();
        images.get(index).cloned().context("Missing diffuse transmission image")
    };
    if let Some(tex) = &spec.diffuse_transmission_texture {
        maps.transmission_mask = path(tex)?;
    }
    if let Some(tex) = &spec.diffuse_transmission_color_texture {
        maps.translucency = path(tex)?;
    }
    Ok(Some(spec.params()))
}

pub(crate) const FILTERS: [&str; 3] = ["translucency.png", "translucency.jpg", "translucency.webp"];
