//! Project measured foliage coverage onto the ground. The authoring pass
//! samples the original mesh and its cutouts. The runtime only needs a map.
mod density;
use crate::{
    assets::{self, Maps, Model, Part},
    ecology, project,
    scene::*,
    terrain::{self, Field},
};
use anyhow::{Context, Result, ensure};
use density::Deposit;
use glam::{Mat4, Vec2, Vec3};
use image::{DynamicImage, ImageBuffer, Luma};
use rayon::prelude::*;
use serde::Serialize;
use std::{collections::HashMap, io::Cursor, path::Path, sync::Arc};

pub fn paths(t: &Terrain) -> impl Iterator<Item = &str> {
    t.biomes
        .iter()
        .filter(|b| matches!(b.domain, Domain::Canopy | Domain::Image) && !b.cover.image.is_empty())
        .map(|b| b.cover.image.as_str())
}
pub(crate) fn read_maps(t: &Terrain, root: &Path) -> Result<HashMap<String, Arc<Vec<f32>>>> {
    let mut maps = HashMap::new();
    let side = t.resolution + 1;
    for path in paths(t) {
        if maps.contains_key(path) {
            continue;
        }
        let src = image::open(resolve(root, path)?)
            .with_context(|| format!("Reading coverage mask {path}"))?
            .into_luma16();
        let mask = if src.dimensions() == (side, side) {
            src
        } else {
            image::imageops::resize(&src, side, side, image::imageops::FilterType::Triangle)
        };
        let cells = mask.into_raw().into_iter().map(|q| q as f32 / 65535.).collect();
        maps.insert(path.to_owned(), Arc::new(cells));
    }
    Ok(maps)
}

#[derive(Serialize, Debug)]
pub struct Capture {
    pub layer: Id,
    pub signature: String,
    pub instances: usize,
    pub triangles: usize,
    pub area_m2: f64,
    pub deposited_m2: f64,
    pub width: usize,
    #[serde(skip)]
    pixels: Vec<u16>,
}
impl Capture {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let n = self.width as u32;
        let image = ImageBuffer::<Luma<u16>, _>::from_raw(n, n, self.pixels.clone())
            .context("Invalid canopy dimensions")?;
        let mut bytes = Cursor::new(vec![]);
        DynamicImage::ImageLuma16(image).write_to(&mut bytes, image::ImageFormat::Png)?;
        Ok(bytes.into_inner())
    }
    pub fn apply(&self, scene: &mut Scene, root: &Path) -> Result<String> {
        ensure!(
            signature(scene, self.layer)? == self.signature,
            "Canopy inputs changed. Project the canopy again."
        );
        let path = project::save_recipe(root, "Canopy", "png", &self.encode()?)?;
        let b = scene.terrain.as_mut().unwrap().biomes.iter_mut().find(|b| b.id == self.layer).unwrap();
        b.cover.image = path.clone();
        b.cover.signature = self.signature.clone();
        Ok(path)
    }
}

fn inputs(scene: &Scene, id: Id) -> Result<(Terrain, &Projection)> {
    let mut t = scene.terrain.as_ref().context("A canopy needs terrain")?.clone();
    let i = t
        .biomes
        .iter()
        .position(|b| b.id == id && b.domain == Domain::Canopy)
        .context("Select a Canopy layer")?;
    let p = &scene.terrain.as_ref().unwrap().biomes[i].cover.projection;
    t.biomes.truncate(i);
    ensure!(p.source != 0 && scene.get(p.source).is_some(), "Select a source object or group");
    ensure!(p.parts != Intercept::Material || !p.material.trim().is_empty(), "Enter a material slot");
    Ok((t, p))
}
/// Hash the projection inputs. The response curve and downstream biomes
/// remain live without invalidating the source. Ignore unrelated actors.
pub fn signature(scene: &Scene, id: Id) -> Result<String> {
    let (t, p) = inputs(scene, id)?;
    let poses = scene.poses();
    let mut selected = scene.descendants(p.source);
    if let Some(source) = scene.get(p.source)
        && source.scatter.as_ref().is_some_and(|s| s.on_mesh.is_some())
    {
        selected.insert(source.parent);
    }
    let mut state = blake3::Hasher::new();
    state.update(b"Dreamlight projection 1");
    state.update(&serde_json::to_vec(&(&t, p))?);
    for a in ecology::anchors(&t, scene, &poses) {
        state.update(&serde_json::to_vec(&(a.source, a.center, a.scale))?);
        if let Some(mesh) = a.mesh {
            state.update(&serde_json::to_vec(&mesh)?);
        }
    }
    for e in scene.entities.iter().filter(|e| selected.contains(&e.id) && e.mesh.is_some()) {
        if let Some(pose) = poses.get(&e.id) {
            state.update(&serde_json::to_vec(&(
                e.id,
                pose.active,
                pose.visible,
                pose.model,
                &e.mesh,
                &e.scatter,
            ))?);
        }
    }
    Ok(state.finalize().to_hex().to_string())
}

pub fn capture(scene: &Scene, id: Id, root: &Path) -> Result<Capture> {
    scene.validate()?;
    let fingerprint = signature(scene, id)?;
    let (t, p) = inputs(scene, id)?;
    let poses = scene.poses();
    let field = Field::build(&t, root, ecology::anchors(&t, scene, &poses))?;
    let ids = scene.descendants(p.source);
    let mut density = Deposit::new(&field, p);
    let mut models: HashMap<&str, Model> = HashMap::new();
    let mut coverage = HashMap::new();
    let mut instances = 0;
    let mut triangles = 0;
    for item in scene.entities.iter().filter(|e| ids.contains(&e.id)) {
        let Some(mesh) = &item.mesh else {
            continue;
        };
        let Some(pose) = poses.get(&item.id).filter(|v| v.active && v.visible) else {
            continue;
        };
        if !models.contains_key(mesh.source.as_str()) {
            models.insert(&mesh.source, assets::load(root, &mesh.source)?);
        }
        let model = &models[mesh.source.as_str()];
        let mut parts = vec![];
        for (part_id, part) in model.parts.iter().enumerate() {
            let (reference, local) = mesh.binding(&part.material.slot);
            let surface = assets::read_binding(root, reference, local)?;
            let cutoff = match surface.coverage {
                Coverage::Opaque | Coverage::Glass | Coverage::Blend => 0.,
                Coverage::Auto if surface.cutoff < 0. => part.material.cutoff,
                Coverage::Cutout if surface.cutoff < 0. => 0.5,
                _ => surface.cutoff.max(0.),
            };
            let leafy = cutoff > 0. || part.material.transmission > 0.25 || surface.transmission > 0.25;
            let use_part = match p.parts {
                Intercept::Everything => true,
                Intercept::Leaves => leafy,
                Intercept::Opaque => !leafy,
                Intercept::Material => part.material.slot.eq_ignore_ascii_case(p.material.trim()),
            };
            if use_part {
                parts.push((part_id, part, surface, cutoff));
            }
        }
        if parts.is_empty() {
            continue;
        }
        // Group instances by variant. Each source leaf only needs one opacity
        // integration, no matter how often its parent was scattered.
        let mut groups = std::collections::BTreeMap::<i32, Vec<Mat4>>::new();
        if let Some(s) = &item.scatter {
            if s.on_mesh.is_some()
                && let Some(stand) = scene.get(item.parent).and_then(|e| e.scatter.as_ref())
            {
                ensure!(
                    stand.biome == 0 || field.mask(stand.biome).is_some(),
                    "Move the canopy after the host biome of {}",
                    item.name
                );
            }
            ensure!(
                s.biome == 0 || field.mask(s.biome).is_some(),
                "Move the canopy after the source biome of {}",
                item.name
            );
            let points = if s.on_mesh.is_some() {
                terrain::surface::cook(scene, root, Some(&field), item)?
            } else {
                terrain::scatter(s, pose.model, Some(&field))
            };
            for point in points {
                let variant = if s.variants > 1 { point.variant as i32 } else { mesh.part };
                groups.entry(variant).or_default().push(point.model);
            }
        } else {
            groups.entry(mesh.part).or_default().push(pose.model);
        }
        for (variant, transforms) in groups {
            let mut used = false;
            let sub = if model.variants { variant.max(0) } else { variant };
            for (part_id, part, surface, cutoff) in &parts {
                if sub >= 0 && part.mesh != sub as usize {
                    continue;
                }
                let key = (
                    mesh.source.as_str(),
                    *part_id,
                    surface.maps.clone(),
                    surface.uv_scale.to_array().map(f32::to_bits),
                    cutoff.to_bits(),
                );
                let data = match coverage.entry(key) {
                    std::collections::hash_map::Entry::Occupied(a) => a.into_mut(),
                    std::collections::hash_map::Entry::Vacant(a) => {
                        a.insert(integrate(root, model, part, surface, *cutoff)?)
                    }
                };
                let local = if variant < 0 { model.rest[part.node] } else { Mat4::IDENTITY };
                for transform in &transforms {
                    density.add(*transform * local, data);
                }
                used = true;
                triangles += transforms.len() * part.geometry.indices.len() / 3;
            }
            if used {
                instances += transforms.len();
            }
        }
    }
    ensure!(instances > 0, "No visible meshes matched the source and material filter");
    let (mass, area) = density.resolve();
    let deposited = mass.iter().map(|&f| f as f64).sum::<f64>() * (field.step as f64).powi(2);
    ensure!(deposited > 0., "The canopy left no coverage on this terrain. Check height and drift.");
    let pixels = mass.into_iter().map(|f| ((f / (1. + f)) * 65535.).round() as u16).collect();
    Ok(Capture {
        layer: id,
        signature: fingerprint,
        instances,
        triangles,
        width: field.stride,
        area_m2: area,
        deposited_m2: deposited,
        pixels,
    })
}

#[derive(Clone, Copy)]
struct Patch {
    uv: [Vec2; 3],
    coverage: f32,
    center: Vec3,
    area: Vec3,
    corner: Vec3,
    u: Vec3,
    v: Vec3,
}
fn alpha_image(root: &Path, model: &Model, maps: &Maps) -> Result<Option<image::GrayImage>> {
    let separate = !maps.opacity.is_empty();
    let key = if separate { &maps.opacity } else { &maps.base };
    if key.is_empty() {
        return Ok(None);
    }
    let img = if let Some(bytes) = model.embedded.get(key) {
        image::load_from_memory(bytes)?
    } else {
        image::open(resolve(root, key)?)?
    };
    if !separate && !img.color().has_alpha() {
        return Ok(None);
    }
    let data = img.into_rgba8();
    let channel = if separate { 0 } else { 3 };
    Ok(Some(image::GrayImage::from_fn(data.width(), data.height(), |x, y| {
        Luma([data.get_pixel(x, y)[channel]])
    })))
}

struct CoverageBatch {
    patches: Vec<Patch>,
    mask: Option<image::GrayImage>,
    cutoff: f32,
}
fn covered(img: &image::GrayImage, [u, v, w]: [Vec2; 3], s: f32, t: f32, cutoff: f32) -> bool {
    let size = Vec2::new(img.width() as f32, img.height() as f32);
    let uv = u + (v - u) * s + (w - u) * t;
    let coord = ((uv - uv.floor()) * size).as_uvec2();
    let coverage = img.get_pixel(coord.x.min(img.width() - 1), coord.y.min(img.height() - 1))[0] as f32 / 255.;
    coverage >= cutoff
}
fn integrate(root: &Path, model: &Model, part: &Part, surface: &Surface, cutoff: f32) -> Result<CoverageBatch> {
    let source = if cutoff <= 0. {
        None
    } else if surface.maps.is_empty() {
        alpha_image(root, model, &part.material.maps)?
    } else {
        alpha_image(root, model, &Maps::from_path(root, &surface.maps)?)?
    };
    let mesh = &part.geometry;
    let patches = mesh
        .indices
        .par_chunks_exact(3)
        .enumerate()
        .map(|(index, t)| {
            let [p, q, r] = [t[0], t[1], t[2]].map(|v| mesh.vertices[v as usize]);
            let (a, b, c) = (p.p(), q.p(), r.p());
            let area = (b - a).cross(c - a) * 0.5;
            let coords = [p, q, r].map(|s| Vec2::from(s.uv) * surface.uv_scale);
            let full = Patch {
                uv: coords,
                coverage: 1.,
                center: (a + b + c) / 3.,
                area,
                corner: a,
                u: b - a,
                v: c - a,
            };
            let Some(img) = &source else {
                return full;
            };
            // Stratify on a square and fold it over the triangle diagonal.
            // Average coverage and its first moment so empty portions of a
            // frond never deflect the centre of the litter that it sheds.
            let mut rng = terrain::Rng(terrain::hash(index as u32));
            let mut weight = 0f32;
            let mut moments = Vec2::ZERO;
            for i in 0..16 {
                let mut st =
                    (Vec2::new((i % 4) as f32, (i / 4) as f32) + Vec2::new(rng.unit(), rng.unit())) * 0.25;
                if st.x + st.y > 1. {
                    st = Vec2::ONE - st;
                }
                if covered(img, coords, st.x, st.y, cutoff) {
                    weight += 1.;
                    moments += st;
                }
            }
            let uv = moments / weight.max(1.);
            Patch { center: a + (b - a) * uv.x + (c - a) * uv.y, coverage: weight / 16., ..full }
        })
        .collect();
    Ok(CoverageBatch { patches, mask: source, cutoff })
}
