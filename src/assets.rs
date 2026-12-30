//! Project-local glTF 2.0 and GLB import, including embedded textures and skeletal clips.
use crate::{
    animation::*,
    geometry::{self, Bounds, Geometry, Vertex},
    scene::*,
};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use glam::{Mat4, Quat, Vec3, Vec4};
use gltf::animation::util::ReadOutputs;
use rayon::prelude::*;
use std::{collections::HashMap, path::Path, sync::Arc};

#[derive(Default, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Maps {
    pub base: String,
    pub normal: String,
    pub arm: String,
    pub ao: String,
    pub opacity: String,
    pub emissive: String,
    pub translucency: String,
    pub transmission_mask: String,
    pub height: String,
    /// Fraction of the occlusion channel to mix toward unoccluded white.
    pub occlusion_lift: u8,
}
impl Maps {
    pub fn from_path(root: &Path, key: &str) -> Result<Self> {
        if key.is_empty() {
            return Ok(Self::default());
        }
        if crate::project::ext(key) == "dlgraph" {
            return crate::material::maps(root, key);
        }
        let path = resolve(root, key)?;
        if path.is_file() {
            return Ok(Self { base: key.into(), ..Default::default() });
        }
        let get = |name: &str| {
            ["jpg", "png", "webp", "tga", "jpeg"]
                .into_iter()
                .map(|e| format!("{key}/{name}.{e}"))
                .find(|p| root.join(p).is_file())
                .unwrap_or_default()
        };
        let mut maps = Self {
            base: get("diff"),
            normal: get("normal"),
            arm: get("arm"),
            ao: get("ao"),
            opacity: get("alpha"),
            emissive: get("emissive"),
            translucency: get("translucency"),
            transmission_mask: get("transmission"),
            height: get("height"),
            occlusion_lift: 0,
        };
        if maps.ao.is_empty() {
            maps.ao = maps.arm.clone();
        }
        ensure!(!maps.base.is_empty(), "No diff image in {key}");
        Ok(maps)
    }
}
#[derive(Clone, Debug)]
pub struct Material {
    pub slot: Arc<str>,
    pub bark: Option<f32>,
    pub rind_map: Arc<str>,
    pub debris: Option<Debris>,
    pub core: Option<Core>,
    pub maps: Maps,
    pub base: Vec4,
    pub rough: f32,
    pub metal: f32,
    pub emission: Vec3,
    pub cutoff: f32,
    pub blend: bool,
    pub normal: f32,
    pub transmission: f32,
    pub thin: Option<ThinLayer>,
    pub wind: f32,
    pub unlit: bool,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            slot: Arc::from(""),
            bark: None,
            rind_map: Arc::from(""),
            debris: None,
            core: None,
            maps: Maps::default(),
            base: Vec4::ONE,
            rough: 0.68,
            metal: 0.,
            emission: Vec3::ZERO,
            cutoff: 0.,
            blend: false,
            normal: 1.,
            transmission: 0.,
            thin: None,
            wind: 0.,
            unlit: false,
        }
    }
}
pub struct Part {
    pub geometry: Arc<Geometry>,
    pub material: Material,
    pub mesh: usize,
    pub node: usize,
    pub skin: Option<usize>,
}
#[derive(Default)]
pub struct Model {
    pub parts: Vec<Part>,
    pub rig: Rig,
    pub rest: Vec<Mat4>,
    pub variants: bool,
    pub embedded: HashMap<String, Vec<u8>>,
}
impl Model {
    pub fn parts_for(&self, index: i32) -> impl Iterator<Item = &Part> {
        let part = if self.variants { index.max(0) } else { index };
        self.parts.iter().filter(move |p| part < 0 || p.mesh == part as usize)
    }
    pub fn bounds(&self, index: i32) -> Bounds {
        let mut b = Bounds::default();
        for part in self.parts_for(index) {
            let m = if index < 0 { self.rest[part.node] } else { Mat4::IDENTITY };
            let a = part.geometry.bounds().transform(m);
            b.add(a.min);
            b.add(a.max);
        }
        b
    }
}
fn cover_material(kind: Debris) -> Material {
    Material {
        rough: 0.81,
        // A flare shares its host's fluted bark shading. Its
        // vertex colors encode occlusion, with a fallback for
        // recipes used in a project without scanned materials.
        base: if kind == Debris::Flare { Vec4::new(0.174, 0.085, 0.041, 1.) } else { Vec4::ONE },
        bark: (kind == Debris::Flare).then_some(0.74),
        debris: (kind != Debris::Flare).then_some(kind),
        transmission: match kind {
            Debris::Leaves => 0.18,
            Debris::Moss => 0.21,
            _ => 0.,
        },
        ..Default::default()
    }
}

/// Build exactly one sample for a live recipe preview. It uses the same
/// geometry and surface as a saved asset and has no dependency on a path.
pub(crate) fn cover_sample(recipe: &Litter, variant: u32) -> Model {
    Model {
        rest: vec![Mat4::IDENTITY],
        parts: vec![Part {
            geometry: Arc::new(geometry::ground_cover(recipe, variant)),
            material: cover_material(recipe.kind),
            mesh: 0,
            node: 0,
            skin: None,
        }],
        ..Default::default()
    }
}

fn builtin(root: &Path, key: &str) -> Result<Model> {
    let mut model = Model { rest: vec![Mat4::IDENTITY], ..Default::default() };
    model.rig.names.push(key.to_owned());
    model.rig.base.push(Local::default());
    model.rig.parents.push(None);
    model.rig.order.push(0);
    let mut add = |g: Geometry, material: Material, mesh: usize| {
        model.parts.push(Part { geometry: Arc::new(g), material, mesh, node: 0, skin: None })
    };
    if matches!(key, "conifer" | "bush") {
        let shrub = key == "bush";
        let optional = |name: &str| -> Result<Maps> {
            let path = format!("assets/materials/{name}");
            if root.join(&path).exists() { Maps::from_path(root, &path) } else { Ok(Maps::default()) }
        };
        let bark = optional(if shrub { "knotted_pine_bark" } else { "metasequoia_bark" })?;
        let twigs = optional("fir_tree_01")?;
        for i in 0..3 {
            let [wood, leaves] = geometry::conifer(45 + i * 861, shrub);
            let brown = if bark.base.is_empty() { Vec4::new(0.21, 0.11, 0.063, 1.) } else { Vec4::ONE };
            let green = if twigs.base.is_empty() { Vec4::new(0.055, 0.16, 0.018, 1.) } else { Vec4::ONE };
            add(
                wood,
                Material { maps: bark.clone(), base: brown, rough: 1., ..Default::default() },
                i as usize,
            );
            add(
                leaves,
                Material {
                    maps: twigs.clone(),
                    base: green,
                    rough: 1.,
                    cutoff: 0.31,
                    transmission: 0.65,
                    wind: 0.4,
                    ..Default::default()
                },
                i as usize,
            );
        }
        model.variants = true;
    } else if matches!(key, "redwood" | "snag") || crate::project::ext(key) == "tree" {
        let species = Species::load(root, key)?;
        let read = |dir: &str, optional: bool| -> Result<Maps> {
            if !optional || root.join(dir).is_dir() { Maps::from_path(root, dir) } else { Ok(Maps::default()) }
        };
        let sprays = read(species.spray_key(), species.sprays.is_empty())?;
        // Decode the low-frequency shape once, before dispatching all variants.
        // The same scan supplies the full-resolution detail in the fragment pass.
        let rind = if species.rind_map.is_empty() {
            None
        } else {
            let maps = Maps::from_path(root, &species.rind_map)?;
            if maps.height.is_empty() {
                None
            } else {
                let height = image::open(resolve(root, &maps.height)?)?.into_luma8();
                Some(geometry::Relief::new(&height))
            }
        };
        let families: Vec<_> = (0..species.variants)
            .into_par_iter()
            .map(|i| geometry::grow_with_relief(&species, species.seed_at(i), rind.as_ref()))
            .collect();
        for (i, [wood, arms, needles]) in families.into_iter().enumerate() {
            let maps = read(species.bark_key(i as u32), species.bark.is_empty())?;
            let base = if maps.base.is_empty() { Vec4::new(0.19, 0.087, 0.04, 1.) } else { Vec4::ONE };
            let bark = Material { base, maps, rough: 1., bark: Some(species.moss), ..Default::default() };
            add(
                wood,
                Material { slot: "Bark".into(), rind_map: species.rind_map.as_str().into(), ..bark.clone() },
                i,
            );
            if !arms.indices.is_empty() {
                let wind = species.wind;
                add(arms, Material { slot: "Branches".into(), bark: None, wind, ..bark }, i);
            }
            if !needles.indices.is_empty() {
                let bare = sprays.base.is_empty();
                let tint = if bare { Vec3::new(0.041, 0.114, 0.03) * species.tint } else { species.tint };
                add(
                    needles,
                    Material {
                        slot: "Needles".into(),
                        maps: sprays.clone(),
                        base: tint.extend(1.),
                        rough: 1.,
                        cutoff: if bare { 0. } else { 0.345 },
                        transmission: 0.65,
                        wind: species.wind,
                        ..Default::default()
                    },
                    i,
                );
            }
        }
        model.variants = true;
    } else if Litter::from_key(key).is_some() || crate::project::ext(key) == "litter" {
        let recipe = Litter::load(root, key)?;
        for i in 0..recipe.variants {
            add(geometry::ground_cover(&recipe, i), cover_material(recipe.kind), i as usize);
        }
        model.variants = true;
    } else if key == "grass" {
        for i in 0..3 {
            add(
                geometry::grass(641 + i * 37),
                Material {
                    base: Vec4::new(0.24, 0.31, 0.10, 1.),
                    transmission: 0.55,
                    wind: 0.55,
                    ..Default::default()
                },
                i as usize,
            );
        }
        model.variants = true;
    } else {
        ensure!(geometry::BUILTINS.contains(&key), "Unknown primitive {key}");
        add(geometry::primitive(key), Material::default(), 0);
    }
    Ok(model)
}
fn parse_data(uri: &str) -> Result<Vec<u8>> {
    let (mime, data) = uri.split_once(',').context("Incomplete data URI")?;
    ensure!(mime.ends_with(";base64"), "Only base64 data URIs are supported");
    Ok(STANDARD.decode(data)?)
}
fn relative_uri(root: &Path, source: &str, uri: &str) -> Result<String> {
    let uri = urlencoding::decode(uri)?;
    let local = Path::new(source).parent().unwrap_or(Path::new("")).join(uri.as_ref());
    let key = local.to_string_lossy().replace('\\', "/");
    let path = resolve(root, &key)?;
    ensure!(path.is_file(), "Expected file {key}");
    Ok(key)
}
pub fn load(root: &Path, source: &str) -> Result<Model> {
    if geometry::BUILTINS.contains(&source) || matches!(crate::project::ext(source).as_str(), "tree" | "litter")
    {
        return builtin(root, source);
    }
    load_gltf(root, source).with_context(|| format!("Importing {source}"))
}
pub mod coverage;
pub(crate) mod transmission;
#[derive(Debug, Clone, Copy, PartialEq)]
struct UvMapping {
    channel: u32,
    scale: glam::Vec2,
    offset: glam::Vec2,
    rotation: f32,
}
impl UvMapping {
    fn plain(channel: u32) -> Self {
        Self { channel, scale: glam::Vec2::ONE, offset: glam::Vec2::ZERO, rotation: 0. }
    }
    fn map(self, uv: [f32; 2]) -> [f32; 2] {
        (self.offset + glam::Mat2::from_angle(self.rotation) * (self.scale * glam::Vec2::from(uv))).into()
    }
    fn info(info: gltf::texture::Info<'_>) -> Self {
        let coord = info.tex_coord();
        if let Some(x) = info.texture_transform() {
            Self {
                channel: x.tex_coord().unwrap_or(coord),
                scale: x.scale().into(),
                offset: x.offset().into(),
                rotation: x.rotation(),
            }
        } else {
            Self::plain(coord)
        }
    }
    fn auxiliary(channel: u32, raw: Option<&serde_json::Value>) -> Result<Self> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Transform {
            tex_coord: Option<u32>,
            scale: Option<glam::Vec2>,
            offset: Option<glam::Vec2>,
            rotation: Option<f32>,
        }
        let Some(v) = raw else { return Ok(Self::plain(channel)) };
        let k: Transform = serde_json::from_value(v.clone())?;
        Ok(Self {
            channel: k.tex_coord.unwrap_or(channel),
            scale: k.scale.unwrap_or(glam::Vec2::ONE),
            offset: k.offset.unwrap_or(glam::Vec2::ZERO),
            rotation: k.rotation.unwrap_or(0.),
        })
    }
    fn material(m: &gltf::Material<'_>) -> Result<Self> {
        let p = m.pbr_metallic_roughness();
        let mut mappings = vec![];
        for map in
            [p.base_color_texture(), p.metallic_roughness_texture(), m.emissive_texture()].into_iter().flatten()
        {
            mappings.push(Self::info(map));
        }
        if let Some(map) = m.normal_texture() {
            mappings.push(Self::auxiliary(map.tex_coord(), map.extension_value("KHR_texture_transform"))?);
        }
        if let Some(map) = m.occlusion_texture() {
            mappings.push(Self::auxiliary(map.tex_coord(), map.extension_value("KHR_texture_transform"))?);
        }
        transmission::mappings(m, &mut mappings)?;
        let mapping = mappings.first().copied().unwrap_or(Self::plain(0));
        ensure!(
            mapping.scale.is_finite() && mapping.offset.is_finite() && mapping.rotation.is_finite(),
            "Invalid UV transform"
        );
        ensure!(
            mappings.iter().all(|m| *m == mapping),
            "Material {:?} uses different texture coordinates per map. Bake its maps to one shared UV layout.",
            m.name().unwrap_or("Default")
        );
        Ok(mapping)
    }
}

/// Optional glTF primitive extras. Each accessor is an alternate triangle
/// list over the primitive's own vertices. Other readers draw the base mesh.
fn authored_lods(
    primitive: &gltf::Primitive<'_>,
    doc: &gltf::Document,
    buffers: &[Vec<u8>],
    g: &mut Geometry,
) -> Result<()> {
    use gltf::accessor::{DataType, Dimensions, Iter};
    let Some(raw) = primitive.extras() else { return Ok(()) };
    let extra: serde_json::Value = serde_json::from_str(raw.get())?;
    let Some(references) = extra.get("dreamlight_lods") else { return Ok(()) };
    let entries = references.as_array().context("Expected an array of LOD accessor indices")?;
    ensure!((1..=2).contains(&entries.len()), "Only 1 or 2 alternate LODs are supported");
    let mut previous = g.indices.len();
    for (i, number) in entries.iter().enumerate() {
        let index =
            number.as_u64().and_then(|v| usize::try_from(v).ok()).context("Invalid LOD accessor index")?;
        let a = doc.accessors().nth(index).context("LOD accessor is missing")?;
        ensure!(
            a.dimensions() == Dimensions::Scalar
                && !a.normalized()
                && a.count() >= 3
                && a.count().is_multiple_of(3)
                && a.count() <= previous,
            "Expected a smaller triangle list for LOD {}",
            i + 1
        );
        let bytes = |b: gltf::Buffer<'_>| Some(buffers[b.index()].as_slice());
        let indices: Vec<u32> = match a.data_type() {
            DataType::U8 => Iter::<u8>::new(a, bytes).context("Truncated LOD")?.map(u32::from).collect(),
            DataType::U16 => Iter::<u16>::new(a, bytes).context("Truncated LOD")?.map(u32::from).collect(),
            DataType::U32 => Iter::<u32>::new(a, bytes).context("Truncated LOD")?.collect(),
            _ => bail!("LOD indices must be unsigned integers"),
        };
        ensure!(indices.iter().all(|&j| (j as usize) < g.vertices.len()), "LOD references a missing vertex");
        previous = indices.len();
        g.lods[i] = meshopt::optimize_vertex_cache(&indices, g.vertices.len());
    }
    // With just one alternate, keep its coverage at the next distance too.
    if entries.len() == 1 {
        g.lods[1] = g.lods[0].clone();
    }
    Ok(())
}

fn gltf_buffers(root: &Path, source: &str) -> Result<(gltf::Document, Vec<Vec<u8>>)> {
    let path = resolve(root, source)?;
    let gltf::Gltf { document: doc, mut blob } = transmission::open(&path)?;
    let mut buffers = vec![];
    for buffer in doc.buffers() {
        let data = match buffer.source() {
            gltf::buffer::Source::Bin => blob.take().context("Missing binary chunk")?,
            gltf::buffer::Source::Uri(uri) if uri.starts_with("data:") => parse_data(uri)?,
            gltf::buffer::Source::Uri(uri) => std::fs::read(resolve(root, &relative_uri(root, source, uri)?)?)?,
        };
        ensure!(data.len() >= buffer.length(), "Buffer {} is truncated", buffer.index());
        buffers.push(data);
    }
    for view in doc.views() {
        ensure!(
            view.offset()
                .checked_add(view.length())
                .is_some_and(|end| end <= buffers[view.buffer().index()].len()),
            "Buffer view exceeds its file"
        );
    }
    Ok((doc, buffers))
}
fn load_gltf(root: &Path, source: &str) -> Result<Model> {
    let (doc, buffers) = gltf_buffers(root, source)?;
    let bytes = |b: gltf::Buffer<'_>| Some(buffers[b.index()].as_slice());
    let mut model = Model::default();
    let mut images = Vec::new();
    for image in doc.images() {
        let id = format!("@{source}/{}", image.index());
        let name = match image.source() {
            gltf::image::Source::View { view, .. } => {
                let data = &buffers[view.buffer().index()][view.offset()..view.offset() + view.length()];
                model.embedded.insert(id.clone(), data.to_vec());
                id
            }
            gltf::image::Source::Uri { uri, .. } if uri.starts_with("data:") => {
                model.embedded.insert(id.clone(), parse_data(uri)?);
                id
            }
            gltf::image::Source::Uri { uri, .. } => relative_uri(root, source, uri)?,
        };
        images.push(name);
    }
    let sidecar = Path::new(source).with_file_name("alpha.png").to_string_lossy().replace('\\', "/");
    // Named glTF slots survive reordering on export. Disambiguate duplicate
    // names and give unnamed materials an addressable fallback.
    let mut used = std::collections::HashSet::new();
    let mut slots = vec![];
    for m in doc.materials() {
        let n = slots.len() + 1;
        let name = m.name().unwrap_or("").trim();
        let mut key = if name.is_empty() { format!("Material {n}") } else { name.to_owned() };
        while !used.insert(key.clone()) {
            key.push_str(&format!(" ({n})"));
        }
        slots.push(Arc::<str>::from(key));
    }
    let mut fallback = "Default material".to_string();
    while used.contains(&fallback) {
        fallback.push_str(" (default)");
    }
    let fallback = Arc::<str>::from(fallback);
    let filter = transmission::FILTERS
        .iter()
        .map(|f| Path::new(source).with_file_name(f))
        .find(|f| root.join(f).is_file());
    let make_mat = |m: gltf::Material<'_>| -> Result<Material> {
        let p = m.pbr_metallic_roughness();
        let tex = |t: gltf::Texture<'_>| images[t.source().index()].clone();
        let mut maps = Maps {
            base: p.base_color_texture().map(|t| tex(t.texture())).unwrap_or_default(),
            normal: m.normal_texture().map(|t| tex(t.texture())).unwrap_or_default(),
            arm: p.metallic_roughness_texture().map(|t| tex(t.texture())).unwrap_or_default(),
            ao: m.occlusion_texture().map(|t| tex(t.texture())).unwrap_or_default(),
            occlusion_lift: m.occlusion_texture().map_or(0, |t| ((1. - t.strength()) * 255.).round() as u8),
            emissive: m.emissive_texture().map(|t| tex(t.texture())).unwrap_or_default(),
            ..Default::default()
        };
        // glTF metallic-roughness uses only G and B. An absent occlusion
        // binding means full visibility, even if the file is named "_arm_".
        let cutoff = match m.alpha_mode() {
            gltf::material::AlphaMode::Opaque => 0.,
            gltf::material::AlphaMode::Mask => m.alpha_cutoff().unwrap_or(0.5),
            gltf::material::AlphaMode::Blend => 0.35,
        };
        if cutoff > 0. && root.join(&sidecar).is_file() {
            maps.opacity = sidecar.clone();
        }
        // A separate silhouette map identifies vegetation card sets.
        // Keep them alpha-tested even when the source exporter wrote BLEND.
        let blend = m.alpha_mode() == gltf::material::AlphaMode::Blend && maps.opacity.is_empty();
        let mut thin = transmission::load(&m, &doc, &images, &mut maps)?;
        if cutoff > 0.
            && thin.is_none()
            && let Some(path) = &filter
        {
            maps.translucency = path.to_string_lossy().replace('\\', "/");
            thin = Some(ThinLayer::default());
        }
        Ok(Material {
            thin,
            blend,
            slot: m.index().map_or_else(|| fallback.clone(), |i| slots[i].clone()),
            bark: None,
            rind_map: Arc::from(""),
            debris: None,
            core: None,
            maps,
            base: p.base_color_factor().into(),
            rough: p.roughness_factor(),
            metal: p.metallic_factor(),
            emission: Vec3::from(m.emissive_factor()) * m.emissive_strength().unwrap_or(1.),
            cutoff,
            normal: m.normal_texture().map(|n| n.scale()).unwrap_or(1.),
            unlit: m.unlit(),
            transmission: if cutoff > 0. && (source.contains("noble_fir") || source.contains("hazel_tree")) {
                0.68
            } else {
                0.
            },
            wind: if cutoff > 0. && (source.contains("noble_fir") || source.contains("hazel_tree")) {
                0.21
            } else {
                0.
            },
        })
    };
    let rig = &mut model.rig;
    rig.parents = vec![None; doc.nodes().len()];
    for node in doc.nodes() {
        rig.names.push(
            node.name()
                .filter(|n| !n.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Joint {}", node.index())),
        );
        let (t, q, s) = node.transform().decomposed();
        rig.base.push(Local {
            translation: t.into(),
            rotation: Quat::from_array(q).normalize(),
            scale: s.into(),
        });
        for c in node.children() {
            rig.parents[c.index()] = Some(node.index());
        }
    }
    let mut stack: Vec<_> = doc.nodes().filter(|n| rig.parents[n.index()].is_none()).collect();
    while let Some(node) = stack.pop() {
        rig.order.push(node.index());
        ensure!(rig.order.len() <= rig.base.len(), "Invalid node graph");
        stack.extend(node.children());
    }
    ensure!(rig.order.len() == rig.base.len(), "Cyclic node graph");
    model.rest = rig.globals(&rig.base);
    for skin in doc.skins() {
        let joints: Vec<_> = skin.joints().map(|n| n.index()).collect();
        let inverse_bind = match skin.reader(bytes).read_inverse_bind_matrices() {
            Some(m) => m.map(|v| Mat4::from_cols_array_2d(&v)).collect(),
            None => vec![Mat4::IDENTITY; joints.len()],
        };
        ensure!(joints.len() == inverse_bind.len() && !joints.is_empty(), "Skin has invalid bind matrices");
        rig.skins.push(Skin { joints, inverse_bind });
    }
    for a in doc.animations() {
        let mut clip = Clip {
            name: a.name().map(str::to_owned).unwrap_or_else(|| format!("Clip {}", a.index() + 1)),
            ..Default::default()
        };
        for ch in a.channels() {
            let reader = ch.reader(bytes);
            let times: Vec<_> = reader.read_inputs().context("Missing key times")?.collect();
            ensure!(!times.is_empty() && times.windows(2).all(|w| w[1] > w[0]), "Unordered animation times");
            let (property, values): (Property, Vec<Vec4>) =
                match reader.read_outputs().context("Missing key values")? {
                    ReadOutputs::Translations(x) => {
                        (Property::Translation, x.map(|v| Vec3::from(v).extend(0.)).collect())
                    }
                    ReadOutputs::Scales(x) => (Property::Scale, x.map(|v| Vec3::from(v).extend(0.)).collect()),
                    ReadOutputs::Rotations(x) => (Property::Rotation, x.into_f32().map(Vec4::from).collect()),
                    ReadOutputs::MorphTargetWeights(_) => continue,
                };
            let interpolation = match ch.sampler().interpolation() {
                gltf::animation::Interpolation::Step => Interpolation::Step,
                gltf::animation::Interpolation::Linear => Interpolation::Linear,
                gltf::animation::Interpolation::CubicSpline => Interpolation::Cubic,
            };
            let factor = if interpolation == Interpolation::Cubic { 3 } else { 1 };
            ensure!(values.len() == times.len() * factor, "Wrong animation channel size");
            clip.duration = clip.duration.max(*times.last().unwrap());
            clip.channels.push(Channel {
                node: ch.target().node().index(),
                property,
                interpolation,
                times,
                values,
            });
        }
        rig.clips.push(clip);
    }
    let mut active = vec![false; rig.base.len()];
    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        let mut nodes: Vec<_> = scene.nodes().collect();
        while let Some(n) = nodes.pop() {
            if active[n.index()] {
                continue;
            }
            active[n.index()] = true;
            nodes.extend(n.children());
        }
    } else {
        active.fill(true);
    }
    let mut sources = vec![];
    for mesh in doc.meshes() {
        for p in mesh.primitives() {
            ensure!(p.mode() == gltf::mesh::Mode::Triangles, "Only triangle meshes are supported");
            let reader = p.reader(bytes);
            let mut g = Geometry {
                vertices: reader
                    .read_positions()
                    .context("Missing positions")?
                    .map(|position| Vertex { position, ..bytemuck::Zeroable::zeroed() })
                    .collect(),
                ..Default::default()
            };
            for v in &mut g.vertices {
                v.color = [1.; 4];
            }
            if let Some(norm) = reader.read_normals() {
                for (v, n) in g.vertices.iter_mut().zip(norm) {
                    v.normal = n;
                }
            }
            let mapping = UvMapping::material(&p.material())?;
            // The authored tangent frame describes the original UV axes.
            // Mirroring, rotation or another set requires new tangents.
            if mapping.channel == 0
                && mapping.rotation == 0.
                && mapping.scale.min_element() > 0.
                && let Some(tan) = reader.read_tangents()
            {
                for (v, t) in g.vertices.iter_mut().zip(tan) {
                    v.tangent = t;
                }
            }
            if let Some(uv) = reader.read_tex_coords(mapping.channel) {
                for (v, t) in g.vertices.iter_mut().zip(uv.into_f32()) {
                    v.uv = mapping.map(t);
                    ensure!(glam::Vec2::from(v.uv).is_finite(), "Invalid UV coordinates");
                }
            } else {
                ensure!(mapping.channel == 0, "Missing TEXCOORD_{}", mapping.channel);
            }
            if let Some(cl) = reader.read_colors(0) {
                for (v, c) in g.vertices.iter_mut().zip(cl.into_rgba_f32()) {
                    v.color = c;
                }
            }
            if let Some(j) = reader.read_joints(0) {
                for (v, i) in g.vertices.iter_mut().zip(j.into_u16()) {
                    v.joints = i;
                }
            }
            if let Some(w) = reader.read_weights(0) {
                for (v, c) in g.vertices.iter_mut().zip(w.into_f32()) {
                    v.weights = c;
                }
            }
            g.indices = reader
                .read_indices()
                .map(|v| v.into_u32().collect())
                .unwrap_or_else(|| (0..g.vertices.len() as u32).collect());
            ensure!(
                g.indices.len() >= 3
                    && g.indices.len().is_multiple_of(3)
                    && g.indices.iter().all(|&i| (i as usize) < g.vertices.len()),
                "Invalid triangle indices"
            );
            ensure!(g.vertices.iter().all(|v| v.p().is_finite()), "Invalid mesh positions");
            authored_lods(&p, &doc, &buffers, &mut g)?;
            sources.push((mesh.index(), g, make_mat(p.material())?));
        }
    }
    let cooked: Vec<_> = sources
        .into_par_iter()
        .map(|(i, mut g, mat)| {
            g.finish(false);
            (i, Arc::new(g), mat)
        })
        .collect();
    for node in doc.nodes().filter(|n| active[n.index()]) {
        if let Some(mesh) = node.mesh() {
            let skin = node.skin().map(|s| s.index());
            for (i, g, mat) in cooked.iter().filter(|(i, _, _)| *i == mesh.index()) {
                if let Some(s) = skin {
                    ensure!(
                        g.vertices
                            .iter()
                            .all(|v| v.joints.iter().all(|&j| (j as usize) < rig.skins[s].joints.len())),
                        "Joint outside skin"
                    );
                }
                model.parts.push(Part {
                    geometry: g.clone(),
                    material: mat.clone(),
                    mesh: *i,
                    node: node.index(),
                    skin,
                });
            }
        }
    }
    if model.parts.is_empty() {
        bail!("Model has no visible mesh");
    }
    Ok(model)
}

pub fn read_surface(root: &Path, mesh: &Mesh) -> Result<Surface> {
    read_binding(root, &mesh.material, &mesh.surface)
}
pub fn read_binding(root: &Path, material: &str, local: &Surface) -> Result<Surface> {
    if material.is_empty() {
        return Ok(local.clone());
    }
    let path = resolve(root, material)?;
    let s: Surface = serde_json::from_slice(&std::fs::read(path)?)?;
    ensure!(s.thin.as_ref().is_none_or(ThinLayer::valid), "Invalid diffuse transmission in {material}");
    ensure!(s.coating.as_ref().is_none_or(crate::scene::Coating::valid), "Invalid coating in {material}");
    Ok(s)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_living_scan_collection() {
        let m = load(Path::new("projects/Stillwater"), "assets/models/fern_02/fern_02.gltf").unwrap();
        assert_eq!(m.parts_for(-1).count(), 4);
        assert_eq!(m.parts_for(1).count(), 1);
        assert!(m.parts[0].material.maps.opacity.ends_with("alpha.png"));
        assert!(m.bounds(1).center().x.abs() < 0.2);
    }
}
