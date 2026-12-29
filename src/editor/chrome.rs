use super::{theme::*, *};
use egui::{Button, Color32 as Color, Key, Panel, RichText as Rich, ScrollArea, Ui, Vec2};
use egui_phosphor::regular as ic;

pub(super) const ADD: &[&str] = &[
    "group",
    "cube",
    "sphere",
    "cylinder",
    "capsule",
    "plane",
    "cone",
    "torus",
    "point light",
    "spot light",
    "mist volume",
    "decal",
    "particles",
    "sound",
    "trigger",
    "dynamic box",
    "breakable",
    "agent",
    "conifer",
    "bush",
    "grass",
    "redwood",
    "snag",
];
fn item(ui: &mut Ui, label: &str, keys: &str) -> bool {
    if ui.add(Button::new(label).shortcut_text(keys).min_size(Vec2::new(190., 26.))).clicked() {
        ui.close();
        true
    } else {
        false
    }
}
fn entity_icon(e: &Entity) -> (&'static str, Color) {
    if e.light.is_some() {
        (ic::LIGHTBULB, WARM)
    } else if e.decal.is_some() {
        (ic::STAMP, WARM)
    } else if e.mist.is_some() {
        (ic::CLOUD, SKY)
    } else if e.emitter.is_some() {
        (ic::SPARKLE, Color::from_rgb(211, 164, 255))
    } else if e.agent.is_some() {
        (ic::PERSON_SIMPLE_WALK, SKY)
    } else if e.scatter.is_some() {
        (ic::TREE_EVERGREEN, MINT)
    } else if e.mesh.as_ref().is_some_and(|m| {
        matches!(m.source.as_str(), "snag" | "redwood" | "conifer") || m.source.ends_with(".tree")
    }) {
        (ic::TREE_EVERGREEN, Color::from_rgb(150, 196, 141))
    } else if e.mesh.is_some() {
        (ic::CUBE, SKY)
    } else if e.sound.is_some() {
        (ic::WAVEFORM, MINT)
    } else if !e.rules.is_empty() {
        (ic::FLOW_ARROW, WARM)
    } else {
        (ic::FOLDER, SUB)
    }
}
impl Editor {
    pub(super) fn shortcuts(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        if self.pending.is_some() || self.palette {
            return;
        }
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        if pressed(Key::Escape) {
            self.probing = false;
            self.pixel = None;
            self.movie.open = false;
            self.help = false;
            self.maximized = false;
            self.sequencer.scrub = false;
            self.sequencer.playing = false;
            self.last_error = None;
        }
        let mods = ctx.input(|i| i.modifiers);
        if pressed(Key::F5) {
            self.request(Command::Play);
        }
        if pressed(Key::F8) {
            self.request(Command::RecordWalk);
        }
        if pressed(Key::F11) {
            self.maximized = !self.maximized;
        }
        if pressed(Key::F1) {
            self.help = !self.help;
        }
        if mods.command && pressed(Key::S) {
            if self.drawer == Drawer::Shaders && self.drawer_open && !self.maximized && !mods.shift {
                if let Err(e) = self.shader_pad.export() {
                    self.error(e);
                }
                return;
            }
            self.request(if mods.shift {
                Command::SaveAs
            } else if self.drawer == Drawer::Script && self.script.dirty {
                Command::SaveScript
            } else {
                Command::Save
            });
            return;
        }
        if ctx.egui_wants_keyboard_input() || self.help {
            return;
        }
        if mods.command {
            for (k, cmd) in [
                (Key::N, Command::New),
                (Key::O, Command::Open),
                (Key::D, Command::Duplicate),
                (Key::Z, if mods.shift { Command::Redo } else { Command::Undo }),
                (Key::Y, Command::Redo),
                (Key::I, Command::Import),
            ] {
                if pressed(k) {
                    self.request(cmd);
                }
            }
            if pressed(Key::P) {
                self.palette = true;
                self.search.clear();
            }
        } else if !ui.input(|i| i.pointer.secondary_down()) {
            if pressed(Key::Delete) {
                self.request(Command::Delete);
            }
            if pressed(Key::F) {
                self.request(Command::Frame);
            }
            if pressed(Key::G) {
                self.options.grid = !self.options.grid;
            }
            if pressed(Key::B) {
                self.show_biomes(0);
            }
            if pressed(Key::F2) {
                self.open_drawer(Drawer::Profiler);
            }
            for (k, t) in [
                (Key::Q, Tool::Select),
                (Key::W, Tool::Move),
                (Key::E, Tool::Rotate),
                (Key::R, Tool::Scale),
                (Key::T, Tool::Sculpt),
            ] {
                if pressed(k) {
                    self.tool = t;
                    if t == Tool::Sculpt {
                        self.tracks.tab = 0;
                        self.select(Selection::Terrain);
                    }
                }
            }
        }
    }
    pub(super) fn create_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(144.);
        for (i, &kind) in ADD.iter().enumerate() {
            if [1, 8, 14, 17].contains(&i) {
                ui.separator();
            }
            let mut title = kind.to_string();
            title[0..1].make_ascii_uppercase();
            if ui.button(title).clicked() {
                self.request(Command::Add(kind.into()));
                ui.close();
            }
        }
    }
    fn top_bar(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            logo(ui);
            if width > 950. {
                ui.label(Rich::new("Dreamlight").size(16.5).strong().color(TEXT));
                ui.add_space(9.);
            }
            ui.menu_button("File", |ui| {
                for (label, k, cmd) in [
                    ("New scene", "Ctrl+N", Command::New),
                    ("Open scene…", "Ctrl+O", Command::Open),
                    ("Save", "Ctrl+S", Command::Save),
                    ("Save as…", "Ctrl+Shift+S", Command::SaveAs),
                    ("Recover autosave", "", Command::Recover),
                    ("Import assets…", "Ctrl+I", Command::Import),
                    ("Reload from disk", "", Command::Reload),
                    ("Save frame…", "", Command::Screenshot),
                    ("Save recorded inputs…", "", Command::SaveInputs),
                    ("Replay inputs…", "", Command::LoadInputs),
                    ("Build game…", "", Command::Export),
                    ("Exit", "", Command::Quit),
                ] {
                    if item(ui, label, k) {
                        self.request(cmd);
                    }
                }
            });
            ui.menu_button("Edit", |ui| {
                for (label, k, cmd) in [
                    ("Undo", "Ctrl+Z", Command::Undo),
                    ("Redo", "Ctrl+Y", Command::Redo),
                    ("Duplicate", "Ctrl+D", Command::Duplicate),
                    ("Delete", "Del", Command::Delete),
                    ("Frame selection", "F", Command::Frame),
                    ("Save prefab…", "", Command::SavePrefab),
                    ("Save material…", "", Command::SaveMaterial),
                ] {
                    if item(ui, label, k) {
                        self.request(cmd);
                    }
                }
                if item(ui, "Find command", "Ctrl+P") {
                    self.palette = true;
                    self.search.clear();
                }
            });
            ui.menu_button("Create", |ui| self.create_menu(ui));
            ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.tree_open, "Hierarchy");
                ui.checkbox(&mut self.inspector_open, "Inspector");
                ui.checkbox(&mut self.drawer_open, "Tools drawer");
                ui.checkbox(&mut self.show_icons, "Scene icons");
                ui.checkbox(&mut self.show_bounds, "Collider bounds");
                ui.checkbox(&mut self.show_stats, "Viewport statistics");
                ui.checkbox(&mut self.show_nav, "Walkable surface");
                ui.checkbox(&mut self.options.grid, "Metre grid");
                if item(ui, "Color curves…", "") {
                    self.show_grading();
                }
                if item(ui, "Surface graph…", "")
                    && let Err(e) = self.show_surface(None)
                {
                    self.error(e);
                }
                if item(ui, "Shader editor", "") {
                    self.open_drawer(Drawer::Shaders);
                }
                ui.checkbox(&mut self.audio_enabled, "Play audio");
                ui.separator();
                if item(ui, "Maximize viewport", "F11") {
                    self.maximized = true;
                }
                ui.horizontal(|ui| {
                    quiet(ui, "UI scale");
                    let mut scale = ui.ctx().zoom_factor();
                    if ui.add(eg::Slider::new(&mut scale, 0.75..=1.8).suffix("×")).changed() {
                        ui.ctx().set_zoom_factor(scale);
                    }
                });
            });
            if width > 1060. && flat(ui, "Help", false).on_hover_text("Controls · F1").clicked() {
                self.help = true;
            }
            ui.add_space(5.);
            if width > 1160. {
                ui.separator();
                ui.add_enabled_ui(!self.history.past.is_empty(), |ui| {
                    if icon(ui, ic::ARROW_COUNTER_CLOCKWISE, "Undo · Ctrl+Z", false).clicked() {
                        self.request(Command::Undo);
                    }
                });
                ui.add_enabled_ui(!self.history.future.is_empty(), |ui| {
                    if icon(ui, ic::ARROW_CLOCKWISE, "Redo · Ctrl+Y", false).clicked() {
                        self.request(Command::Redo);
                    }
                });
            }
            let x = (width * 0.5 - ui.cursor().left() - 62.).max(0.);
            ui.add_space(x);
            if primary(ui, format!("{}  Play", ic::PLAY), MINT).on_hover_text("Run this scene · F5").clicked()
            {
                self.request(Command::Play);
            }
            if icon(ui, ic::SKIP_FORWARD, "Run one physics tick", false).clicked() {
                self.request(Command::Step);
            }
            right(ui, |ui| {
                if flat(ui, format!("{}  Build", ic::PACKAGE), false)
                    .on_hover_text("Export a portable game folder")
                    .clicked()
                {
                    self.request(Command::Export);
                }
                if icon(ui, ic::FLOPPY_DISK, "Save scene · Ctrl+S", false).clicked() {
                    self.request(Command::Save);
                }
                ui.separator();
                let name = format!("{}{}", self.scene.name, if self.dirty() { "  •" } else { "" });
                ui.add_sized(
                    [ui.available_width().min(195.), 23.],
                    eg::Label::new(Rich::new(name).color(if self.dirty() { WARM } else { SUB }))
                        .halign(eg::Align::Max)
                        .truncate(),
                )
                .on_hover_text(self.path.display().to_string());
            });
        });
    }
    pub(super) fn chrome(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let w = ui.available_width();
        let h = ui.available_height();
        Panel::top("Studio")
            .exact_size(46.)
            .resizable(false)
            .frame(panel(PANEL, 8))
            .show(ui, |ui| self.top_bar(ui));
        Panel::bottom("Status").exact_size(28.).resizable(false).frame(panel(VOID, 4)).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(6.);
                let status = if self.status_until > self.clock {
                    self.status.clone()
                } else {
                    format!(
                        "{}   {}",
                        ic::FOLDER_OPEN,
                        self.path.file_name().unwrap_or_default().to_string_lossy()
                    )
                };
                ui.add_sized(
                    [(w * 0.53).min(860.), 18.],
                    eg::Label::new(Rich::new(&status).color(SUB).size(11.5)).halign(eg::Align::Min).truncate(),
                )
                .on_hover_text(&status);
                right(ui, |ui| {
                    let ms = self.mean_ms();
                    let s = &r.stats;
                    let perf = if self.quiet {
                        "Offline preview".into()
                    } else {
                        format!("{:.0} fps     {:.1} ms", 1000. / ms.max(0.1), ms)
                    };
                    if ui
                        .add(eg::Label::new(Rich::new(perf).color(MINT).size(11.5)).sense(eg::Sense::click()))
                        .on_hover_text("Open profiler")
                        .clicked()
                    {
                        self.open_drawer(Drawer::Profiler);
                    }
                    ui.separator();
                    quiet(ui, format!("{} × {}", s.size[0], s.size[1]));
                    if w > 1000. {
                        ui.separator();
                        quiet(ui, format!("{:.2} M tris", s.triangles as f64 / 1e6));
                    }
                    if w > 1340. {
                        ui.separator();
                        quiet(ui, format!("{:?}", r.gpu.info.backend));
                    }
                });
            });
        });
        if self.inspector_open && w >= 755. {
            Panel::right("Details")
                .resizable(true)
                .default_size(309.)
                .size_range(263.0..=(w * 0.36).max(266.))
                .frame(panel(PANEL, 11))
                .show(ui, |ui| self.inspector(ui, r));
        }
        if self.drawer_open && h >= 540. {
            let max = (h * 0.53).max(156.);
            let trace = self.drawer == Drawer::Profiler && self.profile_page == ProfilePage::Trace;
            Panel::bottom(if trace {
                "Profile workspace"
            } else if self.drawer == Drawer::Lamps {
                "Beam workspace"
            } else {
                "Workspace"
            })
            .resizable(true)
            .default_size(if self.drawer == Drawer::Logic {
                (h * 0.408).clamp(235., 410.)
            } else if self.drawer == Drawer::Lamps {
                (h * 0.33).clamp(281., 346.)
            } else if self.drawer == Drawer::Motion {
                (h * 0.28).clamp(230., 294.)
            } else if self.drawer == Drawer::Model {
                (h * 0.255).clamp(200., 260.)
            } else if self.drawer == Drawer::Fracture {
                (h * 0.30).clamp(224., 265.)
            } else if self.drawer == Drawer::Shaders {
                (h * 0.386).min(410.)
            } else if trace {
                (h * 0.39).clamp(266., 385.)
            } else if self.drawer == Drawer::Profiler && self.profile_page == ProfilePage::Textures {
                (h * 0.355).min(353.)
            } else {
                202.
            })
            .size_range(110.0..=max)
            .frame(panel(PANEL, 8))
            .show(ui, |ui| self.drawer_panel(ui, r));
        }
        if self.tree_open && w >= 940. {
            Panel::left("World tree")
                .resizable(true)
                .default_size(231.)
                .size_range(185.0..=340.)
                .frame(panel(PANEL, 9))
                .show(ui, |ui| self.tree(ui, r));
        }
    }
    pub(super) fn mean_ms(&self) -> f32 {
        let n = self.frame_times.len().min(60);
        self.frame_times.iter().rev().take(n).copied().sum::<f32>() / n.max(1) as f32
    }
    fn tree(&mut self, ui: &mut Ui, r: &Renderer) {
        ui.horizontal(|ui| {
            heading(ui, "Hierarchy");
            quiet(ui, self.scene.entities.len().to_string());
            right(ui, |ui| {
                ui.menu_button(Rich::new(ic::PLUS).size(16.), |ui| self.create_menu(ui))
                    .response
                    .on_hover_text("Create an object");
            });
        });
        filter(ui, &mut self.find, "Find objects");
        ui.add_space(1.);
        ScrollArea::vertical().id_salt("objects").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            if self.find.trim().is_empty() {
                for (s, name, icon) in [
                    (Selection::World, "Environment", ic::CLOUD_SUN),
                    (Selection::Terrain, "Terrain", ic::MOUNTAINS),
                    (Selection::Biomes, "Biomes", ic::LEAF),
                    (Selection::Lighting, "Lighting", ic::LIGHTBULB),
                    (Selection::Player, "Player & camera", ic::PERSON_SIMPLE_WALK),
                ] {
                    let active = self.selection == s;
                    let resp = ui.add_sized(
                        [ui.available_width(), 27.],
                        Button::new(Rich::new(format!(" {icon}   {name}")).color(if active {
                            WARM
                        } else {
                            TEXT
                        }))
                        .selected(active)
                        .frame_when_inactive(active)
                        .right_text(""),
                    );
                    if resp.clicked() {
                        self.select(s);
                    }
                    if let Some(id) = resp.dnd_release_payload::<Id>()
                        && let Err(e) = self.scene.reparent(*id, 0)
                    {
                        self.error(e);
                    }
                }
                ui.add_space(7.);
                line(ui);
                ui.add_space(7.);
            }
            let filter = self.find.trim().to_lowercase();
            let mut visible = Vec::new();
            let mut stack: Vec<_> = self
                .scene
                .entities
                .iter()
                .rev()
                .filter(|e| e.parent == 0 || !filter.is_empty())
                .map(|e| (e.id, 0usize))
                .collect();
            while let Some((id, d)) = stack.pop() {
                let Some(e) = self.scene.get(id) else { continue };
                if !filter.is_empty()
                    && !e.name.to_lowercase().contains(&filter)
                    && !e.tag.to_lowercase().contains(&filter)
                {
                    continue;
                }
                let children = self.scene.entities.iter().any(|e| e.parent == id) && filter.is_empty();
                visible.push((id, d, children));
                if children && self.expanded.contains(&id) && d < 64 {
                    stack.extend(
                        self.scene.entities.iter().rev().filter(|e| e.parent == id).map(|e| (e.id, d + 1)),
                    );
                }
            }
            if visible.is_empty() {
                quiet(ui, "No matching objects");
            }
            let linked: HashSet<_> = self.scene.prefabs.iter().flat_map(|s| s.roots()).collect();
            for (id, depth, children) in visible {
                let Some(e) = self.scene.get(id) else { continue };
                let (symbol, color) = if linked.contains(&id) { (ic::PACKAGE, SKY) } else { entity_icon(e) };
                let name = e.name.clone();
                let visible = e.visible;
                let active = e.active;
                let locked = e.locked;
                let expanded = self.expanded.contains(&id);
                let selected = self.selection == Selection::Object(id);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.), eg::Sense::hover());
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let base = rect.left() + depth.min(5) as f32 * 13.;
                let center = rect.center().y;
                let eye = Rect::from_min_max(eg::pos2(rect.right() - 24., rect.top()), rect.right_bottom());
                let body =
                    Rect::from_min_max(eg::pos2(base + 17., rect.top()), eg::pos2(eye.left(), rect.bottom()));
                let response = ui.interact(body, ui.scope_id().with(("row", id)), eg::Sense::click_and_drag());
                let visibility = ui
                    .interact(eye, ui.scope_id().with(("eye", id)), eg::Sense::click())
                    .on_hover_text("Toggle visibility");
                if response.hovered() || selected || response.dnd_hover_payload::<Id>().is_some() {
                    ui.painter().rect_filled(rect, 4., if selected { MARK } else { BAR });
                }
                let paint = |x, text: &str, c, size| {
                    ui.painter().text(
                        eg::pos2(x, center),
                        eg::Align2::LEFT_CENTER,
                        text,
                        eg::FontId::proportional(size),
                        c,
                    )
                };
                if children {
                    if e.mesh.is_none() && !expanded && name.chars().count() < 21 {
                        let n = self.scene.entities.iter().filter(|item| item.parent == id).count();
                        ui.painter().text(
                            eg::pos2(eye.left() - 4., center),
                            eg::Align2::RIGHT_CENTER,
                            format!("{n}"),
                            eg::FontId::proportional(11.),
                            SUB,
                        );
                    }
                    paint(base + 1., if expanded { ic::CARET_DOWN } else { ic::CARET_RIGHT }, SUB, 12.);
                    let arrow = Rect::from_center_size(eg::pos2(base + 8., center), Vec2::new(17., 24.));
                    if ui.interact(arrow, ui.scope_id().with(("expand", id)), eg::Sense::click()).clicked() {
                        if expanded {
                            self.expanded.remove(&id);
                        } else {
                            self.expanded.insert(id);
                        }
                    }
                }
                paint(body.left() + 1., symbol, if selected { WARM } else { color }, 16.);
                let fg = if selected {
                    WARM
                } else if !active || !visible {
                    SUB
                } else {
                    TEXT
                };
                let painter = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
                painter.text(
                    eg::pos2(body.left() + 23., center),
                    eg::Align2::LEFT_CENTER,
                    &name,
                    eg::FontId::proportional(12.7),
                    fg,
                );
                paint(
                    eye.left() + 4.,
                    if locked {
                        ic::LOCK_SIMPLE
                    } else if visible {
                        ic::EYE
                    } else {
                        ic::EYE_SLASH
                    },
                    if visibility.hovered() { TEXT } else { SUB },
                    14.,
                );
                if visibility.clicked()
                    && let Some(e) = self.scene.get_mut(id)
                {
                    if e.locked {
                        e.locked = false;
                    } else {
                        e.visible = !e.visible;
                    }
                }
                if response.clicked() {
                    self.select(Selection::Object(id));
                }
                if response.double_clicked() {
                    self.select(Selection::Object(id));
                    self.focus(r);
                }
                if response.secondary_clicked() {
                    self.select(Selection::Object(id));
                }
                if !locked {
                    response.dnd_set_drag_payload(id);
                }
                if let Some(child) = response.dnd_release_payload::<Id>() {
                    if let Err(e) = self.scene.reparent(*child, id) {
                        self.error(e);
                    } else {
                        self.expanded.insert(id);
                    }
                }
                response.context_menu(|ui| {
                    if item(ui, "Frame selection", "F") {
                        self.request(Command::Frame);
                    }
                    if item(ui, "Duplicate", "Ctrl+D") {
                        self.request(Command::Duplicate);
                    }
                    if item(ui, "Save prefab…", "") {
                        self.request(Command::SavePrefab);
                    }
                    if item(ui, if locked { "Unlock" } else { "Lock" }, "") {
                        self.scene.get_mut(id).unwrap().locked = !locked;
                    }
                    if item(ui, "Move to root", "")
                        && let Err(e) = self.scene.reparent(id, 0)
                    {
                        self.error(e);
                    }
                    if item(ui, "Delete", "Del") {
                        self.request(Command::Delete);
                    }
                });
                response.on_hover_text(format!(
                    "{name}   ·   #{id}\nDouble-click to frame. Drag onto another object to parent."
                ));
            }
        });
    }
    pub(super) fn overlays(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let ctx = ui.ctx().clone();
        self.movie_panel(ui);
        self.prefab_dialog(ui);
        if self.game.is_none() && !self.in_menu() {
            self.sample_panel(ui);
            self.study_panel(ui);
            self.grade_panel(ui, r);
        }
        if self.help {
            eg::Window::new("Studio controls")
                .open(&mut self.help)
                .collapsible(false)
                .resizable(false)
                .default_width(460.)
                .vscroll(true)
                .max_height((ctx.content_rect().height() - 78.).max(182.))
                .show(&ctx, |ui| {
                    for (title, list) in [
                        (
                            "Viewport",
                            &[
                                ("Right drag + WASD", "Look and fly. Q and E change height."),
                                ("Shift + click", "Inspect a pixel or extract an instance."),
                                ("Alt + left drag", "Orbit around the focus point."),
                                ("Middle drag / wheel", "Pan or dolly."),
                                ("Q  W  E  R", "Select, move, rotate or scale."),
                                ("F / G / T", "Frame selection, toggle grid, sculpt."),
                                ("B", "Edit biome layers and populations."),
                                ("F11", "Maximize or restore the viewport."),
                            ][..],
                        ),
                        (
                            "Project",
                            &[
                                ("Ctrl + P", "Find a command."),
                                ("Ctrl + O / S / I", "Open, save, or import assets."),
                                ("Ctrl + D / Delete", "Duplicate or remove an object."),
                                ("Ctrl + Z / Y", "Undo or redo."),
                                ("F2", "Inspect frame and object costs."),
                                ("F9 / F7", "Start or stop profiling / mark an object sample."),
                                ("F8 / Esc", "Record a walk and finish the take."),
                            ][..],
                        ),
                        (
                            "Play",
                            &[
                                ("F5 / Esc", "Start or stop simulation."),
                                ("WASD + mouse", "Move and look. Shift sprints."),
                                ("Space / F", "Jump or toggle flight."),
                                ("E / left click", "Interact or apply impact."),
                                ("P / R", "Pause or respawn."),
                            ][..],
                        ),
                    ] {
                        heading(ui, title);
                        eg::Grid::new(title).min_col_width(122.).spacing([12., 8.]).show(ui, |ui| {
                            for &(key, desc) in list {
                                ui.colored_label(WARM, key);
                                ui.label(desc);
                                ui.end_row();
                            }
                        });
                        ui.add_space(8.);
                    }
                    quiet(ui, "Poly Haven scan credits are in assets/sources.json.");
                });
        }
        if self.palette {
            let modal = eg::Modal::new(eg::Id::unique("command-palette")).show(&ctx, |ui| {
                ui.set_width(400.);
                heading(ui, "Find a command");
                let search = ui.add_sized(
                    [390., 29.],
                    eg::TextEdit::singleline(&mut self.search).hint_text("Search tools and objects"),
                );
                search.request_focus();
                let query = self.search.to_lowercase();
                let mut actions = vec![
                    ("Open scene".into(), Command::Open),
                    ("Save scene".into(), Command::Save),
                    ("Play".into(), Command::Play),
                    ("Record walk".into(), Command::RecordWalk),
                    ("Save recorded inputs".into(), Command::SaveInputs),
                    ("Replay inputs".into(), Command::LoadInputs),
                    ("Build game".into(), Command::Export),
                    ("Import assets".into(), Command::Import),
                    ("Frame selection".into(), Command::Frame),
                    ("Save frame".into(), Command::Screenshot),
                ];
                actions.extend(ADD.iter().map(|&k| (format!("Create {k}"), Command::Add(k.into()))));
                for (n, (label, cmd)) in
                    actions.into_iter().filter(|(n, _)| n.to_lowercase().contains(&query)).take(10).enumerate()
                {
                    if flat(ui, label, n == 0).clicked() || (n == 0 && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        self.request(cmd);
                        self.palette = false;
                    }
                }
            });
            if modal.should_close() {
                self.palette = false;
            }
        }
        if let Some(cmd) = self.pending.clone() {
            let m = eg::Modal::new(eg::Id::unique("unsaved")).show(&ctx, |ui| {
                ui.set_width(372.);
                heading(ui, "Save your changes?");
                let export = matches!(cmd, Command::Quit) && self.shader_pad.dirty();
                if self.scene_dirty() {
                    ui.label(format!("{} has unsaved edits.", self.scene.name));
                }
                if export {
                    ui.label("Export the shader draft to a new or empty folder to keep your edits.");
                }
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    if primary(ui, if export { "Save and export" } else { "Save" }, MINT).clicked() {
                        if export {
                            match self.shader_pad.export() {
                                Ok(false) => return,
                                Err(e) => {
                                    self.error(e);
                                    return;
                                }
                                Ok(true) => {}
                            }
                        }
                        match if self.scene_dirty() { self.save() } else { Ok(()) } {
                            Ok(()) => {
                                self.pending = None;
                                if let Err(e) = self.execute(cmd.clone(), r) {
                                    self.error(e);
                                }
                            }
                            Err(e) => self.error(e),
                        }
                    }
                    if ui.button("Discard edits").clicked() {
                        self.pending = None;
                        if let Err(e) = self.execute(cmd.clone(), r) {
                            self.error(e);
                        }
                    }
                    if flat(ui, "Cancel", false).clicked() {
                        self.pending = None;
                    }
                });
            });
            if m.should_close() {
                self.pending = None;
            }
        }
        if let Some(message) = self.last_error.clone() {
            eg::Window::new("Project error")
                .default_width(430.)
                .collapsible(false)
                .resizable(false)
                .anchor(eg::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.colored_label(ALERT, message);
                    ui.horizontal(|ui| {
                        if ui.button("Dismiss").clicked() {
                            self.last_error = None;
                        }
                        if self.game.is_none()
                            && !self.in_menu()
                            && !self.history.past.is_empty()
                            && ui.button("Undo edit").clicked()
                        {
                            self.history.undo(&mut self.scene);
                            self.last_error = None;
                            r.invalidate_shadows();
                        }
                        if self.player_only && ui.button("Exit").clicked() {
                            self.close = true;
                        }
                    });
                });
        }
    }
}
