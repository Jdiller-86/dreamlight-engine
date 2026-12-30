//! Live title and pause views. The entry document stays on disk or in Studio.
//! A cover has its own camera and a staged pose, with no game or scripts running.
mod paint;
use super::*;
use egui::{Key, Ui};

pub(super) struct Cover {
    pub world: Scene,
    pub cam: Camera,
    slot: usize,
    ready: bool,
}
#[derive(Default)]
pub(super) struct Front {
    pub cover: Option<Cover>,
    pub volume: Option<f32>,
    pub clock: f32,
    pub slot: usize,
    pub cursor: usize,
    pub settings: bool,
    pub sensitivity: i32,
    pub invert: bool,
    pub still: bool,
    changed: f32,
}
impl Front {
    pub fn look(&self, delta: Vec2) -> Vec2 {
        let v = delta * (0.1 * (1. + self.sensitivity as f32 * 0.05));
        if self.invert { Vec2::new(v.x, -v.y) } else { v }
    }
    pub fn pause(&mut self) {
        self.settings = false;
        self.cursor = 0;
    }
}
#[derive(Clone, Copy)]
enum Intent {
    Launch(usize),
    Back,
    Resume,
    Restart,
    Settings,
    Quit,
    Studio,
    None,
}
impl Editor {
    fn destination(&self, index: usize) -> Result<Scene> {
        let menu = self.scene.player.menu.as_ref().context("This scene has no start screen")?;
        menu.validate()?;
        let entry = menu.entries.get(index).context("Select an available start screen entry")?;
        entry.destination(self.root(), &self.scene).with_context(|| format!("Opening {}", entry.title))
    }
    fn cover(&self, index: usize) -> Result<Cover> {
        let mut world = self.destination(index)?;
        let entry = &self.scene.player.menu.as_ref().unwrap().entries[index];
        world.camera.yaw += entry.yaw;
        for v in &mut world.entities {
            if let Some(w) = v.walker.as_mut() {
                w.offset = entry.pose;
                w.playing = false;
            }
        }
        Ok(Cover { cam: world.camera.clone(), world, slot: index, ready: false })
    }
    /// Preview the same live start screen in Studio, snapshots and the native player.
    pub fn show_menu(&mut self, index: usize) -> Result<()> {
        ensure!(self.game.is_none(), "Stop the game before previewing its start screen");
        let cover = self.cover(index)?;
        self.front.slot = index;
        self.front.cursor = index;
        self.front.clock = 0.;
        self.front.settings = false;
        self.front.changed = 0.;
        self.front.cover = Some(cover);
        self.help = false;
        self.grab = false;
        self.raw_look = Vec2::ZERO;
        self.sequencer.playing = false;
        Ok(())
    }
    pub fn in_menu(&self) -> bool {
        self.front.cover.is_some()
    }
    pub fn menu_index(&self) -> Option<usize> {
        self.front.cover.as_ref().map(|v| v.slot)
    }
    pub(super) fn at_results(&self) -> bool {
        self.playback.is_none() && self.game.as_ref().is_some_and(Game::results_ready)
    }
    fn start_entry(&mut self, r: &mut Renderer, slot: usize) -> Result<()> {
        let scene = self.destination(slot)?;
        r.prepare(&scene)?;
        let game = Game::start(&scene, self.root(), Some(&r.resources))?;
        self.bench.close(r);
        self.gallery.close(r);
        self.playback = None;
        self.front.cover = None;
        self.front.slot = slot;
        self.front.pause();
        self.activate_game(game, r);
        Ok(())
    }
    fn menu_action(&mut self, r: &mut Renderer, action: Intent) -> Result<()> {
        match action {
            Intent::Launch(i) => self.start_entry(r, i)?,
            Intent::Restart if self.scene.player.menu.is_some() => self.start_entry(r, self.front.slot)?,
            Intent::Restart => self.play(r)?,
            Intent::Settings => {
                self.front.settings = true;
                self.front.cursor = 0;
            }
            Intent::Back if self.front.settings => {
                self.front.settings = false;
                self.front.cursor = if self.in_menu() { self.front.slot } else { 0 };
            }
            Intent::Back => {
                self.stop(r);
                self.show_menu(self.front.slot)?;
            }
            Intent::Resume => self.pause(false),
            Intent::Quit => self.request(Command::Quit),
            Intent::Studio => {
                self.front.cover = None;
                self.stop(r);
                r.prepare(&self.scene)?;
            }
            Intent::None => {}
        }
        Ok(())
    }
    fn ambient(&mut self) {
        self.open_audio();
        let Some(audio) = &mut self.audio else { return };
        let Some(cover) = &self.front.cover else { return };
        let world = &cover.world;
        let poses = world.poses();
        for e in &world.entities {
            if let Some(s) = &e.sound
                && s.bus == Bus::Ambience
                && s.autoplay
                && s.looping
                && let Some(p) = poses.get(&e.id).filter(|p| p.active)
            {
                let cue = crate::audio::Cue { id: e.id, position: p.position(), sound: s.clone() };
                if let Err(e) = audio.play(root_of(&self.path), cue, &cover.cam, &world.mixer) {
                    self.logs.push_back(e.to_string());
                }
            }
        }
    }
    fn update_cover(&mut self, r: &mut Renderer, dt: f32) -> Result<()> {
        self.front.clock += dt;
        let slot = self.front.slot;
        if self.menu_index() != Some(slot) && self.front.clock >= self.front.changed + 0.18 {
            let cover = self.cover(slot)?;
            r.prepare(&cover.world)?;
            self.front.cover = Some(cover);
        }
        let cover = self.front.cover.as_mut().unwrap();
        let initial = !cover.ready;
        if initial {
            cover.ready = true;
            r.reset_history();
            r.invalidate_shadows();
            r.effects.clear();
            if let Some(a) = &mut self.audio {
                a.stop();
            }
        }
        if let Some(volume) = self.front.volume {
            cover.world.mixer.master = volume;
        }
        let phase = if self.front.still { 0. } else { self.front.clock * 0.123 };
        cover.cam.yaw = cover.world.camera.yaw + 1.45 * phase.sin();
        cover.cam.pitch = cover.world.camera.pitch + 0.63 * (phase * 1.68).sin();
        if initial {
            self.ambient();
        }
        if let Some(a) = &mut self.audio {
            let cover = self.front.cover.as_ref().unwrap();
            a.update(&cover.world, &cover.cam, None, dt);
        }
        Ok(())
    }
    pub(super) fn draw_menu(&mut self, ui: &mut Ui, r: &mut Renderer, texture: eg::TextureId, dt: f32) {
        // The renderer consumes this size on the same frame as the egui image.
        eg::CentralPanel::default().frame(eg::Frame::NONE).show(ui, |ui| {
            let rect = ui.max_rect();
            self.viewport = rect;
            ui.painter().image(
                texture,
                rect,
                Rect::from_min_max(eg::Pos2::ZERO, eg::pos2(1., 1.)),
                eg::Color32::WHITE,
            );
        });
        let action = self.front_panel(ui, true);
        if let Err(e) = self.menu_action(r, action) {
            self.error(e);
        }
        if self.in_menu()
            && let Err(e) = self.update_cover(r, dt)
        {
            // A failed linked preview must leave the current document usable.
            self.front.slot = self.menu_index().unwrap();
            self.front.cursor = self.front.slot;
            self.error(e);
        }
    }
    pub(super) fn pause_player(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let action = self.front_panel(ui, false);
        if let Some(g) = self.game.as_mut()
            && let Some(volume) = self.front.volume
        {
            g.scene.mixer.master = volume;
        }
        if let Err(e) = self.menu_action(r, action) {
            self.error(e);
        }
    }
}

impl Editor {
    pub(super) fn menu_inspector(&mut self, ui: &mut Ui) {
        use super::{
            inspector::{file, text},
            theme::*,
        };
        use egui_phosphor::regular as ic;
        let mut preview = false;
        let root_name = self.path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let choices: Vec<_> = self
            .assets
            .iter()
            .filter(|k| !k.contains('/') && project::ext(k) == "dream" && k.as_str() != root_name)
            .map(String::as_str)
            .collect();
        let setups: Vec<_> =
            self.assets.iter().filter(|k| project::ext(k) == "dlenv").map(String::as_str).collect();
        section(ui, ic::MONITOR_PLAY, "Start screen", true, |ui| {
            let cfg = &mut self.scene.player.menu;
            let mut enabled = cfg.is_some();
            if ui.checkbox(&mut enabled, "Show before play in exported game").changed() {
                *cfg = enabled.then(MainMenu::default);
            }
            let Some(menu) = cfg else { return };
            ui.horizontal(|ui| {
                preview = primary(ui, format!("{}   Preview", ic::PLAY), MINT).clicked();
                quiet(ui, "Esc to return");
            });
            text(ui, "Heading", &mut menu.heading);
            text(ui, "Location", &mut menu.location);
            let mut swap = None;
            let mut remove = None;
            let n = menu.entries.len();
            for (i, e) in menu.entries.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    line(ui);
                    ui.horizontal(|ui| {
                        ui.strong(format!("Entry  {:02}", i + 1));
                        right(ui, |ui| {
                            if n > 1 && icon(ui, ic::TRASH, "Remove entry", false).clicked() {
                                remove = Some(i);
                            }
                            if i + 1 < n && icon(ui, ic::ARROW_DOWN, "Move down", false).clicked() {
                                swap = Some((i, i + 1));
                            }
                            if i > 0 && icon(ui, ic::ARROW_UP, "Move up", false).clicked() {
                                swap = Some((i, i - 1));
                            }
                        });
                    });
                    file(ui, "Scene", &mut e.file, choices.iter().copied(), "This scene");
                    file(ui, "Lighting", &mut e.lighting, setups.iter().copied(), "As authored");
                    text(ui, "Title", &mut e.title);
                    text(ui, "Description", &mut e.description);
                    value(ui, "Rig time (s)", &mut e.pose, 0.0..=86400., 0.025);
                    value(ui, "Pan (deg)", &mut e.yaw, -180.0..=180., 0.1);
                });
            }
            if let Some((i, j)) = swap {
                menu.entries.swap(i, j);
            }
            if let Some(i) = remove {
                menu.entries.remove(i);
            }
            if n < 256 && ui.button(format!("{}  Add entry", ic::PLUS)).clicked() {
                menu.entries.push(MenuEntry::default());
            }
            quiet(ui, "Preview uses the destination’s scene camera. Play begins at its spawn.");
        });
        if preview {
            self.request(Command::StartScreen);
        }
    }
}
