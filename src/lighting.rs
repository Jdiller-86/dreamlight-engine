//! Reusable lighting states. A menu entry applies a setup to a copy of its
//! destination. Saving a Studio document instead commits the resolved values.
use crate::{photometry::Profile, project, render::volume::Volume, scene::*};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    path::Path,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    pub id: Id,
    pub name: String,
    pub active: bool,
    pub light: Light,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub version: u32,
    pub environment: Environment,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<Post>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probes: Option<Illumination>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixtures: Vec<Fixture>,
}

impl Setup {
    pub fn capture(s: &Scene, film: bool, probes: bool, lamps: bool) -> Self {
        let fixtures = if lamps {
            s.entities
                .iter()
                .filter_map(|e| {
                    Some(Fixture { id: e.id, name: e.name.clone(), active: e.active, light: e.light.clone()? })
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            version: 1,
            environment: s.environment.clone(),
            post: film.then(|| s.post.clone()),
            probes: probes.then(|| s.illumination.clone()),
            fixtures,
        }
    }
    pub fn load(root: &Path, key: &str) -> Result<Self> {
        project::portable(key)?;
        ensure!(project::ext(key) == "dlenv", "Choose a .dlenv lighting setup");
        Self::read(root, &resolve(root, key)?)
            .map(|(setup, _)| setup)
            .with_context(|| format!("Opening lighting setup {key}"))
    }
    pub(crate) fn read(root: &Path, file: &Path) -> Result<(Self, BTreeSet<String>)> {
        ensure!(fs::metadata(file)?.len() <= 8 << 20, "Lighting setup too large");
        let setup: Self = serde_json::from_slice(&fs::read(file)?)?;
        let references = setup.dependencies(root)?;
        Ok((setup, references))
    }
    pub fn save(&self, root: &Path, name: &str) -> Result<String> {
        self.dependencies(root)?;
        let stem: String = name
            .trim()
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' })
            .take(48)
            .collect();
        ensure!(stem.chars().any(char::is_alphanumeric), "Choose a name for this setup");
        let bytes = serde_json::to_vec_pretty(self)?;
        ensure!(bytes.len() <= 8 << 20, "Lighting setup too large");
        project::save_recipe(root, &stem, "dlenv", &bytes)
    }
    pub fn dependencies(&self, root: &Path) -> Result<BTreeSet<String>> {
        ensure!(self.version == 1, "This version of the lighting setup is unsupported");
        ensure!(self.fixtures.len() <= MAX_ENTITIES, "Too many fixtures");
        let mut ids = HashSet::new();
        let mut files = BTreeSet::new();
        let e = &self.environment;
        ensure!(
            e.sun_color.is_finite()
                && e.ground_color.is_finite()
                && e.fog_color.is_finite()
                && e.water_color.is_finite()
                && e.sun_strength >= 0.
                && e.sky_light >= 0.
                && e.sky_brightness >= 0.
                && e.shadow_distance > 0.
                && e.fog_density >= 0.
                && (0.0..=1.).contains(&e.rain)
                && (0.0..=1.).contains(&e.snow),
            "Invalid lighting setup"
        );
        if !e.sky.is_empty() {
            project::portable(&e.sky)?;
            let (w, h) = image::image_dimensions(resolve(root, &e.sky)?)?;
            ensure!((1..=8192).contains(&w) && (1..=4096).contains(&h), "Invalid sky dimensions");
            files.insert(e.sky.clone());
        }
        if let Some(post) = &self.post
            && !post.grade.lut.is_empty()
        {
            project::portable(&post.grade.lut)?;
            crate::grade::Cube::load(root, &post.grade.lut)?;
            files.insert(post.grade.lut.clone());
        }
        if let Some(probes) = &self.probes
            && !probes.file.is_empty()
        {
            project::portable(&probes.file)?;
            let volume = Volume::load(root, &probes.file)?;
            files.insert(probes.file.clone());
            if let Some(atlas) = volume.reflections {
                project::portable(&atlas.file)?;
                files.insert(atlas.file);
            }
        }
        for f in &self.fixtures {
            ensure!(f.id != 0 && ids.insert(f.id), "Duplicate or missing light ID");
            f.light.validate()?;
            if !f.light.profile.is_empty() && files.insert(f.light.profile.clone()) {
                Profile::load(&resolve(root, &f.light.profile)?)?;
            }
        }
        Scene {
            terrain: None,
            environment: e.clone(),
            post: self.post.clone().unwrap_or_default(),
            illumination: self.probes.clone().unwrap_or_default(),
            ..Default::default()
        }
        .validate()?;
        Ok(files)
    }
    /// Stage every change before touching the document. Reusing a fixture
    /// number in another scene cannot silently paint over an unrelated lamp.
    pub fn apply(&self, original: &mut Scene) -> Result<()> {
        let mut next = original.clone();
        next.environment.clone_from(&self.environment);
        if let Some(post) = &self.post {
            next.post.clone_from(post);
        }
        if let Some(probes) = &self.probes {
            next.illumination.clone_from(probes);
        } else {
            // Keep artist-placed volumes for the next bake. Do not leak
            // reflections and bounce light from the old time of day.
            next.illumination.file.clear();
        }
        let mut lamps: std::collections::HashMap<_, _> =
            next.entities.iter_mut().filter(|e| e.light.is_some()).map(|e| (e.id, e)).collect();
        for f in &self.fixtures {
            let entity = lamps
                .remove(&f.id)
                .filter(|e| e.name == f.name)
                .with_context(|| format!("Setup needs lamp {} (#{})", f.name, f.id))?;
            entity.active = f.active;
            entity.light = Some(f.light.clone());
        }
        next.validate()?;
        *original = next;
        Ok(())
    }
}
impl Scene {
    pub fn relight(&mut self, root: &Path, key: &str) -> Result<()> {
        if !key.is_empty() {
            Setup::load(root, key)?.apply(self)?;
        }
        Ok(())
    }
    pub fn load_lit(path: &Path, setup: &str) -> Result<Self> {
        let mut scene = Self::load(path)?;
        scene.relight(project::root_of(path), setup)?;
        Ok(scene)
    }
}
impl MenuEntry {
    pub fn destination(&self, root: &Path, current: &Scene) -> Result<Scene> {
        let mut next =
            if self.file.is_empty() { current.clone() } else { Scene::load(&resolve(root, &self.file)?)? };
        next.relight(root, &self.lighting)?;
        Ok(next)
    }
}
