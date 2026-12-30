//! Portable projects, content dependency traversal, prefab instancing and package I/O.
use crate::{
    assets::{self, Maps},
    audio::SYNTH,
    geometry::BUILTINS,
    scene::*,
    script::Scripts,
};
use anyhow::{Context, Result, bail, ensure};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::{Component, Path, PathBuf},
};

pub fn root_of(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}
pub fn is_model(name: &str) -> bool {
    matches!(ext(name).as_str(), "glb" | "gltf" | "tree" | "litter")
}
pub fn is_image(name: &str) -> bool {
    matches!(ext(name).as_str(), "png" | "jpg" | "jpeg" | "webp" | "tga")
}
pub fn is_audio(name: &str) -> bool {
    matches!(ext(name).as_str(), "wav" | "mp3" | "ogg" | "flac")
}
pub fn ext(name: &str) -> String {
    Path::new(name).extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase()
}
pub(crate) fn relative(root: &Path, p: &Path) -> Result<String> {
    let path = p.strip_prefix(root)?.to_str().context("Paths must be valid UTF-8")?.replace('\\', "/");
    portable(&path)?;
    Ok(path)
}
pub(crate) fn portable(path: &str) -> Result<()> {
    ensure!(
        !path.is_empty()
            && !path.contains(['\\', ':', '\0'])
            && !path.starts_with('/')
            && path.split('/').all(|x| !x.is_empty() && x != "." && x != ".." && !x.ends_with(['.', ' ']))
            && Path::new(path).components().all(|c| matches!(c, Component::Normal(_))),
        "Unsafe project path: {path}"
    );
    Ok(())
}
pub fn scan(root: &Path) -> Result<Vec<String>> {
    fn walk(root: &Path, dir: &Path, d: usize, out: &mut Vec<String>) -> Result<()> {
        if d > 20 {
            return Ok(());
        }
        for entry in fs::read_dir(dir)? {
            let e = entry?;
            let ty = e.file_type()?;
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || ty.is_symlink() || (ty.is_dir() && name.ends_with(".dlmaps")) {
                continue;
            }
            if ty.is_dir() {
                if !matches!(name.as_str(), "target" | "node_modules" | "dist" | "build" | "Builds") {
                    walk(root, &e.path(), d + 1, out)?;
                }
            } else if ty.is_file()
                && (is_model(&name)
                    || is_image(&name)
                    || is_audio(&name)
                    || matches!(
                        ext(&name).as_str(),
                        "dream" | "prefab" | "material" | "dlgraph" | "rhai" | "hdr" | "ies" | "dlenv" | "cube"
                    ))
            {
                out.push(relative(root, &e.path())?);
            }
        }
        Ok(())
    }
    let mut out = vec![];
    walk(root, root, 0, &mut out)?;
    out.sort();
    Ok(out)
}
fn gltf_files(root: &Path, path: &str) -> Result<Vec<String>> {
    let file = resolve(root, path)?;
    if ext(path) == "litter" {
        Litter::load(root, path)?;
        return Ok(vec![]);
    }
    if ext(path) == "tree" {
        Species::load(root, path)?;
        return Ok(vec![]);
    }
    let model = assets::transmission::open(&file)?;
    let parent = Path::new(path).parent().unwrap_or(Path::new(""));
    let mut files = vec![];
    let mut insert = |uri: &str| -> Result<()> {
        if uri.starts_with("data:") {
            return Ok(());
        }
        let decoded = urlencoding::decode(uri)?;
        let key = parent.join(decoded.as_ref()).to_string_lossy().replace('\\', "/");
        portable(&key)?;
        resolve(root, &key)?;
        files.push(key);
        Ok(())
    };
    for buffer in model.buffers() {
        if let gltf::buffer::Source::Uri(uri) = buffer.source() {
            insert(uri)?;
        }
    }
    for image in model.images() {
        if let gltf::image::Source::Uri { uri, .. } = image.source() {
            insert(uri)?;
        }
    }
    for file in std::iter::once("alpha.png").chain(assets::transmission::FILTERS) {
        let path = parent.join(file);
        if root.join(&path).is_file() {
            files.push(path.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(files)
}
fn available(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_owned();
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let suffix = path.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    for i in 2.. {
        let candidate = path.with_file_name(format!("{name} {i}{suffix}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}
pub fn import(root: &Path, source: &Path) -> Result<String> {
    let file = source.canonicalize()?;
    let base = root.canonicalize()?;
    let name = file.file_name().and_then(|s| s.to_str()).context("Invalid asset name")?;
    ensure!(
        is_model(name)
            || is_audio(name)
            || is_image(name)
            || matches!(ext(name).as_str(), "hdr" | "ies" | "dlenv" | "cube" | "rhai" | "material" | "prefab"),
        "Unsupported import format"
    );
    if ext(name) == "dlenv" {
        crate::lighting::Setup::read(&base, &file)?;
    }
    if ext(name) == "ies" {
        crate::photometry::Profile::load(&file)?;
    }
    if ext(name) == "cube" {
        crate::grade::Cube::load(root_of(&file), name)?;
    }
    if file.starts_with(&base) {
        return relative(&base, &file);
    }
    let parent = root_of(&file);
    let includes = if is_model(name) { gltf_files(parent, name)? } else { vec![] };
    let dest = base.join("assets/imports");
    fs::create_dir_all(&dest)?;
    ensure!(dest.canonicalize()?.starts_with(&base), "Invalid import destination");
    let folder = available(&dest.join(file.file_stem().unwrap()));
    let temp = tempfile::Builder::new().prefix(".import-").tempdir_in(&dest)?;
    for path in includes.iter().map(String::as_str).chain([name]) {
        portable(path)?;
        let copy = temp.path().join(path);
        fs::create_dir_all(root_of(&copy))?;
        fs::copy(resolve(parent, path)?, copy)?;
    }
    if is_model(name) && ext(name) != "tree" {
        assets::load(temp.path(), name)?;
    }
    fs::rename(temp.path(), &folder)?;
    relative(&base, &folder.join(name))
}

pub fn save_species(root: &Path, tree: &Species) -> Result<String> {
    tree.validate()?;
    for k in [&tree.bark, &tree.sprays, &tree.rind_map] {
        if !k.is_empty() {
            Maps::from_path(root, k)?;
        }
    }
    let bytes = serde_json::to_vec_pretty(tree)?;
    save_recipe(root, &format!("{:?}", tree.form), "tree", &bytes)
}
pub fn save_litter(root: &Path, recipe: &Litter) -> Result<String> {
    recipe.validate()?;
    save_recipe(root, &format!("{:?}", recipe.kind), "litter", &serde_json::to_vec_pretty(recipe)?)
}
pub(crate) fn save_recipe(root: &Path, kind: &str, extension: &str, bytes: &[u8]) -> Result<String> {
    let token = blake3::hash(bytes).to_hex();
    let key = format!("assets/library/{kind}-{}.{extension}", &token[..16]);
    let path = root.join(&key);
    fs::create_dir_all(root_of(&path))?;
    ensure!(root_of(&path).canonicalize()?.starts_with(root.canonicalize()?), "Invalid recipe library path");
    if path.exists() {
        ensure!(fs::read(resolve(root, &key)?)? == bytes, "Asset recipe name collision");
    } else {
        atomic_write(&path, bytes)?;
    }
    Ok(key)
}

pub fn save_prefab(scene: &Scene, id: Id, path: &Path) -> Result<()> {
    atomic_write(path, &serde_json::to_vec_pretty(&template(scene, id)?)?)
}
/// Clone a subtree as a self-contained prefab with a world-space root.
pub fn template(scene: &Scene, id: Id) -> Result<Vec<Entity>> {
    let subset = scene.descendants(id);
    let mut entities: Vec<_> = scene.entities.iter().filter(|e| subset.contains(&e.id)).cloned().collect();
    let root = entities.iter_mut().find(|e| e.id == id).context("Missing prefab root")?;
    ensure!(
        root.scatter.as_ref().is_none_or(|s| s.on_mesh.is_none()),
        "Save the supporting mesh with its surface layers as a prefab"
    );
    root.transform = Transform::from_matrix(scene.poses()[&id].model);
    root.parent = 0;
    for e in &mut entities {
        for r in &mut e.rules {
            if !subset.contains(&r.target) {
                r.target = 0;
            }
        }
        if let Some(a) = &mut e.agent
            && !subset.contains(&a.target)
        {
            a.target = 0;
        }
    }
    Ok(entities)
}
pub fn instantiate(scene: &mut Scene, entities: &[Entity], position: Vec3) -> Result<Id> {
    instantiate_under(scene, entities, position, 0)
}
fn instantiate_under(scene: &mut Scene, entities: &[Entity], position: Vec3, parent: Id) -> Result<Id> {
    let start = scene.next_id();
    ensure!(
        !entities.is_empty() && scene.entities.len() + entities.len() <= MAX_ENTITIES,
        "Invalid prefab size"
    );
    let map: HashMap<_, _> = entities.iter().enumerate().map(|(i, e)| (e.id, start + i as u32)).collect();
    let mut root = None;
    let mut batch = entities.to_vec();
    for e in &mut batch {
        e.id = map[&e.id];
        if e.parent == 0 || !map.contains_key(&e.parent) {
            ensure!(root.is_none(), "A prefab needs one root");
            root = Some(e.id);
            e.parent = parent;
            e.transform.position = position;
        } else {
            e.parent = map[&e.parent];
        }
        for r in &mut e.rules {
            r.target = *map.get(&r.target).unwrap_or(&0);
        }
        if let Some(a) = &mut e.agent {
            a.target = *map.get(&a.target).unwrap_or(&0);
        }
    }
    let id = root.context("No prefab root")?;
    let before = scene.entities.len();
    scene.entities.extend(batch);
    if let Err(e) = scene.validate() {
        scene.entities.truncate(before);
        return Err(e);
    }
    Ok(id)
}
pub fn duplicate(scene: &mut Scene, id: Id) -> Result<Id> {
    let ids = scene.descendants(id);
    let old = scene.get(id).context("Missing object")?;
    let pos = old.transform.position + Vec3::X * 0.8;
    let parent = old.parent;
    let mut batch: Vec<_> = scene.entities.iter().filter(|e| ids.contains(&e.id)).cloned().collect();
    if old.scatter.as_ref().is_some_and(|s| s.on_mesh.is_some()) {
        let s = batch.iter_mut().find(|e| e.id == id).unwrap().scatter.as_mut().unwrap();
        s.seed = s.seed.wrapping_add(1);
        s.excluded.clear();
    }
    batch.iter_mut().find(|e| e.id == id).unwrap().parent = 0;
    let start = scene.next_id();
    let mapping = batch.iter().enumerate().map(|(k, e)| (e.id, start + k as Id)).collect();
    let mut draft = scene.clone();
    let new = instantiate_under(&mut draft, &batch, pos, parent)?;
    draft.get_mut(new).unwrap().name.push_str(" copy");
    if !draft.prefabs.is_empty() {
        crate::prefab::duplicate_links(&mut draft, &mapping)?;
        draft.validate()?;
    }
    *scene = draft;
    Ok(new)
}

/// The cook traverses referenced content only. A stray file in a project is never implicitly shipped.
pub struct Dependencies {
    root: PathBuf,
    pub files: BTreeSet<String>,
    pub warnings: Vec<String>,
    visited: HashSet<String>,
    surfaces: HashSet<String>,
    models: HashMap<String, HashSet<usize>>,
}
impl Dependencies {
    pub fn gather(entry: &Path) -> Result<Self> {
        let mut deps = Self {
            root: root_of(entry).to_owned(),
            files: BTreeSet::new(),
            warnings: vec![],
            visited: HashSet::new(),
            surfaces: HashSet::new(),
            models: HashMap::new(),
        };
        let key = entry.file_name().and_then(|s| s.to_str()).context("Expected scene file")?;
        deps.scene(key)?;
        if deps.root.join("assets/sources.json").is_file() {
            deps.file("assets/sources.json")?;
        }
        Ok(deps)
    }
    fn file(&mut self, name: &str) -> Result<()> {
        if name.is_empty() {
            return Ok(());
        }
        portable(name)?;
        ensure!(resolve(&self.root, name)?.is_file(), "Expected an asset file: {name}");
        self.files.insert(name.to_owned());
        Ok(())
    }
    fn material(&mut self, name: &str) -> Result<()> {
        if name.is_empty() {
            return Ok(());
        }
        if ext(name) == "dlgraph" && self.surfaces.insert(name.to_owned()) {
            self.file(name)?;
            for input in crate::material::dependencies(&self.root, name)? {
                self.file(&input)?;
            }
        }
        let maps = Maps::from_path(&self.root, name)?;
        for p in [
            &maps.base,
            &maps.normal,
            &maps.arm,
            &maps.ao,
            &maps.emissive,
            &maps.opacity,
            &maps.height,
            &maps.translucency,
            &maps.transmission_mask,
        ] {
            self.file(p)?;
        }
        Ok(())
    }
    fn scene(&mut self, key: &str) -> Result<()> {
        if !self.visited.insert(key.into()) {
            return Ok(());
        }
        ensure!(
            self.visited.len() <= 256 && ext(key) == "dream" && !key.contains('/'),
            "Scene transitions use project-root .dream files"
        );
        self.file(key)?;
        let scene = Scene::load(&resolve(&self.root, key)?)?;
        if let Some(menu) = &scene.player.menu {
            for entry in &menu.entries {
                if !entry.file.is_empty() {
                    self.scene(&entry.file).with_context(|| format!("Start screen entry {}", entry.title))?;
                }
                if !entry.lighting.is_empty() {
                    self.file(&entry.lighting)?;
                    let (setup, files) =
                        crate::lighting::Setup::read(&self.root, &resolve(&self.root, &entry.lighting)?)?;
                    let mut target = if entry.file.is_empty() {
                        scene.clone()
                    } else {
                        Scene::load(&resolve(&self.root, &entry.file)?)?
                    };
                    setup.apply(&mut target).with_context(|| format!("Lighting for {}", entry.title))?;
                    for file in files {
                        self.file(&file)?;
                    }
                }
            }
        }
        Scripts::load(&self.root, &scene)?;
        self.file(&scene.environment.sky)?;
        if !scene.post.grade.lut.is_empty() {
            self.file(&scene.post.grade.lut)?;
            crate::grade::Cube::load(&self.root, &scene.post.grade.lut)?;
        }
        if !scene.illumination.file.is_empty() {
            self.file(&scene.illumination.file)?;
            let volume = crate::render::volume::Volume::load(&self.root, &scene.illumination.file)?;
            if let Some(atlas) = volume.reflections {
                self.file(&atlas.file)?;
            }
        }
        if let Some(t) = &scene.terrain {
            self.file(&t.heightmap)?;
            for key in crate::canopy::paths(t) {
                self.file(key)?;
            }
            self.material(&t.detail.micro.material)?;
            for m in &t.layers {
                self.material(m)?;
            }
        }
        for seq in &scene.sequences {
            for event in &seq.contacts {
                if let Some(sound) = &event.sound
                    && !SYNTH.contains(&sound.clip.as_str())
                {
                    self.file(&sound.clip)?;
                }
            }
        }
        for clip in scene.soil.layers.iter().flat_map(|l| &l.clips).chain(&scene.soil.splashes) {
            if !SYNTH.contains(&clip.as_str()) {
                self.file(clip)?;
            }
        }
        self.entity_files(&scene.entities)?;
        for link in &scene.prefabs {
            self.file(&link.asset)?;
            let batch = crate::prefab::read(&self.root, &link.asset)?;
            self.entity_files(&link.baseline)?;
            if batch != link.baseline {
                self.warnings.push(format!("{} has changes waiting for a prefab update", link.asset));
                self.entity_files(&batch)?;
            }
        }
        let ids: HashSet<_> = scene.entities.iter().map(|e| e.id).collect();
        for seq in &scene.sequences {
            for t in &seq.tracks {
                if t.target != 0 && !ids.contains(&t.target) {
                    self.warnings.push(format!("Missing target in {}", seq.name));
                }
            }
        }
        Ok(())
    }
    fn entity_files(&mut self, objects: &[Entity]) -> Result<()> {
        let ids: HashSet<_> = objects.iter().map(|e| e.id).collect();
        for e in objects {
            self.file(&e.script)?;
            if let Some(light) = &e.light
                && !light.profile.is_empty()
                && !self.files.contains(&light.profile)
            {
                self.file(&light.profile)?;
                crate::photometry::Profile::load(&resolve(&self.root, &light.profile)?)?;
            }
            if let Some(impacts) = e.emitter.as_ref().and_then(|e| e.impacts.as_ref()) {
                for clip in &impacts.clips {
                    if !SYNTH.contains(&clip.as_str()) {
                        self.file(clip)?;
                    }
                }
            }
            if let Some(s) = &e.sound
                && !SYNTH.contains(&s.clip.as_str())
            {
                self.file(&s.clip)?;
            }
            if let Some(stamp) = &e.decal {
                self.material(&stamp.maps)?;
            }
            if let Some(mesh) = &e.mesh {
                self.file(&mesh.material)?;
                self.material(&assets::read_surface(&self.root, mesh)?.maps)?;
                for slot in mesh.slots.values() {
                    self.file(&slot.material)?;
                    self.material(&assets::read_binding(&self.root, &slot.material, &slot.surface)?.maps)?;
                }
                let model = &mesh.source;
                if let Some(setup) = &e.mount {
                    setup.bind(&assets::load(&self.root, model)?)?;
                }
                if let Some(walk) = &e.walker {
                    walk.validate(e)?;
                    for clip in &walk.clips {
                        if !SYNTH.contains(&clip.as_str()) {
                            self.file(clip)?;
                        }
                    }
                    walk.bind(&assets::load(&self.root, model)?)?;
                }
                if !BUILTINS.contains(&model.as_str()) {
                    ensure!(is_model(model), "Unknown mesh {model}");
                    if !self.models.contains_key(model) {
                        self.file(model)?;
                        for file in gltf_files(&self.root, model)? {
                            self.file(&file)?;
                        }
                        let m = assets::load(&self.root, model)?;
                        self.models.insert(model.clone(), m.parts.iter().map(|p| p.mesh).collect());
                    }
                    let parts = &self.models[model];
                    if mesh.part >= 0 && !parts.contains(&(mesh.part as usize)) {
                        bail!("Invalid mesh part on {}", e.name);
                    }
                    if let Some(s) = &e.scatter
                        && s.variants > 1
                    {
                        ensure!(
                            (0..s.variants as usize).all(|v| parts.contains(&v)),
                            "Missing scatter variant on {}",
                            e.name
                        );
                    }
                }
                if matches!(model.as_str(), "redwood" | "snag") || ext(model) == "tree" {
                    let species = Species::load(&self.root, model)?;
                    if !species.rind_map.is_empty() {
                        self.material(&species.rind_map)?;
                    }
                    for dir in (0..species.variants).map(|i| species.bark_key(i)).chain([species.spray_key()]) {
                        if self.root.join(dir).is_dir()
                            || !species.bark.is_empty() && dir == species.bark
                            || !species.sprays.is_empty() && dir == species.sprays
                        {
                            self.material(dir)?;
                        }
                    }
                } else if matches!(model.as_str(), "conifer" | "bush") {
                    for name in
                        ["fir_tree_01", if model == "bush" { "knotted_pine_bark" } else { "metasequoia_bark" }]
                    {
                        let dir = format!("assets/materials/{name}");
                        if self.root.join(&dir).is_dir() {
                            self.material(&dir)?;
                        }
                    }
                }
            }
            for rule in &e.rules {
                if rule.target != 0 && !ids.contains(&rule.target) {
                    self.warnings.push(format!("{} refers to missing target {}", e.name, rule.target));
                }
                if rule.action == Action::LoadScene {
                    self.scene(&rule.text)?;
                }
                if rule.action == Action::PlaySound && !SYNTH.contains(&rule.text.as_str()) {
                    self.file(&rule.text)?;
                }
            }
        }
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
struct Package {
    entry: String,
    items: Vec<Item>,
}
#[derive(Serialize, Deserialize)]
struct Item {
    path: String,
    length: u64,
    digest: String,
}
const MAGIC: &[u8; 8] = b"DLPAK001";

pub fn pack(scene: &Path, output: &Path) -> Result<usize> {
    pack_with_cache(scene, output, &Default::default())
}
pub fn pack_with_cache(scene: &Path, output: &Path, report: &crate::render::CookReport) -> Result<usize> {
    let mut deps = Dependencies::gather(scene)?;
    for cache in &report.files {
        ensure!(cache.starts_with(".dreamlight/blocks/") && ext(cache) == "dltex", "Expected a material cache");
        deps.file(cache)?;
    }
    ensure!(deps.warnings.is_empty(), "Fix content errors before export: {}", deps.warnings.join(", "));
    let entry = scene.file_name().unwrap().to_str().unwrap().to_owned();
    let mut items = vec![];
    for key in &deps.files {
        let file = resolve(&deps.root, key)?;
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(File::open(&file)?)?;
        items.push(Item {
            path: key.clone(),
            length: file.metadata()?.len(),
            digest: hasher.finalize().to_hex().to_string(),
        });
    }
    let manifest = Package { entry, items };
    let header = serde_json::to_vec(&manifest)?;
    fs::create_dir_all(root_of(output))?;
    let mut file = tempfile::NamedTempFile::new_in(root_of(output))?;
    file.write_all(MAGIC)?;
    file.write_all(&(header.len() as u32).to_le_bytes())?;
    file.write_all(&header)?;
    let mut writer = zstd::stream::write::Encoder::new(file, 3)?;
    for item in &manifest.items {
        std::io::copy(&mut File::open(resolve(&deps.root, &item.path)?)?, &mut writer)?;
    }
    let file = writer.finish()?;
    file.as_file().sync_all()?;
    file.persist(output)?;
    Ok(manifest.items.len())
}
pub struct Mounted {
    pub path: PathBuf,
    _folder: tempfile::TempDir,
    levels: Vec<PathBuf>,
}
impl Mounted {
    /// A recording names its authored scene. Never interpret a tape string as a filesystem path.
    pub fn recording_path(&self, name: &str) -> Result<&Path> {
        let mut found = None;
        for path in &self.levels {
            if Scene::load(path)?.name == name {
                ensure!(found.is_none(), "Package has multiple scenes named {name}");
                found = Some(path.as_path());
            }
        }
        found.with_context(|| format!("The package has no scene named {name}"))
    }
}
pub fn unpack(path: &Path) -> Result<Mounted> {
    let mut input = BufReader::new(File::open(path)?);
    let mut magic = [0; 8];
    input.read_exact(&mut magic)?;
    ensure!(&magic == MAGIC, "Unsupported Dreamlight package");
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let length = u32::from_le_bytes(len);
    ensure!(length <= 16_777_216, "Package directory exceeds 16 MiB");
    let mut bytes = vec![0; length as usize];
    input.read_exact(&mut bytes)?;
    let manifest: Package = serde_json::from_slice(&bytes)?;
    let dir = tempfile::Builder::new().prefix("Dreamlight-").tempdir()?;
    let mut decoder = zstd::stream::read::Decoder::new(input)?;
    let mut total = 0u64;
    let mut levels = vec![];
    for item in manifest.items {
        portable(&item.path)?;
        total = total.saturating_add(item.length);
        ensure!(total <= 16 * 1024 * 1024 * 1024, "Package exceeds 16 GiB");
        let dest = dir.path().join(&item.path);
        fs::create_dir_all(root_of(&dest))?;
        let mut file = File::create_new(&dest)?;
        let mut limited = decoder.by_ref().take(item.length);
        let mut data = [0; 65536];
        let mut hash = blake3::Hasher::new();
        while limited.limit() > 0 {
            let n = limited.read(&mut data)?;
            ensure!(n > 0, "Truncated file {}", item.path);
            file.write_all(&data[..n])?;
            hash.update(&data[..n]);
        }
        ensure!(hash.finalize().to_hex().as_str() == item.digest, "Data mismatch: {}", item.path);
        if !item.path.contains('/') && ext(&item.path) == "dream" {
            levels.push(resolve(dir.path(), &item.path)?);
        }
    }
    let mut end = [0u8; 1];
    ensure!(decoder.read(&mut end)? == 0, "Unexpected trailing package data");
    let path = resolve(dir.path(), &manifest.entry)?;
    Scene::load(&path)?;
    Ok(Mounted { path, _folder: dir, levels })
}
pub fn export(scene: &Path, out: &Path, player: &Path) -> Result<PathBuf> {
    ensure!(!out.exists(), "Choose a new folder for the exported game");
    fs::create_dir_all(root_of(out))?;
    let tmp = tempfile::Builder::new().prefix(".build-").tempdir_in(root_of(out))?;
    let exe = if cfg!(windows) { "Game.exe" } else { "Game" };
    let content = tmp.path().join("Game.dlpak");
    pack(scene, &content)?;
    let mounted = unpack(&content)?;
    Dependencies::gather(&mounted.path)?;
    fs::copy(player, tmp.path().join(exe))?;
    fs::write(tmp.path().join("Engine-LICENSE.txt"), include_str!("../LICENSE"))?;
    let licenses = root_of(player).join("THIRD-PARTY.txt");
    if licenses.is_file() {
        fs::copy(&licenses, tmp.path().join("THIRD-PARTY.txt"))?;
    }
    fs::rename(tmp.path(), out)?;
    Ok(out.join(exe))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_only_reachable_and_detect_corruption() {
        let t = tempfile::tempdir().unwrap();
        let source = t.path().join("level.dream");
        Scene::default().save(&source).unwrap();
        fs::write(t.path().join("private.txt"), "do not ship").unwrap();
        let archive = t.path().join("a.dlpak");
        assert_eq!(pack(&source, &archive).unwrap(), 1);
        let mount = unpack(&archive).unwrap();
        assert!(!root_of(&mount.path).join("private.txt").exists());
        let mut data = fs::read(&archive).unwrap();
        data.truncate(data.len() - 4);
        fs::write(archive.clone(), data).unwrap();
        assert!(unpack(&archive).is_err());
        for bad in ["../escape", "C:/bad", "//outside", "x\\\\..\\\\z", "./bad", "good/../bad"] {
            assert!(portable(bad).is_err());
        }
    }
    #[test]
    fn menu_packages_only_reachable_levels_and_matches_tapes_by_name() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let mut scene = Scene { name: "Grove".into(), ..Scene::default() };
        let link = |file: &str| MenuEntry { file: file.into(), ..Default::default() };
        scene.player.menu =
            Some(MainMenu { entries: vec![link(""), link("east.dream")], ..Default::default() });
        let source = root.join("west.dream");
        scene.save(&source)?;
        Scene::default().save(&root.join("unlinked.dream"))?;
        assert!(Dependencies::gather(&source).is_err());
        let mut east = scene.clone();
        east.name = "Lake".into();
        east.player.menu.as_mut().unwrap().entries[1].file = "west.dream".into();
        east.save(&root.join("east.dream"))?;
        let path = root.join("pair.dlpak");
        assert_eq!(pack(&source, &path)?, 2);
        let a = unpack(&path)?;
        assert_eq!(a.recording_path("Grove")?, a.path);
        assert_eq!(a.recording_path("Lake")?.file_name().unwrap(), "east.dream");
        assert!(!root_of(&a.path).join("unlinked.dream").exists());
        assert!(a.recording_path("../east.dream").is_err());
        east.name = "Grove".into();
        east.save(&root.join("east.dream"))?;
        pack(&source, &path)?;
        assert!(unpack(&path)?.recording_path("Grove").is_err());
        for key in ["other/level.dream", "../bad.dream", "readme.txt", "x:evil.dream"] {
            scene.player.menu.as_mut().unwrap().entries[1] = link(key);
            assert!(scene.validate().is_err());
        }
        Ok(())
    }
    #[test]
    fn duplicates_remap_internal_rules() {
        let mut s = Scene::default();
        let mut parent = Entity::new(5, "Group", Vec3::ZERO);
        parent.rules.push(Rule { target: 8, ..Default::default() });
        let mut child = Entity::new(8, "Child", Vec3::X);
        child.parent = 5;
        s.entities = vec![parent, child];
        let id = duplicate(&mut s, 5).unwrap();
        assert_eq!(s.get(id).unwrap().rules[0].target, id + 1);
        assert_eq!(s.get(id + 1).unwrap().parent, id);
    }
}
