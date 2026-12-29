use super::*;
use crate::material::{Component, Knob, Math, Output, Pattern};
use egui::{Panel, ScrollArea};
use glam::UVec2;

fn tiles(ui: &mut Ui, tile: &mut UVec2) {
    row(ui, "Repeat X / Y", |ui| {
        let w = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
        for v in [&mut tile.x, &mut tile.y] {
            ui.add_sized([w, 24.], eg::DragValue::new(v).range(1..=8192));
        }
    });
}
fn settings(ui: &mut Ui, op: &mut Op, assets: &[String], key: &str) {
    let seed_field = |ui: &mut Ui, v: &mut u32| inspector::uint(ui, "Seed", v, u32::MAX);
    match op {
        Op::Surface => {}
        Op::Color { rgb: c } => rgb(ui, "Color", c),
        Op::Value { value: v } => value(ui, "Value", v, -128.0..=128., 0.005),
        Op::Parameter { slot } => combo(ui, "Parameter", slot, Knob::ALL),
        Op::Texture { path, channel } => {
            inspector::file(
                ui,
                "Source",
                path,
                assets.iter().map(String::as_str).filter(|s| project::is_image(s)),
                "Choose image",
            );
            combo(ui, "Channel", channel, Component::ALL);
        }
        Op::Transform { tile, offset, turn } => {
            tiles(ui, tile);
            inspector::pair(ui, "Offset", offset, -32., 32.);
            inspector::uint(ui, "Quarter turns", turn, 3);
        }
        Op::Warp { amount } => inspector::pair(ui, "UV offset", amount, -16., 16.),
        Op::Noise { tile, octaves, seed, persistence, ridge } => {
            tiles(ui, tile);
            seed_field(ui, seed);
            row(ui, "Octaves", |ui| {
                ui.add(eg::Slider::new(octaves, 1..=10));
            });
            slider(ui, "Persistence", persistence, 0.0..=1.);
            slider(ui, "Ridge", ridge, 0.0..=1.);
        }
        Op::Cells { tile, seed, jitter, pattern } => {
            tiles(ui, tile);
            seed_field(ui, seed);
            combo(ui, "Pattern", pattern, Pattern::ALL);
            slider(ui, "Jitter", jitter, 0.0..=1.);
        }
        Op::Ramp { low, high } => {
            rgb(ui, "Shadows", low);
            rgb(ui, "Highlights", high);
        }
        Op::Levels { black, white, exponent } => {
            value(ui, "Black", black, -128.0..=128., 0.003);
            value(ui, "White", white, -128.0..=128., 0.003);
            value(ui, "Exponent", exponent, 0.01..=16., 0.01);
            if flat(ui, "Invert range", false).clicked() {
                std::mem::swap(black, white);
            }
        }
        Op::Math { mode, factor } => {
            combo(ui, "Operation", mode, Math::ALL);
            slider(ui, "Amount", factor, 0.0..=1.);
        }
        Op::Mix { strength } => slider(ui, "Strength", strength, 0.0..=1.),
        Op::Instance { graph, channel } => {
            inspector::file(
                ui,
                "Graph",
                graph,
                assets.iter().map(String::as_str).filter(|s| *s != key && project::ext(s) == "dlgraph"),
                "Choose graph",
            );
            combo(ui, "Channel", channel, Output::ALL);
        }
    }
}

impl Workspace {
    fn inspection(&mut self, ui: &mut Ui) {
        let previous = (self.mode, self.angle, self.repeat, self.solo);
        ui.horizontal(|ui| {
            heading(ui, if self.solo.is_some() { "Isolated node" } else { "Material" });
            right(ui, |ui| {
                eg::ComboBox::from_id_salt("view").width(96.).selected_text(self.mode.name()).show_ui(
                    ui,
                    |ui| {
                        for mode in Display::ALL {
                            ui.selectable_value(&mut self.mode, mode, mode.name());
                        }
                    },
                );
                if self.selected != 1
                    && icon(ui, ic::EYE, "Isolate selected node · Space", self.solo.is_some()).clicked()
                {
                    self.set_solo(self.solo.is_none().then_some(self.selected));
                }
            });
        });
        let side = ui.available_width().min(433.);
        let (r, s) = ui.allocate_exact_size(eg::Vec2::splat(side), eg::Sense::click_and_drag());
        ui.painter().rect_filled(r, 4., FIELD);
        if let Some(image) = &self.preview.image {
            ui.painter().image(
                image.id(),
                r,
                Rect::from_min_max(eg::Pos2::ZERO, eg::pos2(1., 1.)),
                Color::WHITE,
            );
        } else if self.preview.error.is_none() {
            ui.put(r, eg::Spinner::new());
        }
        if s.dragged() {
            self.angle += s.drag_delta().x * 0.016;
        }
        if s.double_clicked() {
            self.angle = 0.77;
            self.repeat = 1.;
        }
        s.on_hover_text("Drag to rotate the light · Double-click to reset");
        ui.horizontal(|ui| {
            quiet(ui, "Tile");
            for n in [1., 2., 4.] {
                if flat(ui, format!("{n}×"), n == self.repeat).clicked() {
                    self.repeat = n;
                }
            }
            right(ui, |ui| {
                eg::ComboBox::from_id_salt("preview size")
                    .width(68.)
                    .selected_text(format!("{} px", self.resolution.min(self.graph.side)))
                    .show_ui(ui, |ui| {
                        for n in [128, 256, 512, 1024] {
                            if ui.selectable_value(&mut self.resolution, n, format!("{n} px")).changed() {
                                self.preview.changed = true;
                            }
                        }
                    })
                    .response
                    .on_hover_text("Maximum preview resolution");
            });
        });
        if previous != (self.mode, self.angle, self.repeat, self.solo) {
            self.preview.relight(ui.ctx(), self.mode, self.angle, self.repeat);
        }
        if let Some(s) = self.issue.as_ref().or(self.preview.error.as_ref()) {
            ui.colored_label(ALERT, s);
        }
        ui.add_space(4.);
        line(ui);
    }
    fn details(&mut self, ui: &mut Ui, assets: &[String]) {
        let id = self.selected;
        let node = self.graph.node(id).unwrap();
        let pins = node.op.pins();
        let op = node.op.label();
        ui.horizontal(|ui| {
            heading(ui, if id == 1 { "Surface output" } else { op });
            right(ui, |ui| {
                if id != 1 {
                    if icon(ui, ic::TRASH, "Remove node · Delete", false).clicked() {
                        self.remove();
                    }
                    if icon(ui, ic::COPY, "Duplicate · Ctrl+D", false).clicked() {
                        self.duplicate();
                    }
                    if flat(ui, "Output", false).clicked() {
                        self.select(1);
                    }
                } else {
                    quiet(ui, format!("{} nodes", self.graph.nodes.len()));
                }
            });
        });
        if self.selected != id {
            return;
        }
        if id == 1 {
            let g = &mut self.graph;
            inspector::text(ui, "Material", &mut g.name);
            combo(ui, "Bake size", &mut g.side, &[64, 128, 256, 512, 1024, 2048, 4096]);
            value(ui, "Width (m)", &mut g.metres, 0.001..=4096., 0.005);
            value(ui, "Relief (mm)", &mut g.depth_mm, 0.0..=5000., 0.04);
            slider(ui, "Occlusion", &mut g.occlusion, 0.0..=4.);
            inspector::uint(ui, "Seed", &mut g.seed, u32::MAX);
            for (index, slot) in [Knob::A, Knob::B].iter().enumerate() {
                let label = g
                    .nodes
                    .iter()
                    .find(|n| matches!(&n.op,Op::Parameter{slot:i} if slot==i))
                    .map(|n| n.name.as_str())
                    .unwrap_or("Parameter");
                value(
                    ui,
                    &format!("{}  ·  {label}", slot.label()),
                    &mut g.parameters[index],
                    -128.0..=128.,
                    0.004,
                );
            }
        } else {
            let node = self.graph.node_mut(id).unwrap();
            inspector::text(ui, "Label", &mut node.name);
            settings(ui, &mut node.op, assets, &self.key);
        }
        if !pins.is_empty() {
            ui.add_space(4.);
            line(ui);
            ui.add_space(2.);
            quiet(ui, "INPUTS");
            for (i, &(label, _)) in pins.iter().enumerate() {
                let src = self.graph.node(id).unwrap().inputs[i];
                let mut choice = src;
                row(ui, label, |ui| {
                    eg::ComboBox::from_id_salt("pin")
                        .width(ui.available_width())
                        .truncate()
                        .selected_text(self.graph.node(src).map_or("Default", |n| &n.name))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut choice, 0, "Default");
                            for n in self.graph.nodes.iter().filter(|n| n.id != 1 && n.id != id) {
                                ui.push_id(n.id, |ui| {
                                    ui.selectable_value(&mut choice, n.id, &n.name).on_hover_text(format!(
                                        "{}  #{}",
                                        n.op.label(),
                                        n.id
                                    ));
                                });
                            }
                        });
                });
                if choice != src {
                    self.connect(choice, id, i);
                }
            }
        }
    }
    fn apply_menu(&self, ui: &mut Ui, editor: &Editor, action: &mut Option<Intent>) {
        let mut entry = |ui: &mut Ui, title: &str, target| {
            if ui
                .button(title)
                .on_hover_text(match target {
                    Target::Object => "Assign and return · Ctrl+Enter",
                    _ => "Assign and return to scene",
                })
                .clicked()
            {
                *action = Some(Intent::Apply(target));
                ui.close();
            }
        };
        if let Some(o) =
            editor.scene.get(editor.selection.id()).filter(|o| o.mesh.is_some() || o.decal.is_some())
        {
            entry(
                ui,
                &format!("{}  ·  {}", if o.decal.is_some() { "Decal" } else { "Mesh" }, o.name),
                Target::Object,
            );
            ui.separator();
        }
        if let Some(t) = &editor.scene.terrain {
            for (i, name) in t.layers.iter().enumerate() {
                entry(ui, &format!("Layer {}  ·  {}", i + 1, inspector::stem(name)), Target::Ground(i));
            }
            entry(ui, "Fine ground detail", Target::Grain);
        }
    }

    fn bar(&mut self, ui: &mut Ui, editor: &Editor, action: &mut Option<Intent>, undo: &mut Option<bool>) {
        let wide = ui.available_width() > 964.;
        let compact = ui.available_width() < 761.;
        ui.horizontal_centered(|ui| {
            if icon(ui, ic::ARROW_LEFT, "Back to scene · Esc", false).clicked() {
                *action = Some(Intent::Return);
            }
            if wide {
                heading(ui, "Surface graph");
                ui.separator();
            }
            ui.menu_button(
                if compact {
                    "File".to_owned()
                } else {
                    let name = Path::new(&self.key).file_stem().unwrap_or_default().to_string_lossy();
                    format!(
                        "{}{}  {}",
                        name.chars().take(20).collect::<String>(),
                        if self.dirty() { " *" } else { "" },
                        ic::CARET_DOWN
                    )
                },
                |ui| {
                    ui.set_min_width(180.);
                    ui.menu_button("New surface", |ui| {
                        for preset in Preset::ALL {
                            if ui.button(preset.name()).clicked() {
                                *action = Some(Intent::New(preset));
                                ui.close();
                            }
                        }
                    });
                    if ui.button("Save as…").clicked() {
                        self.save_as = Some(self.key.clone());
                        ui.close();
                    }
                    if ui.button("Refresh preview").clicked() {
                        self.preview.changed = true;
                        ui.close();
                    }
                    ui.separator();
                    quiet(ui, "PROJECT");
                    ScrollArea::vertical().max_height(380.).show(ui, |ui| {
                        for k in editor.assets.iter().filter(|k| project::ext(k) == "dlgraph") {
                            if ui
                                .selectable_label(&self.key == k, inspector::stem(k))
                                .on_hover_text(k)
                                .clicked()
                            {
                                *action = Some(Intent::Open(k.to_owned()));
                                ui.close();
                            }
                        }
                    });
                },
            );
            ui.separator();
            ui.menu_button(format!("{}  Add node", ic::PLUS), |ui| self.add_menu(ui, self.canvas.center()));
            if icon(ui, ic::CORNERS_OUT, "Fit graph · F", false).clicked() {
                self.canvas.fit();
            }
            if !compact && icon(ui, ic::FLOW_ARROW, "Arrange graph", false).clicked() {
                match self.graph.arrange() {
                    Ok(()) => self.canvas.fit(),
                    Err(e) => self.issue = Some(e.to_string()),
                }
            }
            if !compact && icon(ui, ic::MAGNIFYING_GLASS, "Find a node · Ctrl+F", false).clicked() {
                self.find = Some(String::new());
            }
            if wide {
                quiet(ui, format!("{:.0}%", self.canvas.zoom * 100.));
            }
            right(ui, |ui| {
                let apply = editor.scene.terrain.is_some()
                    || editor
                        .scene
                        .get(editor.selection.id())
                        .is_some_and(|o| o.mesh.is_some() || o.decal.is_some());
                if apply {
                    ui.menu_button(format!("Apply  {}", ic::CARET_DOWN), |ui| {
                        self.apply_menu(ui, editor, action)
                    });
                }
                if primary(
                    ui,
                    if self.preview.saving() {
                        "Baking…"
                    } else if compact {
                        "Bake"
                    } else {
                        "Bake & save"
                    },
                    MINT,
                )
                .on_hover_text("Publish maps and save graph · Ctrl+S")
                .clicked()
                {
                    self.bake(None);
                }
                if !compact {
                    ui.separator();
                    ui.add_enabled_ui(!self.redo.is_empty(), |ui| {
                        if icon(ui, ic::ARROW_U_UP_RIGHT, "Redo · Ctrl+Y", false).clicked() {
                            *undo = Some(true);
                        }
                    });
                    ui.add_enabled_ui(!self.undo.is_empty(), |ui| {
                        if icon(ui, ic::ARROW_U_UP_LEFT, "Undo · Ctrl+Z", false).clicked() {
                            *undo = Some(false);
                        }
                    });
                }
            });
        });
    }
    fn dialogs(&mut self, ui: &mut Ui, root: &Path) -> Option<Intent> {
        if let Some(mut query) = self.find.take() {
            let mut pick = None;
            let dialog = eg::Modal::new(eg::Id::unique("find surface node")).show(ui.ctx(), |ui| {
                ui.set_width(333.);
                heading(ui, "Find node");
                let search = ui.add_sized(
                    [ui.available_width(), 28.],
                    eg::TextEdit::singleline(&mut query).hint_text("Name, operation or ID"),
                );
                search.request_focus();
                let words = query.to_lowercase();
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                ScrollArea::vertical().max_height(353.).show(ui, |ui| {
                    let mut count = 0;
                    for node in &self.graph.nodes {
                        let label = format!("{}  ·  {}  #{}", node.name, node.op.label(), node.id);
                        if !words.split_whitespace().all(|word| label.to_lowercase().contains(word)) {
                            continue;
                        }
                        if ui.selectable_label(count == 0, label).clicked() || (count == 0 && enter) {
                            pick = Some(node.id);
                        }
                        count += 1;
                    }
                    if count == 0 {
                        quiet(ui, "No matching nodes");
                    }
                });
            });
            if let Some(id) = pick {
                self.select(id);
                self.canvas.focus = Some(id);
            } else if !dialog.should_close() {
                self.find = Some(query);
            }
            return None;
        }
        if let Some(next) = self.confirm.clone() {
            let mut result = None;
            let prompt = eg::Modal::new(eg::Id::unique("close graph")).show(ui.ctx(), |ui| {
                ui.set_width(345.);
                heading(ui, "Keep your surface changes?");
                ui.label(&self.key);
                ui.add_space(7.);
                ui.horizontal(|ui| {
                    if primary(ui, "Bake & save", MINT).clicked() {
                        self.confirm = None;
                        self.bake(Some(next.clone()));
                    }
                    if ui.button("Discard").clicked() {
                        result = Some(next);
                        self.confirm = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm = None;
                    }
                });
            });
            if prompt.should_close() {
                self.confirm = None;
            }
            return result;
        }
        if let Some(mut path) = self.save_as.take() {
            let mut close = false;
            let prompt = eg::Modal::new(eg::Id::unique("save graph as")).show(ui.ctx(), |ui| {
                ui.set_width(391.);
                heading(ui, "Save a new surface");
                ui.add_sized([ui.available_width(), 27.], eg::TextEdit::singleline(&mut path));
                let valid = project::portable(&path).is_ok()
                    && project::ext(&path) == "dlgraph"
                    && path.starts_with("assets/")
                    && !path.contains(".dlmaps/")
                    && !root.join(&path).exists();
                if !valid {
                    quiet(ui, "Pick an unused .dlgraph path inside assets/");
                }
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(valid, |ui| {
                        if primary(ui, "Bake & save", MINT).clicked() {
                            self.key = path.clone();
                            self.saved = None;
                            self.bake(None);
                            close = true;
                        }
                    });
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
            if !close && !prompt.should_close() {
                self.save_as = Some(path);
            }
        }
        None
    }
    fn shortcuts(&mut self, ui: &Ui, editor: &Editor, action: &mut Option<Intent>, history: &mut Option<bool>) {
        if ui.ctx().egui_wants_keyboard_input() || eg::Popup::is_any_open(ui.ctx()) {
            return;
        }
        ui.input(|i| {
            if i.modifiers.command {
                if i.key_pressed(Key::Enter)
                    && editor
                        .scene
                        .get(editor.selection.id())
                        .is_some_and(|o| o.mesh.is_some() || o.decal.is_some())
                {
                    *action = Some(Intent::Apply(Target::Object));
                }
                if i.key_pressed(Key::S) {
                    if i.modifiers.shift {
                        self.save_as = Some(self.key.clone());
                    } else {
                        self.bake(None);
                    }
                }
                if i.key_pressed(Key::F) {
                    self.find = Some(String::new());
                }
                if i.key_pressed(Key::D) {
                    self.duplicate();
                }
                if i.key_pressed(Key::Z) {
                    *history = Some(i.modifiers.shift);
                }
                if i.key_pressed(Key::Y) {
                    *history = Some(true);
                }
            } else {
                if i.key_pressed(Key::F) {
                    self.canvas.fit();
                }
                if i.key_pressed(Key::Delete) {
                    self.remove();
                }
                if i.key_pressed(Key::Space) && self.selected != 1 {
                    self.set_solo(self.solo.is_none().then_some(self.selected));
                }
                if i.key_pressed(Key::Escape) && !self.canvas.cancel() {
                    if self.solo.is_some() {
                        self.set_solo(None);
                    } else {
                        *action = Some(Intent::Return);
                    }
                }
            }
        });
    }
    pub(super) fn draw(&mut self, ui: &mut Ui, r: &Renderer, editor: &mut Editor) -> Option<Intent> {
        let publishing = self.preview.saving();
        let finished = self.update(ui.ctx(), &r.gpu, editor.root());
        if publishing
            && !self.preview.saving()
            && self.preview.error.is_none()
            && let Ok(files) = project::scan(editor.root())
        {
            editor.assets = files;
        }
        if finished.is_some() {
            return finished;
        }
        let mut action = None;
        let mut history = None;
        let before = self.graph.clone();
        let locked = self.preview.saving() || self.publish;
        if !locked && self.confirm.is_none() && self.save_as.is_none() && self.find.is_none() {
            self.shortcuts(ui, editor, &mut action, &mut history);
        }
        let w = ui.available_width();
        Panel::top("Surface controls").resizable(false).exact_size(47.).frame(panel(PANEL, 8)).show(ui, |ui| {
            if locked {
                ui.disable();
            }
            self.bar(ui, editor, &mut action, &mut history);
        });
        Panel::bottom("Surface status").resizable(false).exact_size(29.).frame(panel(BAR,5)).show(ui,|ui|{
            ui.horizontal_centered(|ui|{
                ui.add_space(6.);
                let text=if let Some(s)=self.issue.as_ref().or(self.preview.error.as_ref()){
                    (ALERT,s.to_string())
                }else if !self.preview.idle(){
                    (WARM,if locked{"Saving surface…".to_owned()}else{"Updating preview…".to_owned()})
                }else if !self.notice.is_empty(){
                    (MINT,self.notice.clone())
                }else{
                    (SUB,format!("{} nodes    ·    {:.0} ms    ·    {}",self.graph.nodes.len(),self.preview.millis,self.key))
                };
                ui.add_sized([(w*0.51).max(80.),19.],eg::Label::new(Rich::new(&text.1).color(text.0).size(12.)).halign(eg::Align::Min).truncate()).on_hover_text(text.1);
                right(ui,|ui|{
                    if w>1100.{quiet(ui,"Drag to pan     Scroll to zoom     Drag sockets to link     Right-click input to unlink");}
                    else if w>730.{quiet(ui,"Pan · Drag     Zoom · Scroll     Fit · F");}
                });
            });
        });
        Panel::right("Surface properties")
            .resizable(true)
            .default_size(337.)
            .size_range(249.0..=(w * 0.4).max(252.))
            .frame(panel(PANEL, 12))
            .show(ui, |ui| {
                if locked {
                    ui.disable();
                }
                ScrollArea::vertical().id_salt("Surface controls").auto_shrink([false, false]).show(ui, |ui| {
                    self.inspection(ui);
                    ui.push_id(self.selected, |ui| self.details(ui, &editor.assets));
                });
            });
        eg::CentralPanel::default().frame(panel(VOID, 0)).show(ui, |ui| {
            if locked {
                ui.disable();
            }
            self.canvas(ui);
        });
        self.remember(before, ui.input(|i| i.pointer.primary_down()) || ui.ctx().egui_wants_keyboard_input());
        if let Some(redo) = history {
            self.step(redo);
        }
        if let Some(intent) = action
            && let Some(out) = self.request(intent)
        {
            return Some(out);
        }
        if !locked {
            return self.dialogs(ui, editor.root());
        }
        None
    }
}
