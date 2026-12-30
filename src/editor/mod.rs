//! Desktop studio. Editing, sequence preview and play use distinct scene states.
mod bake;
mod biomes;
mod chrome;
mod cook;
mod cover;
mod drawer;
mod fracture;
mod gallery;
mod grading;
mod inspector;
mod lamps;
mod logic;
mod menu;
mod motion;
mod prefabs;
mod profiler;
mod record;
mod sampler;
mod shaders;
mod skies;
pub mod studio;
mod study;
mod surface;
mod theme;
mod tracks;
mod viewport;
use crate::{
    audio::Audio,
    geometry::BUILTINS,
    physics::STEP,
    project::{self, root_of},
    render::{Options, Renderer},
    runtime::Game,
    scene::*,
};
use anyhow::{Context, Result, ensure};
use egui::{self as eg, Rect};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

pub use theme::install;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Selection {
    #[default]
    World,
    Terrain,
    Biomes,
    Lighting,
    Player,
    Object(Id),
}
impl Selection {
    pub fn id(self) -> Id {
        if let Self::Object(id) = self { id } else { 0 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    Select,
    #[default]
    Move,
    Rotate,
    Scale,
    Sculpt,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Drawer {
    #[default]
    Assets,
    Timeline,
    Logic,
    Script,
    Shaders,
    Fracture,
    Motion,
    Lamps,
    Model,
    Mixer,
    Profiler,
    Console,
    Biomes,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    All,
    Models,
    Materials,
    Profiles,
    Lighting,
    Images,
    Audio,
    Code,
    Prefabs,
    Scenes,
}
#[derive(Clone, Debug)]
pub enum Command {
    New,
    Open,
    Load(PathBuf),
    Save,
    SaveAs,
    Recover,
    Import,
    Drop(PathBuf),
    Asset(String),
    Reload,
    UseBlocks(bool),
    Export,
    Quit,
    Extract { keep: bool },
    ProjectDecal,
    ExtractDecal { keep: bool },
    AddSurface(Debris),
    Undo,
    Redo,
    Duplicate,
    Delete,
    Frame,
    Add(String),
    Play,
    StartScreen,
    RecordWalk,
    SaveInputs,
    LoadInputs,
    Pause,
    Step,
    Stop,
    Screenshot,
    SavePrefab,
    ReviewPrefab(bool),
    ConfirmPrefab,
    UnlinkPrefab,
    RevertPrefab,
    ResetOverride(Id, String),
    SaveMaterial,
    OpenScript,
    SaveScript,
}
#[derive(Default)]
struct History {
    past: VecDeque<Scene>,
    future: Vec<Scene>,
    drag: bool,
}
impl History {
    fn record(&mut self, before: Scene) {
        if !self.drag {
            self.past.push_back(before);
            if self.past.len() > 96 {
                self.past.pop_front();
            }
        }
        self.future.clear();
    }
    fn undo(&mut self, scene: &mut Scene) {
        if let Some(s) = self.past.pop_back() {
            self.future.push(std::mem::replace(scene, s));
        }
    }
    fn redo(&mut self, scene: &mut Scene) {
        if let Some(s) = self.future.pop() {
            self.past.push_back(std::mem::replace(scene, s));
        }
    }
}
#[derive(Default)]
struct Sequencer {
    index: usize,
    time: f32,
    playing: bool,
    scrub: bool,
    track: usize,
    check: Option<(usize, usize, Vec<crate::clearance::Obstruction>)>,
}
#[derive(Default)]
struct ScriptPad {
    path: String,
    code: String,
    dirty: bool,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum ProfilePage {
    #[default]
    Frame,
    Objects,
    Textures,
    Trace,
}
pub struct Editor {
    pub path: PathBuf,
    pub scene: Scene,
    pub camera: Camera,
    pub selection: Selection,
    prefab_review: Option<prefabs::Review>,
    pub tool: Tool,
    pub drawer: Drawer,
    pub profile_page: ProfilePage,
    pub(crate) trace_checkpoint: bool,
    trace: profiler::Capture,
    cook_job: Option<cook::Job>,
    cooked: Option<cook::Summary>,
    pub game: Option<Game>,
    pub playback: Option<crate::replay::Playback>,
    pub last_inputs: Option<crate::replay::Tape>,
    pub paused: bool,
    pub player_only: bool,
    front: menu::Front,
    pub close: bool,
    pub grab: bool,
    pub raw_look: Vec2,
    pub viewport: Rect,
    pub options: Options,
    pub render_scale: f32,
    pub audio_enabled: bool,
    pub quiet: bool,
    pub clock: f32,
    pub last_error: Option<String>,
    pub frames: u64,
    pub dropped: Vec<PathBuf>,
    pub requested: Option<Command>,
    pub confirmations: bool,
    pub last_action: String,
    pub inspector_open: bool,
    pub tree_open: bool,
    pub drawer_open: bool,
    pub maximized: bool,
    saved: Scene,
    history: History,
    expanded: HashSet<Id>,
    find: String,
    filter: String,
    assets: Vec<String>,
    kind: Kind,
    previews: HashMap<String, eg::TextureHandle>,
    preview_failures: HashSet<String>,
    hide_raw: bool,
    bake_preview: Option<String>,
    sequencer: Sequencer,
    sequence_preview: Option<(Scene, Camera)>,
    logic_index: usize,
    wiring: logic::Wiring,
    material_slot: String,
    script: ScriptPad,
    shader_pad: shaders::Panel,
    surfaces: Option<surface::Workspace>,
    bench: fracture::Bench,
    motion: motion::Desk,
    lamps: lamps::Desk,
    skies: skies::Library,
    gallery: gallery::Gallery,
    brush: Stroke,
    tracks: tracks::TrackTools,
    layers: biomes::LayerTools,
    drag: Option<viewport::Manipulation>,
    last_paint: Option<glam::Vec2>,
    snap: bool,
    increment: f32,
    fly_speed: f32,
    orbit: Vec3,
    show_stats: bool,
    show_icons: bool,
    show_bounds: bool,
    pub show_probes: bool,
    pub show_reflections: bool,
    bake: Option<bake::BakeJob>,
    canopy_job: Option<cover::Job>,
    movie: record::MoviePanel,
    study: study::Panel,
    grading: grading::Panel,
    pixel: Option<crate::render::inspect::Pixel>,
    sample_frame: Option<(glam::Mat4, Vec3)>,
    probing: bool,
    listening: bool,
    show_nav: bool,
    nav: Option<crate::navigation::Navigation>,
    audio: Option<Audio>,
    pending: Option<Command>,
    logs: VecDeque<String>,
    status: String,
    status_until: f32,
    autosave: f32,
    frame_times: VecDeque<f32>,
    gpu_times: Option<crate::render::GpuTimes>,
    profile_next: f32,
    help: bool,
    step_requested: bool,
    palette: bool,
    search: String,
    wait_for_click: bool,
}
impl Editor {
    pub fn new(path: PathBuf, scene: Scene, player_only: bool) -> Self {
        let assets = if player_only { vec![] } else { project::scan(root_of(&path)).unwrap_or_default() };
        let camera = scene.camera.clone();
        let orbit = camera.position + camera.forward() * 8.;
        let saved = scene.clone();
        Self {
            profile_page: ProfilePage::Frame,
            trace_checkpoint: false,
            trace: profiler::Capture::new(),
            cook_job: None,
            cooked: None,
            path,
            scene,
            saved,
            camera,
            selection: Selection::World,
            prefab_review: None,
            tool: Tool::Move,
            drawer: Drawer::Assets,
            game: None,
            playback: None,
            last_inputs: None,
            paused: false,
            player_only,
            front: menu::Front::default(),
            close: false,
            grab: false,
            raw_look: Vec2::ZERO,
            viewport: Rect::NOTHING,
            options: Options::default(),
            render_scale: 1.,
            audio_enabled: true,
            quiet: false,
            clock: 0.,
            last_error: None,
            frames: 0,
            dropped: vec![],
            requested: None,
            confirmations: true,
            last_action: String::new(),
            inspector_open: true,
            tree_open: true,
            drawer_open: true,
            maximized: false,
            history: Default::default(),
            expanded: HashSet::new(),
            find: String::new(),
            filter: String::new(),
            assets,
            kind: Kind::All,
            previews: HashMap::new(),
            preview_failures: HashSet::new(),
            hide_raw: true,
            bake_preview: None,
            sequencer: Default::default(),
            sequence_preview: None,
            logic_index: 0,
            wiring: Default::default(),
            material_slot: String::new(),
            script: Default::default(),
            shader_pad: Default::default(),
            surfaces: None,
            bench: Default::default(),
            motion: Default::default(),
            lamps: Default::default(),
            skies: Default::default(),
            gallery: Default::default(),
            brush: Default::default(),
            tracks: Default::default(),
            layers: Default::default(),
            drag: None,
            last_paint: None,
            snap: false,
            increment: 0.5,
            fly_speed: 7.5,
            orbit,
            show_stats: false,
            show_icons: false,
            show_bounds: false,
            show_probes: false,
            show_reflections: false,
            bake: None,
            canopy_job: None,
            movie: Default::default(),
            study: Default::default(),
            grading: Default::default(),
            pixel: None,
            sample_frame: None,
            probing: false,
            listening: false,
            show_nav: false,
            nav: None,
            audio: None,
            pending: None,
            logs: VecDeque::from(["Studio ready".into()]),
            status: String::new(),
            status_until: 0.,
            autosave: 0.,
            frame_times: VecDeque::new(),
            gpu_times: None,
            profile_next: 0.,
            help: false,
            step_requested: false,
            palette: false,
            search: String::new(),
            wait_for_click: false,
        }
    }
    pub fn root(&self) -> &Path {
        root_of(&self.path)
    }
    pub fn dirty(&self) -> bool {
        self.scene_dirty()
            || self.shader_pad.dirty()
            || self.surfaces.as_ref().is_some_and(surface::Workspace::dirty)
    }
    fn scene_dirty(&self) -> bool {
        self.scene != self.saved || self.script.dirty
    }
    fn log(&mut self, s: impl Into<String>) {
        let s = s.into();
        self.logs.push_back(s.clone());
        if self.logs.len() > 180 {
            self.logs.pop_front();
        }
        self.status = s;
        self.status_until = self.clock + 5.;
    }
    pub fn error(&mut self, e: impl std::fmt::Display) {
        let msg = format!("{e:#}");
        if self.last_error.as_ref() != Some(&msg) {
            self.log(format!("Error  {msg}"));
        }
        self.last_error = Some(msg);
    }
    fn select(&mut self, s: Selection) {
        if self.selection != s {
            self.logic_index = 0;
            self.lamps.aim = false;
            self.lamps.design = None;
            self.material_slot.clear();
            self.drag = None;
        }
        if self.selection == Selection::Lighting && s != Selection::Lighting {
            self.show_probes = false;
            self.show_reflections = false;
            if matches!(self.options.view, ViewMode::Indirect | ViewMode::SkyVisibility | ViewMode::Reflections)
            {
                self.options.view = ViewMode::Lit;
            }
        }
        if let Selection::Object(mut id) = s {
            for _ in 0..64 {
                let Some(parent) = self.scene.get(id).map(|e| e.parent).filter(|p| *p != 0) else { break };
                self.expanded.insert(parent);
                id = parent;
            }
        }
        self.selection = s;
        if matches!(s, Selection::Terrain | Selection::Biomes) {
            self.tool = Tool::Sculpt;
        }
        if s == Selection::Biomes {
            self.open_drawer(Drawer::Biomes);
            self.inspector_open = true;
        } else if s != Selection::Terrain && self.tool == Tool::Sculpt {
            self.tool = Tool::Move;
        }
    }
    fn request(&mut self, c: Command) {
        self.requested = Some(c);
    }
    fn open_drawer(&mut self, d: Drawer) {
        self.drawer = d;
        self.drawer_open = true;
    }
    pub fn replay(&mut self, tape: crate::replay::Tape, r: &mut Renderer) -> Result<()> {
        let replay = crate::replay::Playback::new(tape, &self.scene)?;
        self.play(r)?;
        self.playback = Some(replay);
        Ok(())
    }
    pub fn play(&mut self, r: &mut Renderer) -> Result<()> {
        self.front.slot = 0;
        self.front.cover = None;
        self.bench.close(r);
        self.gallery.close(r);
        self.playback = None;
        r.prepare(&self.scene)?;
        let game = Game::start(&self.scene, self.root(), Some(&r.resources))?;
        self.activate_game(game, r);
        Ok(())
    }
    fn open_audio(&mut self) {
        if self.audio_enabled && !self.quiet && self.audio.is_none() {
            match Audio::new() {
                Ok(a) => self.audio = Some(a),
                Err(e) => self.log(e.to_string()),
            }
        }
    }
    fn activate_game(&mut self, mut game: Game, r: &mut Renderer) {
        if let Some(a) = &mut self.audio {
            a.stop();
        }
        self.open_audio();
        if let Some(volume) = self.front.volume {
            game.scene.mixer.master = volume;
        }
        self.raw_look = Vec2::ZERO;
        self.game = Some(game);
        self.paused = false;
        self.grab = true;
        self.wait_for_click = false;
        self.sequencer.playing = false;
        self.sequencer.scrub = false;
        self.help = false;
        r.effects.clear();
        r.reset_history();
        r.invalidate_shadows();
        self.log("Playing a copy of the scene");
    }
    fn stop(&mut self, r: &mut Renderer) {
        if r.resources.root != self.root() {
            r.reload(self.root());
        }
        self.playback = None;
        if let Some(tape) = self.game.as_mut().and_then(Game::take_inputs) {
            self.last_inputs = Some(tape);
        }
        let name = format!("Walk {}", self.scene.sequences.len() + 1);
        if let Some(clip) = self.game.as_mut().and_then(|g| g.finish_walk_take(name)) {
            let index = self.scene.sequences.len();
            let info = format!(
                "Recorded {:.2} s   ·   {} camera keys   ·   {} contacts",
                clip.duration,
                clip.tracks[0].keys.len(),
                clip.contacts.len()
            );
            self.history.drag = false;
            self.history.record(self.scene.clone());
            self.scene.sequences.push(clip);
            self.maximized = false;
            self.seek(index, 0.).expect("The recorded sequence is in the document");
            self.log(info);
        }
        self.grab = false;
        self.paused = false;
        if let Some(game) = self.game.as_mut() {
            self.wiring.capture(game);
        }
        self.game = None;
        self.raw_look = Vec2::ZERO;
        if let Some(a) = &mut self.audio {
            a.stop();
        }
        r.effects.clear();
        r.invalidate_shadows();
        self.log("Stopped · scene restored");
    }
    pub fn pause(&mut self, yes: bool) {
        if self.player_only && self.paused != yes {
            self.front.pause();
            self.raw_look = Vec2::ZERO;
        }
        self.paused = yes;
        self.grab = !yes;
        self.wait_for_click = false;
        if let Some(a) = &mut self.audio {
            a.pause(yes);
        }
    }
    fn reload(&mut self, r: &mut Renderer) -> Result<()> {
        self.bench.close(r);
        self.gallery.close(r);
        self.assets = project::scan(self.root())?;
        self.previews.clear();
        self.preview_failures.clear();
        self.bake_preview = None;
        self.nav = None;
        r.reload(self.root());
        r.prepare(&self.scene)?;
        self.log("Reloaded project assets");
        Ok(())
    }
    fn replace(&mut self, path: PathBuf, r: &mut Renderer) -> Result<()> {
        let scene = Scene::load(&path)?;
        project::Dependencies::gather(&path)?;
        let quality = self.options.quality;
        let is_player = self.player_only;
        let quiet = self.quiet;
        let scale = self.render_scale;
        let audio = self.audio_enabled;
        if self.game.is_some() {
            self.stop(r);
        }
        let shaders = std::mem::take(&mut self.shader_pad);
        *self = Self::new(path, scene, is_player);
        self.shader_pad = shaders;
        self.options.quality = quality;
        self.quiet = quiet;
        self.render_scale = scale;
        self.audio_enabled = audio;
        r.reload(self.root());
        r.resize(r.size(), quality, &self.scene.environment.sky)?;
        r.prepare(&self.scene)?;
        if is_player {
            self.play(r)?;
        }
        Ok(())
    }
    fn autosave_path(&self) -> PathBuf {
        self.root()
            .join(".dreamlight")
            .join(format!("{}.autosave", self.path.file_name().unwrap_or_default().to_string_lossy()))
    }
    pub fn save(&mut self) -> Result<()> {
        if self.script.dirty {
            self.save_script()?;
        }
        self.scene.camera = self.camera.clone();
        self.scene.validate()?;
        if self.path.is_file() {
            let p = self.autosave_path().with_extension("bak");
            atomic_write(&p, &fs::read(&self.path)?)?;
        }
        self.scene.save(&self.path)?;
        self.saved = self.scene.clone();
        self.log(format!("Saved {}", self.path.display()));
        Ok(())
    }
    fn save_as(&mut self, path: PathBuf, r: &mut Renderer) -> Result<()> {
        if self.script.dirty {
            self.save_script()?;
        }
        let root = root_of(&path);
        fs::create_dir_all(root)?;
        if root.canonicalize()? != self.root().canonicalize()? {
            let tmp = tempfile::Builder::new().prefix(".copy-").suffix(".dream").tempfile_in(self.root())?;
            fs::write(tmp.path(), self.scene.encode()?)?;
            let files = project::Dependencies::gather(tmp.path())?.files;
            for key in &files {
                if key == tmp.path().file_name().unwrap().to_str().unwrap() {
                    continue;
                }
                let dest = root.join(key);
                if dest.exists() {
                    ensure!(
                        fs::read(&dest)? == fs::read(self.root().join(key))?,
                        "Conflicting asset {key} in destination"
                    );
                } else {
                    fs::create_dir_all(root_of(&dest))?;
                    fs::copy(self.root().join(key), dest)?;
                }
            }
        }
        self.path = path;
        self.save()?;
        self.reload(r)
    }
    fn add_at(&self, r: &Renderer) -> Vec3 {
        let pos = self.camera.position;
        let dir = self.camera.forward();
        if let Some(f) = r.resources.field.as_ref() {
            if let Some(hit) = f.raycast(pos, dir, 9.) {
                return hit + Vec3::Y * 0.5;
            }
            let mut p = pos + dir * 5.;
            if f.contains(p.xz()) {
                p.y = f.height(p.xz()) + 0.5;
            }
            return p;
        }
        pos + dir * 5.
    }
    fn grow_species(&mut self, id: Id, original: &str, tree: Species, all: bool) -> Result<()> {
        let source = project::save_species(self.root(), &tree)?;
        self.replace_recipe(id, original, source, tree.variants, all)
    }
    fn grow_litter(&mut self, id: Id, original: &str, litter: Litter, all: bool) -> Result<()> {
        let source = project::save_litter(self.root(), &litter)?;
        self.replace_recipe(id, original, source, litter.variants, all)
    }
    fn replace_recipe(
        &mut self,
        id: Id,
        original: &str,
        source: String,
        variants: u32,
        all: bool,
    ) -> Result<()> {
        let mut changed = 0;
        for e in &mut self.scene.entities {
            if (e.id != id && !all) || e.locked {
                continue;
            }
            let Some(mesh) = e.mesh.as_mut().filter(|m| m.source == original) else { continue };
            mesh.source = source.clone();
            mesh.part = mesh.part.min(variants as i32 - 1);
            if let Some(s) = &mut e.scatter {
                s.variants = variants;
            }
            changed += 1;
        }
        self.assets = project::scan(self.root())?;
        self.log(format!("Updated {changed} objects from {source}"));
        Ok(())
    }
    fn create(&mut self, kind: &str, r: &Renderer) -> Result<Id> {
        let p = self.add_at(r);
        let id = self.scene.next_id();
        let name = Path::new(kind).file_stem().unwrap_or_default().to_string_lossy().replace('_', " ");
        let mut chars = name.chars();
        let label =
            chars.next().map_or_else(String::new, |c| c.to_uppercase().collect::<String>() + chars.as_str());
        let mut e = Entity::new(id, label, p);
        match kind {
            "group" => {}
            "point light" => e.light = Some(Light::default()),
            "spot light" => {
                e.light = Some(Light { kind: LightKind::Spot, ..Default::default() });
                e.transform.rotation.x = -48.;
            }
            "decal" => {
                e.decal = Some(Decal { seed: crate::terrain::hash(id), ..Default::default() });
                e.transform.scale = Vec3::new(1., 0.52, 1.);
                e.transform.position.y -= 0.5;
            }
            "mist volume" => {
                e.mist = Some(Mist::default());
                e.transform.scale = Vec3::new(7., 3., 7.);
                e.transform.position.y += 1.;
            }
            "particles" => e.emitter = Some(Emitter::default()),
            "sound" => {
                e.sound =
                    Some(Sound { clip: "wind".into(), autoplay: true, looping: true, ..Default::default() })
            }
            "trigger" => e.rules.push(Rule {
                when: Trigger::Enter,
                action: Action::Message,
                text: "Entered trigger".into(),
                ..Default::default()
            }),
            "dynamic box" => {
                e = e.with_mesh("cube");
                e.body = Some(Body { motion: MotionType::Dynamic, ..Default::default() });
                e.transform.position.y += 2.;
            }
            "breakable" => {
                e = e.with_mesh("cube");
                e.body = Some(Body::default());
                e.breakable = Some(Breakable::default());
            }
            "agent" => {
                e = e.with_mesh("capsule");
                e.agent = Some(Agent { path: vec![p, p + Vec3::X * 5.], ..Default::default() });
            }
            _ if BUILTINS.contains(&kind) || project::is_model(kind) => e = e.with_mesh(kind),
            _ => anyhow::bail!("Unknown entity type {kind}"),
        }
        if e.light.is_some() || e.sound.is_some() || e.mesh.is_none() {
            self.show_icons = true;
        }
        if (matches!(kind, "snag" | "redwood" | "grass" | "bush" | "conifer") || project::ext(kind) == "tree")
            && let Some(f) = &r.resources.field
        {
            e.transform.position.y = f.height(p.xz());
        }
        self.scene.entities.push(e);
        self.select(Selection::Object(id));
        self.inspector_open = true;
        Ok(id)
    }
    fn use_asset(&mut self, key: &str, r: &mut Renderer) -> Result<()> {
        if project::ext(key) == "dlgraph" {
            return self.show_surface(Some(key));
        }
        if project::is_model(key) || BUILTINS.contains(&key) {
            self.create(key, r)?;
        } else if project::is_audio(key) || crate::audio::SYNTH.contains(&key) {
            let id = self.create("sound", r)?;
            self.scene.get_mut(id).unwrap().sound.as_mut().unwrap().clip = key.to_owned();
        } else if project::ext(key) == "dlenv" {
            self.relight(key)?;
        } else if project::ext(key) == "ies" {
            self.assign_profile(key, r)?;
        } else if project::ext(key) == "cube" {
            crate::grade::Cube::load(self.root(), key)?;
            self.scene.post.grade.lut = key.into();
            self.show_grading();
            self.select(Selection::World);
            self.inspector_open = true;
        } else if project::ext(key) == "hdr" {
            self.scene.environment.sky = key.into();
            self.select(Selection::World);
        } else if project::ext(key) == "dream" {
            self.request(Command::Load(resolve(self.root(), key)?));
        } else if project::ext(key) == "prefab" {
            let position = self.add_at(r);
            let id = crate::prefab::place(&mut self.scene, root_of(&self.path), key, position)?;
            self.select(Selection::Object(id));
        } else if project::ext(key) == "rhai" {
            if let Some(e) = self.scene.get_mut(self.selection.id()) {
                e.script = key.into();
            }
            self.edit_script(key)?;
        } else {
            let is_dir = self.root().join(key).is_dir();
            let e = self.scene.get_mut(self.selection.id()).context("Select a mesh to assign the material")?;
            if let Some(d) = &mut e.decal
                && (is_dir || project::is_image(key))
            {
                d.maps = key.into();
                return Ok(());
            }
            let m = e.mesh.as_mut().context("Select an object with a mesh")?;
            if project::ext(key) == "material" || is_dir || project::is_image(key) {
                let (link, surface) = m.edit_binding(&self.material_slot);
                if project::ext(key) == "material" {
                    *link = key.into();
                } else {
                    link.clear();
                    surface.maps = key.into();
                }
            }
        }
        Ok(())
    }
    fn edit_script(&mut self, key: &str) -> Result<()> {
        if self.script.dirty && self.script.path != key {
            self.save_script()?;
        }
        let code = if key.is_empty() {
            crate::script::EXAMPLE.into()
        } else {
            fs::read_to_string(resolve(self.root(), key)?)?
        };
        self.script = ScriptPad { path: key.into(), code, dirty: false };
        self.open_drawer(Drawer::Script);
        Ok(())
    }
    fn save_script(&mut self) -> Result<()> {
        let mut check = crate::script::Scripts::default();
        check.compile(1, &self.script.code)?;
        if self.script.path.is_empty() {
            let mut name = "scripts/behavior.rhai".to_string();
            let mut n = 2;
            while self.root().join(&name).exists() {
                name = format!("scripts/behavior{n}.rhai");
                n += 1;
            }
            self.script.path = name.clone();
            if let Some(e) = self.scene.get_mut(self.selection.id()) {
                e.script = name;
            }
        }
        atomic_write(&self.root().join(&self.script.path), self.script.code.as_bytes())?;
        self.script.dirty = false;
        self.assets = project::scan(self.root())?;
        self.log(format!("Compiled {}", self.script.path));
        Ok(())
    }
    pub fn execute(&mut self, c: Command, r: &mut Renderer) -> Result<()> {
        if self.game.is_some()
            && !matches!(
                c,
                Command::Stop
                    | Command::Play
                    | Command::Pause
                    | Command::Step
                    | Command::Quit
                    | Command::Screenshot
            )
        {
            return Ok(());
        }
        let id = self.selection.id();
        self.last_action = format!("{c:?}");
        match c {
            Command::New => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("New scene.dream")
                    .add_filter("Dreamlight", &["dream"])
                    .save_file()
                {
                    let path = path.with_extension("dream");
                    let mut s = Scene {
                        name: path.file_stem().unwrap().to_string_lossy().into_owned(),
                        ..Default::default()
                    };
                    s.terrain.as_mut().unwrap().tint = Vec3::splat(0.22);
                    s.entities.push(Entity::new(1, "Cube", Vec3::Y * 0.5).with_mesh("cube"));
                    s.save(&path)?;
                    self.replace(path, r)?;
                }
            }
            Command::Open => {
                if let Some(p) = rfd::FileDialog::new()
                    .set_directory(self.root())
                    .add_filter("Dreamlight", &["dream"])
                    .pick_file()
                {
                    self.replace(p, r)?;
                }
            }
            Command::Load(path) => self.replace(path, r)?,
            Command::Quit => self.close = true,
            Command::Save => self.save()?,
            Command::Recover => {
                let s = Scene::load(&self.autosave_path())?;
                self.camera = s.camera.clone();
                self.scene = s;
                self.log("Recovered autosave · use Save to keep changes");
            }
            Command::SaveAs => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_directory(self.root())
                    .set_file_name(format!("{} copy.dream", self.scene.name))
                    .add_filter("Dreamlight", &["dream"])
                    .save_file()
                {
                    self.save_as(path.with_extension("dream"), r)?;
                }
            }
            Command::Reload => self.reload(r)?,
            Command::UseBlocks(use_blocks) => {
                r.resources.use_blocks = use_blocks;
                self.reload(r)?;
            }
            Command::Import => {
                if let Some(paths) = rfd::FileDialog::new()
                    .add_filter(
                        "Assets",
                        &[
                            "gltf", "glb", "tree", "png", "jpg", "jpeg", "webp", "tga", "hdr", "wav", "ogg",
                            "mp3", "flac", "rhai", "prefab", "material", "cube", "ies", "dlenv",
                        ],
                    )
                    .pick_files()
                {
                    self.dropped.extend(paths);
                }
            }
            Command::Drop(p) => {
                if p.extension().is_some_and(|s| s == "dream") {
                    self.request(Command::Load(p));
                } else {
                    let key = project::import(self.root(), &p)?;
                    self.assets = project::scan(self.root())?;
                    self.open_drawer(Drawer::Assets);
                    self.log(format!("Imported {key}"));
                    if project::is_model(&key)
                        || project::is_audio(&key)
                        || matches!(project::ext(&key).as_str(), "cube" | "ies" | "dlenv")
                    {
                        self.use_asset(&key, r)?;
                    }
                }
            }
            Command::Asset(key) => self.use_asset(&key, r)?,
            Command::Export => {
                if let Some(parent) = rfd::FileDialog::new()
                    .set_title("Choose a parent folder for a new game build")
                    .pick_folder()
                {
                    self.save()?;
                    let stem = self.path.file_stem().unwrap().to_string_lossy();
                    let mut out = parent.join(format!("{stem} Build"));
                    let mut n = 2;
                    while out.exists() {
                        out = parent.join(format!("{stem} Build {n}"));
                        n += 1;
                    }
                    let path = project::export(&self.path, &out, &std::env::current_exe()?)?;
                    self.log(format!("Built {}", path.display()));
                }
            }
            Command::AddSurface(kind) => {
                let support = self.scene.get(id).context("Select a mesh to grow this layer on")?;
                ensure!(
                    !support.locked && support.can_host_scatter(),
                    "Select an unlocked static mesh or a terrain population"
                );
                let next = self.scene.next_id();
                ensure!(
                    next < 16_000_000 && self.scene.entities.len() < MAX_ENTITIES,
                    "No space for another layer"
                );
                let mut layer = Entity::surface_layer(next, support, kind);
                if let Some(hit) = self.pixel.as_ref().filter(|hit| hit.id == id)
                    && let Some(slot) = &hit.slot
                {
                    layer.scatter.as_mut().unwrap().on_mesh.as_mut().unwrap().slot = slot.clone();
                }
                self.scene.entities.push(layer);
                self.expanded.insert(id);
                self.select(Selection::Object(next));
                self.inspector_open = true;
            }
            Command::ProjectDecal => self.project_decal()?,
            Command::ExtractDecal { keep } => {
                self.extract_decal(r, keep)?;
            }
            Command::Extract { keep } => {
                self.extract_sample(r, keep)?;
            }
            Command::Undo => self.history.undo(&mut self.scene),
            Command::Redo => self.history.redo(&mut self.scene),
            Command::Duplicate => {
                if id != 0 {
                    let new = project::duplicate(&mut self.scene, id)?;
                    self.select(Selection::Object(new));
                }
            }
            Command::Delete => {
                if self.scene.get(id).is_some_and(|e| !e.locked) {
                    let group = self.scene.descendants(id);
                    self.scene.entities.retain(|e| !group.contains(&e.id));
                    crate::prefab::deleted(&mut self.scene, &group);
                    if let Some(t) = &mut self.scene.terrain {
                        for b in &mut t.biomes {
                            if group.contains(&b.cover.projection.source) {
                                b.cover.projection.source = 0;
                            }
                            if group.contains(&b.anchor) {
                                b.anchor = 0;
                            }
                        }
                    }
                    for seq in &mut self.scene.sequences {
                        if seq.subject.as_ref().is_some_and(|c| group.contains(&c.object)) {
                            seq.subject = None;
                        }
                        seq.tracks.retain(|t| !group.contains(&t.target));
                        seq.sounds.retain(|m| !group.contains(&m.source));
                    }
                    for e in &mut self.scene.entities {
                        e.rules.retain(|r| !group.contains(&r.target));
                        if let Some(a) = &mut e.agent
                            && group.contains(&a.target)
                        {
                            a.target = 0;
                        }
                    }
                    self.select(Selection::World);
                }
            }
            Command::Add(kind) => {
                self.create(&kind, r)?;
            }
            Command::Frame => self.focus(r),
            Command::StartScreen => self.show_menu(0)?,
            Command::Play => {
                if self.game.is_none() {
                    self.play(r)?;
                } else if self.paused {
                    self.pause(false);
                } else {
                    self.stop(r);
                }
            }
            Command::SaveInputs => {
                let tape = self.last_inputs.as_ref().context("Record a walk with F8 first")?;
                if let Some(path) = rfd::FileDialog::new()
                    .set_directory(self.root())
                    .set_file_name("Walk.dlplay")
                    .add_filter("Game inputs", &["dlplay"])
                    .save_file()
                {
                    tape.save(&path.with_extension("dlplay"))?;
                    self.log(format!("Saved {} input ticks", tape.ticks()));
                }
            }
            Command::LoadInputs => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_directory(self.root())
                    .add_filter("Game inputs", &["dlplay"])
                    .pick_file()
                {
                    self.replay(crate::replay::Tape::load(&path)?, r)?;
                }
            }
            Command::RecordWalk => {
                self.play(r)?;
                self.game.as_mut().unwrap().start_walk_take();
                self.log("Recording inputs, camera and foot contacts   ·   Esc to finish");
            }
            Command::Stop => self.stop(r),
            Command::Pause => {
                if self.game.is_some() {
                    self.pause(!self.paused);
                }
            }
            Command::Step => {
                if self.game.is_none() {
                    self.play(r)?;
                }
                self.pause(true);
                self.step_requested = true;
            }
            Command::Screenshot => {
                if let Some(p) =
                    rfd::FileDialog::new().set_file_name("Frame.png").add_filter("PNG", &["png"]).save_file()
                {
                    r.save(&p.with_extension("png"))?;
                    self.log(format!("Captured {}", p.display()));
                }
            }
            Command::ReviewPrefab(applying) => self.review_prefab(id, applying)?,
            Command::ConfirmPrefab => self.confirm_prefab()?,
            Command::UnlinkPrefab => crate::prefab::unlink(&mut self.scene, id)?,
            Command::RevertPrefab => crate::prefab::revert(&mut self.scene, id)?,
            Command::ResetOverride(member, key) => {
                crate::prefab::revert_property(&mut self.scene, member, &key)?
            }
            Command::SavePrefab | Command::SaveMaterial => {
                let e = self.scene.get(id).context("Select an object")?;
                let folder = self.root().join("assets/library");
                fs::create_dir_all(&folder)?;
                let extension = if matches!(c, Command::SavePrefab) { "prefab" } else { "material" };
                let default_name = format!("Object-{id}.{extension}");
                if let Some(p) = rfd::FileDialog::new()
                    .set_directory(&folder)
                    .set_file_name(default_name)
                    .add_filter(extension, &[extension])
                    .save_file()
                {
                    let p = p.with_extension(extension);
                    if extension == "prefab" {
                        self.save_prefab(&p, id)?;
                    } else {
                        let (link, local) =
                            e.mesh.as_ref().context("Select a mesh")?.binding(&self.material_slot);
                        let surface = crate::assets::read_binding(self.root(), link, local)?;
                        atomic_write(&p, &serde_json::to_vec_pretty(&surface)?)?;
                    }
                    self.assets = project::scan(self.root())?;
                    self.log(format!("Saved {}", p.display()));
                }
            }
            Command::OpenScript => {
                let key = self.scene.get(id).map(|e| e.script.clone()).unwrap_or_default();
                self.edit_script(&key)?;
            }
            Command::SaveScript => self.save_script()?,
        }
        Ok(())
    }
    pub fn process(&mut self, r: &mut Renderer) {
        let Some(c) = self.requested.take() else { return };
        if self.confirmations
            && !self.player_only
            && (matches!(c, Command::Quit) && self.dirty()
                || matches!(c, Command::New | Command::Open | Command::Load(_)) && self.scene_dirty())
        {
            self.pending = Some(c);
            self.grab = false;
            return;
        }
        if let Err(e) = self.execute(c, r) {
            self.error(e);
        }
    }
    pub fn draw(&mut self, ui: &mut eg::Ui, r: &mut Renderer, texture: eg::TextureId, dt: f32) {
        self.poll_movie(ui);
        self.poll_cook();
        self.frames += 1;
        self.clock += dt;
        self.frame_times.push_back(dt * 1000.);
        if self.frame_times.len() > 240 {
            self.frame_times.pop_front();
        }
        if self.in_menu() {
            self.draw_menu(ui, r, texture, dt);
            self.process(r);
            self.overlays(ui, r);
            return;
        }
        if self.player_only
            && self.frames == 1
            && self.game.is_none()
            && let Err(e) = self.play(r)
        {
            self.error(e);
        }
        if !self.player_only && self.surfaces.is_none() && self.pending.is_none() && !self.palette {
            self.profile_keys(ui);
        }
        if self.game.is_some() {
            self.play_view(ui, r, texture, dt);
            self.process(r);
            self.overlays(ui, r);
            return;
        }
        if self.surfaces.is_some() {
            self.surface_workspace(ui, r);
            return;
        }
        let before = self.scene.clone();
        let path = self.path.clone();
        self.last_action.clear();
        if !self.history.drag {
            self.poll_bake();
            self.poll_canopy();
        }
        self.advance_motion(dt, r);
        self.shortcuts(ui);
        if !self.maximized {
            self.chrome(ui, r);
        }
        self.tick_fracture(ui, r, dt);
        self.prepare_gallery(r, dt);
        self.scene_view(ui, r, texture, dt);
        self.overlays(ui, r);
        if !self.dropped.is_empty() && self.requested.is_none() {
            let p = self.dropped.remove(0);
            self.request(Command::Drop(p));
        }
        self.process(r);
        if before != self.scene && self.path == path {
            if !matches!(self.last_action.as_str(), "Undo" | "Redo" | "Save" | "Open" | "New" | "SaveAs")
                && !self.last_action.starts_with("Load(")
            {
                self.history.record(before);
                self.history.drag = ui.input(|i| i.pointer.primary_down());
            }
            r.invalidate_shadows();
            self.sequencer.check = None;
            self.nav = None;
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.history.drag = false;
        }
        if self.selection.id() != 0 && self.scene.get(self.selection.id()).is_none() {
            self.select(Selection::World);
        }
        if self.clock - self.autosave > 60. && self.scene_dirty() && !self.quiet {
            self.autosave = self.clock;
            if let Err(e) = self.scene.save(&self.autosave_path()) {
                self.error(e);
            }
        }
        self.sequence_preview = None;
        let mut cues = Vec::new();
        let can_listen = self.audio_enabled && !self.quiet && self.game.is_none();
        if let Some(seq) = self.scene.sequences.get(self.sequencer.index)
            && (self.sequencer.scrub || self.sequencer.playing)
        {
            let t = &mut self.sequencer;
            let from = t.time;
            if t.playing {
                t.time += dt;
                if t.time >= seq.duration {
                    if seq.looping {
                        t.time = 0.;
                    } else {
                        t.time = seq.duration;
                        t.playing = false;
                    }
                }
            }
            let mut scene = self.scene.clone();
            let mut cam = self.camera.clone();
            seq.apply(t.time, &mut cam, &mut scene.entities);
            seq.seek_surface(t.time, self.scene.impressions.len(), &mut scene.impressions, &mut scene.touches);
            if can_listen && t.playing {
                if !self.listening {
                    let poses = scene.poses();
                    for e in &scene.entities {
                        if let Some(sound) = e.sound.as_ref().filter(|s| s.autoplay)
                            && poses[&e.id].active
                        {
                            cues.push(crate::audio::Cue {
                                id: e.id,
                                position: poses[&e.id].position(),
                                sound: sound.clone(),
                            });
                        }
                    }
                }
                let end = if t.time < from { seq.duration } else { t.time };
                cues.extend(seq.cues(&scene, from, end));
                crate::audio::drops(
                    &scene,
                    r.resources.field.as_deref(),
                    &scene.poses(),
                    cam.position,
                    from..end,
                    |_, cue| cues.push(cue),
                );
            }
            self.sequence_preview = Some((scene, cam));
        }
        let playing = can_listen && self.sequencer.playing && self.sequence_preview.is_some();
        if playing && !self.listening && self.audio.is_none() {
            match Audio::new() {
                Ok(a) => self.audio = Some(a),
                Err(e) => self.log(e.to_string()),
            }
        }
        if let Some(a) = &mut self.audio
            && self.game.is_none()
        {
            if !can_listen || self.listening && !playing {
                a.stop();
            } else if let Some((scene, cam)) = &self.sequence_preview {
                for cue in cues {
                    if let Err(e) = a.play(root_of(&self.path), cue, cam, &scene.mixer) {
                        self.last_error = Some(e.to_string());
                    }
                }
                a.update(scene, cam, None, dt);
            } else {
                a.update(&self.scene, &self.camera, None, dt);
            }
        }
        self.listening = playing;
    }
    pub fn render_scene(
        &mut self,
        r: &mut Renderer,
        encoder: &mut wgpu::CommandEncoder,
        scale: f32,
    ) -> Result<()> {
        let size = [self.viewport.width(), self.viewport.height()]
            .map(|x| (x * scale * self.render_scale).round().clamp(16., 8192.) as u32);
        let mut options = self.options.clone();
        options.selected = self.selection.id();
        if self.selection == Selection::Biomes && self.game.is_none() && !self.in_menu() {
            options.preview_mask = if self.layers.overlay
                && !matches!(
                    options.view,
                    ViewMode::Sediment
                        | ViewMode::WaterDepth
                        | ViewMode::PlantMotion
                        | ViewMode::Transmission
                        | ViewMode::Coating
                ) {
                self.layers.selected
            } else {
                0
            };
            options.hide_scatter = self.layers.hide;
        }
        options.time = self.clock;
        let (scene, cam) = if let Some(g) = &self.game {
            options.grid = false;
            options.grade_split = false;
            options.view = ViewMode::Lit;
            options.selected = 0;
            options.time = g.time;
            options.passage = g.passage();
            (&g.scene, &g.camera)
        } else if let Some(cover) = &self.front.cover {
            options.grid = false;
            options.grade_split = false;
            options.view = ViewMode::Lit;
            options.selected = 0;
            options.preview_actor = Some(0);
            options.time = self.front.clock;
            (&cover.world, &cover.cam)
        } else if self.inspecting()
            && let Some(scene) = self.gallery.world(&mut options)
        {
            scene
        } else if self.fracture_active()
            && let Some((scene, cam, t)) = self.bench.world()
        {
            options.grid = false;
            options.grade_split = false;
            options.selected = 0;
            options.time = t;
            options.view = ViewMode::Lit;
            (scene, cam)
        } else if let Some((scene, camera)) = &self.sequence_preview {
            options.selected = 0;
            options.time = self.sequencer.time;
            options.passage =
                self.scene.sequences.get(self.sequencer.index).and_then(|s| s.passage(options.time));
            (scene, camera)
        } else {
            if self.in_motion() {
                options.time = self.motion.time;
                options.preview_actor = Some(self.selection.id());
                options.selected = 0;
            } else if self.lamp_active() {
                if self.lamps.solo {
                    options.solo_light = Some(self.selection.id());
                }
                if self.lamps.animate {
                    options.time = self.lamps.time;
                    options.preview_actor = None;
                    options.selected = 0;
                } else {
                    options.preview_actor = Some(0);
                }
            } else {
                options.preview_actor = Some(0);
            }
            (&self.scene, &self.camera)
        };
        r.resize(size, options.quality, &scene.environment.sky)?;
        let collect = self.trace_checkpoint
            || self.trace.needs_objects()
            || self.inspecting()
            || self.drawer == Drawer::Profiler
                && self.profile_page == ProfilePage::Objects
                && self.drawer_open
                && self.game.is_none()
                && !self.maximized;
        if collect != r.geometry_costs.is_some() {
            r.geometry_costs = collect.then(Vec::new);
        }
        r.encode(scene, cam, &options, encoder)?;
        self.trace.stage(scene, cam, r, &options);
        Ok(())
    }
}
