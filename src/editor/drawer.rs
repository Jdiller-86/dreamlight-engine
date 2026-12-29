use super::{
    inspector::{file, material_folders, stem, text},
    theme::*,
    *,
};
use crate::audio::{Cue, SYNTH};
use egui::{
    self as eg, Align2, Color32 as Color, FontId, RichText as Rich, ScrollArea, Sense, Stroke as Pen, Ui, pos2,
    vec2,
};
use egui_phosphor::regular as ic;

fn subject_controls(ui: &mut Ui, s: &mut Sequence, entities: &[Entity], post: &Post) {
    let mut target = s.subject.as_ref().map_or(0, |c| c.object);
    let current = entities.iter().find(|e| e.id == target).map_or("Manual", |e| e.name.as_str());
    row(ui, "Subject", |ui| {
        eg::ComboBox::from_id_salt("focus_subject")
            .selected_text(current)
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut target, 0, "Manual");
                for obj in entities.iter().filter(|e| e.scatter.is_none()) {
                    ui.push_id(obj.id, |ui| ui.selectable_value(&mut target, obj.id, &obj.name));
                }
            });
    });
    if target != s.subject.as_ref().map_or(0, |c| c.object) {
        s.subject = (target != 0).then(|| CameraTarget {
            object: target,
            aperture: post.aperture.max(0.4),
            ..Default::default()
        });
    }
    if let Some(subject) = &mut s.subject {
        vector(ui, "Local point", &mut subject.point, 0.01);
        slider(ui, "Aim weight", &mut subject.aim, 0.0..=1.);
        ui.checkbox(&mut subject.focus, "Track focal distance");
        if subject.focus {
            value(ui, "Offset (m)", &mut subject.bias, -1000.0..=1000., 0.015);
            slider(ui, "Base aperture", &mut subject.aperture, 0.0..=2.);
            quiet(ui, "Aperture keys take priority. Shift-click a point on the moving subject to follow it.");
        }
        line(ui);
    }
}
const TABS: [(Drawer, &str, &str); 13] = [
    (Drawer::Assets, ic::FOLDER_OPEN, "Assets"),
    (Drawer::Biomes, ic::LEAF, "Biomes"),
    (Drawer::Fracture, ic::LIGHTNING, "Fracture"),
    (Drawer::Timeline, ic::FILM_STRIP, "Sequencer"),
    (Drawer::Motion, ic::FOOTPRINTS, "Motion"),
    (Drawer::Lamps, ic::LIGHTBULB, "Lamps"),
    (Drawer::Logic, ic::FLOW_ARROW, "Logic"),
    (Drawer::Script, ic::CODE, "Script"),
    (Drawer::Shaders, ic::GRAPHICS_CARD, "Shaders"),
    (Drawer::Mixer, ic::WAVEFORM, "Audio"),
    (Drawer::Profiler, ic::GAUGE, "Profiler"),
    (Drawer::Console, ic::TERMINAL_WINDOW, "Console"),
    (Drawer::Model, ic::CUBE, "Model"),
];
fn kind(key: &str) -> Kind {
    if project::is_model(key) || BUILTINS.contains(&key) {
        Kind::Models
    } else if project::is_audio(key) || SYNTH.contains(&key) {
        Kind::Audio
    } else if project::is_image(key) || project::ext(key) == "hdr" {
        Kind::Images
    } else {
        match project::ext(key).as_str() {
            "ies" => Kind::Profiles,
            "dlenv" => Kind::Lighting,
            "prefab" => Kind::Prefabs,
            "dream" => Kind::Scenes,
            "rhai" => Kind::Code,
            _ => Kind::Materials,
        }
    }
}
fn symbol(k: Kind) -> (&'static str, Color) {
    match k {
        Kind::Audio => (ic::WAVEFORM, MINT),
        Kind::Images => (ic::IMAGE, SKY),
        Kind::Models => (ic::CUBE, SKY),
        Kind::Materials => (ic::SPHERE, WARM),
        Kind::Profiles => (ic::LIGHTBULB, WARM),
        Kind::Lighting => (ic::CLOUD_SUN, SKY),
        Kind::Prefabs => (ic::PACKAGE, WARM),
        Kind::Scenes => (ic::MOUNTAINS, MINT),
        Kind::Code => (ic::CODE, Color::from_rgb(199, 165, 255)),
        Kind::All => (ic::FOLDER, SUB),
    }
}
fn thumb(r: &mut Renderer, key: &str) -> Result<eg::ColorImage> {
    let img = match kind(key) {
        Kind::Profiles => {
            lamps::thumbnail(&crate::photometry::Profile::load(&resolve(&r.resources.root, key)?)?)
        }
        Kind::Prefabs => r.prefab_thumbnail(key)?,
        Kind::Lighting => r.lighting_thumbnail(key)?,
        Kind::Models => r.thumbnail(Mesh { source: key.into(), ..Default::default() })?,
        Kind::Materials if project::ext(key) == "cube" => {
            let lut = crate::grade::Cube::load(&r.resources.root, key)?;
            image::RgbaImage::from_fn(180, 116, |x, y| {
                let ramp = glam::Vec3::splat(x as f32 / 179.);
                let channel = [glam::Vec3::ONE, glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z][(y / 29) as usize];
                image::Rgba((lut.sample(ramp * channel).extend(1.) * 255.).to_array().map(|v| v.round() as u8))
            })
        }
        Kind::Materials => {
            let mut m = Mesh { source: "sphere".into(), ..Default::default() };
            if project::ext(key) == "material" {
                m.material = key.into();
            } else {
                m.surface.maps = key.into();
            }
            r.thumbnail(m)?
        }
        Kind::Images => image::open(resolve(&r.resources.root, key)?)?.thumbnail(192, 144).into_rgba8(),
        _ => anyhow::bail!("This asset uses a type icon"),
    };
    Ok(eg::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}
impl Editor {
    pub(super) fn drawer_panel(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            for (tab, icon_name, name) in TABS {
                let label = if w >= 1280. || tab == self.drawer {
                    format!("{icon_name}  {name}")
                } else {
                    icon_name.into()
                };
                if flat(ui, label, self.drawer == tab).on_hover_text(name).clicked() {
                    if self.drawer == Drawer::Timeline && tab != Drawer::Timeline {
                        self.sequencer.scrub = false;
                        self.sequencer.playing = false;
                    }
                    if tab == Drawer::Script && self.script.code.is_empty() {
                        self.request(Command::OpenScript);
                    }
                    if tab == Drawer::Biomes {
                        self.show_biomes(0);
                    }
                    self.drawer = tab;
                }
            }
            right(ui, |ui| {
                if icon(ui, ic::CARET_DOWN, "Collapse tools", false).clicked() {
                    self.drawer_open = false;
                }
                if self.drawer == Drawer::Timeline && !self.scene.sequences.is_empty() {
                    let status = self
                        .recording_progress()
                        .map_or_else(|| "Export movie".into(), |(d, n)| format!("{d} / {n} frames"));
                    if flat(ui, format!("{}  {status}", ic::FILM_STRIP), self.movie.open).clicked() {
                        self.movie.open = !self.movie.open;
                    }
                }
                if self.drawer == Drawer::Timeline {
                    let label =
                        if w > 1150. { format!("{}  Record walk", ic::RECORD) } else { ic::RECORD.to_owned() };
                    if flat(ui, label, false)
                        .on_hover_text("Record player camera, contacts and step sounds   ·   F8")
                        .clicked()
                    {
                        self.request(Command::RecordWalk);
                    }
                }
                if self.drawer == Drawer::Assets
                    && w > 890.
                    && flat(ui, format!("{}  Import", ic::ARROW_LINE_DOWN), false).clicked()
                {
                    self.request(Command::Import);
                }
            });
        });
        line(ui);
        match self.drawer {
            Drawer::Assets => self.asset_browser(ui, r),
            Drawer::Biomes => self.biome_drawer(ui, r),
            Drawer::Fracture => self.fracture_drawer(ui),
            Drawer::Motion => self.motion_drawer(ui, r),
            Drawer::Lamps => self.lamps_panel(ui, r),
            Drawer::Model => self.inspect_model(ui, r),
            Drawer::Timeline => self.sequence(ui, r),
            Drawer::Logic => self.connections(ui),
            Drawer::Script => self.script_editor(ui),
            Drawer::Shaders => self.shader_pad.ui(ui, r),
            Drawer::Mixer => self.mixer(ui),
            Drawer::Profiler => self.profiler(ui, r),
            Drawer::Console => self.console(ui),
        }
    }
    fn asset_browser(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let width = ui.available_width();
        let query = self.filter.to_lowercase();
        let mut list = Vec::new();
        for &k in &[
            Kind::Models,
            Kind::Materials,
            Kind::Profiles,
            Kind::Lighting,
            Kind::Prefabs,
            Kind::Scenes,
            Kind::Code,
            Kind::Audio,
            Kind::Images,
        ] {
            if !matches!(self.kind, Kind::All) && self.kind != k {
                continue;
            }
            if k == Kind::Materials {
                list.extend(material_folders(&self.assets));
            }
            list.extend(
                self.assets
                    .iter()
                    .filter(|s| {
                        if k != kind(s) || project::ext(s) == "dlgraph" {
                            return false;
                        }
                        if self.hide_raw
                            && self.kind == Kind::All
                            && k == Kind::Images
                            && (s.contains("/models/") || s.contains("/materials/"))
                        {
                            return false;
                        }
                        true
                    })
                    .cloned(),
            );
        }
        if matches!(self.kind, Kind::All | Kind::Models) {
            list.extend(BUILTINS.iter().map(|s| s.to_string()));
        }
        if self.kind == Kind::Audio {
            list.extend(SYNTH.iter().map(|s| s.to_string()));
        }
        list.retain(|s| s.to_lowercase().contains(&query) || stem(s).to_lowercase().contains(&query));
        ui.horizontal(|ui| {
            choices(
                ui,
                &mut self.kind,
                &[
                    Kind::All,
                    Kind::Models,
                    Kind::Materials,
                    Kind::Profiles,
                    Kind::Lighting,
                    Kind::Audio,
                    Kind::Prefabs,
                    Kind::Code,
                    Kind::Images,
                    Kind::Scenes,
                ],
                106.,
            );
            ui.add_space(3.);
            ui.add_sized(
                [(width * 0.24).clamp(100., 270.), 24.],
                eg::TextEdit::singleline(&mut self.filter)
                    .hint_text(format!("{}  Search project", ic::MAGNIFYING_GLASS)),
            );
            quiet(
                ui,
                match list.len() {
                    1 => "1 item".into(),
                    n => format!("{n} items"),
                },
            );
            right(ui, |ui| {
                if width < 890. && icon(ui, ic::ARROW_LINE_DOWN, "Import files", false).clicked() {
                    self.request(Command::Import);
                }
                if icon(ui, ic::ARROWS_CLOCKWISE, "Reload project assets", false).clicked() {
                    self.request(Command::Reload);
                }
                if width > 680. {
                    if let Some(key) = &self.bake_preview {
                        if flat(ui, format!("{}  Use {}", ic::PLUS, stem(key)), false).clicked() {
                            self.request(Command::Asset(key.clone()));
                        }
                    } else {
                        quiet(ui, "Double-click to use or drag into the viewport");
                    }
                }
            });
        });
        if list.is_empty() {
            quiet(ui, "No matches. Drop an asset into the window to import it.");
        }
        let mut next = None;
        let height = (ui.available_height() - 11.).clamp(62., 155.);
        let width = (height * 1.19).clamp(107., 164.);
        ScrollArea::horizontal().id_salt("library items").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                for key in &list {
                    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let k = kind(key);
                    let name = stem(key);
                    let (glyph, color) = symbol(k);
                    let selected = self.bake_preview.as_deref() == Some(key);
                    let p = ui.painter_at(rect);
                    p.rect_filled(
                        rect,
                        5.,
                        if selected {
                            MARK
                        } else if response.hovered() {
                            EDGE
                        } else {
                            BAR
                        },
                    );
                    let window = Rect::from_min_max(rect.min, rect.max - vec2(0., 24.));
                    p.rect_filled(window, 4., FIELD);
                    if let Some(tex) = self.previews.get(key) {
                        let area = window.shrink(2.);
                        let dim = tex.resolution_vec2();
                        let size = dim * (area.width() / dim.x).min(area.height() / dim.y);
                        p.image(
                            tex.id(),
                            Rect::from_center_size(area.center(), size),
                            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                            Color::WHITE,
                        );
                    } else {
                        p.text(window.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(29.), color);
                        if next.is_none()
                            && matches!(
                                k,
                                Kind::Models
                                    | Kind::Materials
                                    | Kind::Images
                                    | Kind::Profiles
                                    | Kind::Prefabs
                                    | Kind::Lighting
                            )
                            && !self.preview_failures.contains(key)
                        {
                            next = Some(key.clone());
                        }
                    }
                    if selected {
                        p.rect_stroke(rect, 5., Pen::new(1.5, WARM), eg::StrokeKind::Inside);
                    }
                    p.text(
                        window.left_top() + vec2(6., 5.),
                        Align2::LEFT_TOP,
                        glyph,
                        FontId::proportional(13.),
                        color,
                    );
                    p.text(
                        rect.left_bottom() + vec2(7., -12.),
                        Align2::LEFT_CENTER,
                        &name,
                        FontId::proportional(11.75),
                        TEXT,
                    );
                    if response.clicked() {
                        self.bake_preview = Some(key.clone());
                    }
                    if response.double_clicked() {
                        self.request(Command::Asset(key.clone()));
                    }
                    response.dnd_set_drag_payload(key.clone());
                    response.context_menu(|ui| {
                        if ui.button("Use asset").clicked() {
                            self.request(Command::Asset(key.clone()));
                            ui.close();
                        }
                        if k == Kind::Models && ui.button("Replace selected mesh").clicked() {
                            if let Some(e) = self.scene.get_mut(self.selection.id()) {
                                let m = e.mesh.get_or_insert_default();
                                if m.source != *key {
                                    m.slots.clear();
                                    self.material_slot.clear();
                                }
                                m.source = key.clone();
                                m.part = -1;
                            }
                            ui.close();
                        }
                        if ui.button("Copy path").clicked() {
                            ui.ctx().copy_text(key.clone());
                            ui.close();
                        }
                    });
                    response.on_hover_text(format!("{name}  ·  {k:?}\n{key}"));
                }
            });
        });
        if let Some(key) = next {
            match thumb(r, &key) {
                Ok(image) => {
                    self.previews
                        .insert(key.clone(), ui.ctx().load_texture(key, image, eg::TextureOptions::LINEAR));
                }
                Err(e) => {
                    self.preview_failures.insert(key.clone());
                    self.log(format!("Preview {key}   {e:#}"));
                }
            }
        }
    }
    fn sequence(&mut self, ui: &mut Ui, r: &Renderer) {
        let mut audit = false;
        let mut trim = false;
        let seqs = &mut self.scene.sequences;
        let t = &mut self.sequencer;
        let mut delete = false;
        ui.horizontal_wrapped(|ui| {
            if icon(ui, ic::PLUS, "New sequence", false).clicked() {
                t.index = seqs.len();
                t.time = 0.;
                t.track = 0;
                t.playing = false;
                t.scrub = false;
                seqs.push(Sequence { name: format!("Take {}", t.index + 1), ..Default::default() });
            }
            t.index = t.index.min(seqs.len().saturating_sub(1));
            if seqs.is_empty() {
                quiet(ui, "Create a sequence, position the camera, then insert keys.");
                return;
            }
            let before = t.index;
            eg::ComboBox::from_id_salt("sequences")
                .selected_text(&seqs[t.index].name)
                .width(145.)
                .truncate()
                .show_ui(ui, |ui| {
                    for (i, s) in seqs.iter().enumerate() {
                        ui.selectable_value(&mut t.index, i, &s.name);
                    }
                });
            if t.index != before {
                t.track = 0;
                t.time = 0.;
            }
            let s = &mut seqs[t.index];
            if icon(ui, if t.playing { ic::PAUSE } else { ic::PLAY }, "Preview sequence", t.playing).clicked() {
                if t.time >= s.duration {
                    t.time = 0.;
                }
                t.playing = !t.playing;
                t.scrub = true;
            }
            if icon(ui, ic::STOP, "Leave preview · Esc", false).clicked() {
                t.playing = false;
                t.scrub = false;
            }
            if ui
                .add(eg::DragValue::new(&mut t.time).speed(0.01).range(0.0..=s.duration).suffix(" s"))
                .changed()
            {
                t.scrub = true;
            }
            quiet(ui, "of");
            ui.add(eg::DragValue::new(&mut s.duration).range(0.1..=86400.).speed(0.05).suffix(" s"));
            ui.checkbox(&mut s.looping, "Loop");
            ui.checkbox(&mut s.autoplay, "Autoplay");
            let target = self.selection.id();
            let label = if target == 0 { "Camera key" } else { "Object key" };
            if flat(ui, format!("{}  {label}", ic::DIAMOND), false)
                .on_hover_text("Capture the current edit pose at the playhead")
                .clicked()
            {
                let key = if let Some(e) = self.scene.entities.iter().find(|e| e.id == target) {
                    Keyframe { time: t.time, transform: e.transform.clone(), ..Default::default() }
                } else {
                    Keyframe::camera(t.time, &self.camera)
                };
                let n = s.tracks.iter().position(|tr| tr.target == target).unwrap_or_else(|| {
                    s.tracks.push(Track { target, ..Default::default() });
                    s.tracks.len() - 1
                });
                t.track = n;
                s.tracks[n].insert(key);
                t.scrub = true;
            }
            if icon(ui, ic::BACKSPACE, "Delete key at the playhead", false).clicked()
                && let Some(tr) = s.tracks.get_mut(t.track)
            {
                tr.keys.retain(|k| (k.time - t.time).abs() > 0.015);
            }
            if flat(ui, "Edit pose", false)
                .on_hover_text("Bring the sampled track into the editor for changes")
                .clicked()
            {
                if let Some(tr) = s.tracks.get(t.track) {
                    let sample = Sequence { tracks: vec![tr.clone()], ..Default::default() };
                    sample.apply(t.time, &mut self.camera, &mut self.scene.entities);
                    self.camera.lens = None;
                    self.selection =
                        if tr.target == 0 { Selection::World } else { Selection::Object(tr.target) };
                }
                t.scrub = false;
                t.playing = false;
            }
            ui.menu_button("Lens", |ui| {
                ui.set_width(275.);
                ui.checkbox(&mut s.part_plants, "Part plants on a walk")
                    .on_hover_text("The eye path drives a body that bends flexible surfaces.");
                if s.part_plants {
                    if let Some(track)=&s.walker{
                        quiet(ui,format!("Saved path · {} keys",track.keys.len()));
                        if ui.button("Follow camera instead").clicked(){
                            s.walker=None;
                        }
                    }else if ui.add_enabled(
                        s.tracks.iter().any(|t|t.target==0 && !t.keys.is_empty()),
                        eg::Button::new("Keep walk and reframe camera"),
                    )
                    .on_hover_text("Remember the current walk. Move the camera keys to film the path from outside.")
                    .clicked() {
                        s.keep_walk();
                    }
                }
                subject_controls(ui,s,&self.scene.entities,&self.scene.post);
                let locked=s.subject.as_ref().is_some_and(|c|c.focus);
                let Some(key) = s
                    .tracks
                    .iter_mut()
                    .find(|tr| tr.target == 0)
                    .and_then(|tr| tr.keys.iter_mut().find(|k| (k.time - t.time).abs() < 0.015))
                else {
                    quiet(ui, "Select a camera key in the timeline.");
                    return;
                };
                let mut manual = key.lens.is_some();
                if ui.checkbox(&mut manual, "Override shot optics").changed() {
                    key.lens = manual.then(|| Lens::from_post(&self.scene.post));
                }
                if let Some(lens) = &mut key.lens {
                    if !locked{value(ui, "Focus (m)", &mut lens.focus, 0.05..=5000., 0.02);}
                    slider(ui, "Aperture", &mut lens.aperture, 0.0..=2.);
                }
            });
            ui.menu_button("Sound", |ui| {
                let mut any = false;
                for e in &self.scene.entities {
                    if let Some(sound) = &e.sound
                        && !sound.clip.is_empty()
                    {
                        any = true;
                        let found =
                            s.sounds.iter().position(|c| c.source == e.id && (c.time - t.time).abs() < 0.016);
                        let label = if found.is_some() { "Remove" } else { "Cue" };
                        if ui.button(format!("{label}  {}", e.name)).on_hover_text(&sound.clip).clicked() {
                            if let Some(i) = found {
                                s.sounds.remove(i);
                            } else {
                                s.sounds.push(SoundMarker { source: e.id, time: t.time });
                                s.sounds.sort_by(|a, b| a.time.total_cmp(&b.time));
                            }
                            ui.close();
                        }
                    }
                }
                if !any {
                    quiet(ui, "Add an audio source to the scene first.");
                }
            });
            if !s.contacts.is_empty() {
                ui.menu_button(format!("{}  Steps", ic::FOOTPRINTS), |ui| {
                    let Some(index) = s
                        .contacts
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| (a.time - t.time).abs().total_cmp(&(b.time - t.time).abs()))
                        .map(|(i, _)| i)
                    else {
                        return;
                    };
                    ui.set_min_width(246.);
                    ui.horizontal(|ui| {
                        if icon(ui, ic::CARET_LEFT, "Previous contact", false).clicked() {
                            t.time = s.contacts[index.saturating_sub(1)].time;
                            t.scrub = true;
                            t.playing = false;
                        }
                        if flat(ui, format!("Step {} of {}", index + 1, s.contacts.len()), false).clicked() {
                            t.time = s.contacts[index].time;
                            t.scrub = true;
                            t.playing = false;
                        }
                        if icon(ui, ic::CARET_RIGHT, "Next contact", false).clicked() {
                            t.time = s.contacts[(index + 1).min(s.contacts.len() - 1)].time;
                            t.scrub = true;
                            t.playing = false;
                        }
                    });
                    let lo = if index == 0 { 0. } else { s.contacts[index - 1].time };
                    let hi = s.contacts.get(index + 1).map_or(s.duration, |c| c.time).min(s.duration).max(lo);
                    let evt = &mut s.contacts[index];
                    let old = evt.time;
                    value(ui, "Time (s)", &mut evt.time, lo..=hi, 0.002);
                    if evt.time != old {
                        t.time = evt.time;
                        t.scrub = true;
                        t.playing = false;
                    }
                    if let Some(sound) = &mut evt.sound {
                        file(
                            ui,
                            "Sound",
                            &mut sound.clip,
                            SYNTH
                                .iter()
                                .copied()
                                .chain(self.assets.iter().filter(|s| project::is_audio(s)).map(String::as_str)),
                            "Mute",
                        );
                        slider(ui, "Gain", &mut sound.gain, 0.0..=3.);
                        slider(ui, "Pitch", &mut sound.pitch, 0.35..=2.);
                    }
                    let mut offset = Vec2::ZERO;
                    let mut moved = evt.position.xz();
                    value(ui, "East (m)", &mut moved.x, -50000.0..=50000., 0.003);
                    value(ui, "South (m)", &mut moved.y, -50000.0..=50000., 0.003);
                    if moved != evt.position.xz() {
                        offset = moved - evt.position.xz();
                        evt.position = Vec3::new(
                            moved.x,
                            r.resources.field.as_ref().map_or(evt.position.y, |f| f.height(moved)),
                            moved.y,
                        );
                    }
                    for mark in &mut evt.marks {
                        mark.center += offset;
                        ui.push_id(format!("{:?}", mark.kind), |ui| {
                            combo(ui, "Print", &mut mark.kind, Print::ALL);
                            slider(ui, "Pressure", &mut mark.pressure, 0.01..=4.);
                            value(ui, "Length (m)", &mut mark.length, 0.025..=1.6, 0.002);
                            value(ui, "Heading (°)", &mut mark.yaw, -3600.0..=3600., 0.5);
                        });
                    }
                    if ui.button("Remove contact").clicked() {
                        s.contacts.remove(index);
                        ui.close();
                    }
                });
            }
            if flat(ui, "Clearance", false)
                .on_hover_text(
                    "Inspect 120 poses of the selected track against static meshes, including vegetation",
                )
                .clicked()
            {
                t.playing = false;
                audit = true;
            }
            if let Some((n, i, hits)) = &t.check
                && *n == t.index
                && *i == t.track
            {
                if hits.is_empty() {
                    ui.colored_label(MINT, "Clear");
                } else {
                    ui.menu_button(format!("{} contacts", hits.len()), |ui| {
                        let generated=hits.iter().filter(|h|h.site.is_some() && !h.locked).count();
                        if generated>0 {
                            if ui.button(format!("Exclude {generated} generated instances"))
                                .on_hover_text("Remove only these sites from scatter. Undo restores them together. Authored and locked objects stay in place.")
                                .clicked() {
                                trim=true;
                                ui.close();
                            }
                            ui.separator();
                        }
                        for hit in hits.iter().take(80) {
                            if ui.button(format!("{:.2} s    {}", hit.time, hit.name)).clicked() {
                                t.time = hit.time;
                                t.scrub = true;
                                t.playing = false;
                                self.selection = Selection::Object(hit.id);
                                ui.close();
                            }
                        }
                    });
                }
            }
            ui.menu_button(ic::DOTS_THREE, |ui| {
                text(ui, "Name", &mut s.name);
                if !s.tracks.is_empty() && ui.button("Remove selected track").clicked() {
                    s.tracks.remove(t.track.min(s.tracks.len() - 1));
                    t.track = 0;
                    ui.close();
                }
                if ui.button("Remove sequence").clicked() {
                    delete = true;
                    ui.close();
                }
            });
        });
        if delete {
            seqs.remove(t.index);
            *t = Default::default();
            return;
        }
        let Some(s) = seqs.get_mut(t.index) else { return };
        ScrollArea::vertical().id_salt("timeline tracks").show(ui, |ui| {
            let h = 29.
                + ((s.tracks.len() + (!s.sounds.is_empty()) as usize + (!s.contacts.is_empty()) as usize).max(1)
                    as f32)
                    * 27.;
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click_and_drag());
            let a = rect.left() + 146.;
            let b = rect.right() - 14.;
            let time_to_x = |sec: f32| a + (b - a) * sec / s.duration;
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 4., FIELD);
            let n = ((b - a) / 65.).max(2.) as usize;
            for i in 0..=n {
                let sec = s.duration * i as f32 / n as f32;
                let x = time_to_x(sec);
                p.vline(x, rect.y_range(), Pen::new(1., EDGE));
                p.text(
                    pos2(x, rect.top() + 5.),
                    Align2::CENTER_TOP,
                    format!("{sec:.1}"),
                    FontId::proportional(10.5),
                    SUB,
                );
            }
            for (i, tr) in s.tracks.iter().enumerate() {
                let y = rect.top() + 39. + i as f32 * 27.;
                let label = self
                    .scene
                    .entities
                    .iter()
                    .find(|e| e.id == tr.target)
                    .map_or("Camera", |e| e.name.as_str());
                p.hline(rect.x_range(), y - 13., Pen::new(1., EDGE));
                let paint = p.with_clip_rect(
                    Rect::from_min_max(rect.min, pos2(a - 6., rect.bottom())).intersect(ui.clip_rect()),
                );
                paint.text(
                    pos2(rect.left() + 9., y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(12.5),
                    if t.track == i { WARM } else { SUB },
                );
                if let Some((n, row, hits)) = &t.check
                    && *n == t.index
                    && *row == i
                {
                    for hit in hits {
                        p.vline(time_to_x(hit.time), y - 11.0..=y + 11., Pen::new(2., ALERT));
                    }
                }
                for k in &tr.keys {
                    let c = pos2(time_to_x(k.time), y);
                    let color = if (k.time - t.time).abs() < 0.02 && i == t.track { WARM } else { SKY };
                    if k.lens.is_some() {
                        p.circle_stroke(c, 7., Pen::new(1., MINT));
                    }
                    p.add(eg::Shape::convex_polygon(
                        [vec2(-5., 0.), vec2(0., -5.), vec2(5., 0.), vec2(0., 5.)].map(|d| c + d).into(),
                        color,
                        Pen::NONE,
                    ));
                }
            }
            let sound_y = rect.top() + 39. + s.tracks.len() as f32 * 27.;
            if !s.sounds.is_empty() {
                p.hline(rect.x_range(), sound_y - 13., Pen::new(1., EDGE));
                p.text(
                    pos2(rect.left() + 9., sound_y),
                    Align2::LEFT_CENTER,
                    "Sound cues",
                    FontId::proportional(12.5),
                    MINT,
                );
                for m in &s.sounds {
                    let name = self
                        .scene
                        .entities
                        .iter()
                        .find(|e| e.id == m.source)
                        .map_or("Missing", |e| e.name.as_str());
                    let x = time_to_x(m.time);
                    p.vline(x, sound_y - 10.0..=sound_y + 10., Pen::new(2., MINT));
                    p.text(pos2(x + 6., sound_y), Align2::LEFT_CENTER, name, FontId::proportional(11.), SUB);
                }
            }
            let contact_y = sound_y + if s.sounds.is_empty() { 0. } else { 27. };
            if !s.contacts.is_empty() {
                p.hline(rect.x_range(), contact_y - 13., Pen::new(1., EDGE));
                p.text(
                    pos2(rect.left() + 9., contact_y),
                    Align2::LEFT_CENTER,
                    "Foot contacts",
                    FontId::proportional(12.5),
                    MINT,
                );
                for evt in &s.contacts {
                    if evt.time > s.duration {
                        continue;
                    }
                    let x = time_to_x(evt.time);
                    let selected = (evt.time - t.time).abs() < 0.02;
                    let color = if selected { WARM } else { MINT };
                    p.vline(x, contact_y - 7.0..=contact_y + 7., Pen::new(1.5, color));
                    for m in &evt.marks {
                        let y = if m.kind == Print::Right { -6. } else { 6. };
                        p.circle_filled(pos2(x, contact_y + y), 3.5, color);
                    }
                }
            }
            let x = time_to_x(t.time);
            p.vline(x, rect.y_range(), Pen::new(1.8, WARM));
            p.circle_filled(pos2(x, rect.top() + 3.), 4., WARM);
            if (response.clicked() || response.dragged())
                && let Some(at) = response.interact_pointer_pos()
            {
                t.track = (((at.y - rect.top() - 26.) / 27.).floor().max(0.) as usize)
                    .min(s.tracks.len().saturating_sub(1));
                if at.x >= a - 6. {
                    t.time = ((at.x - a) / (b - a).max(1.)).clamp(0., 1.) * s.duration;
                    if response.clicked() && at.y >= contact_y - 12. && !s.contacts.is_empty() {
                        if let Some(m) = s.contacts.iter().min_by(|a, b| {
                            (time_to_x(a.time) - at.x).abs().total_cmp(&(time_to_x(b.time) - at.x).abs())
                        }) && (time_to_x(m.time) - at.x).abs() < 12.
                        {
                            t.time = m.time.min(s.duration);
                        }
                    } else if response.clicked()
                        && at.y >= sound_y - 12.
                        && let Some(m) = s.sounds.iter().find(|m| (time_to_x(m.time) - at.x).abs() < 10.)
                    {
                        t.time = m.time;
                    } else if response.clicked()
                        && let Some(track) = s.tracks.get(t.track)
                        && let Some(k) = track.keys.iter().min_by(|a, b| {
                            (time_to_x(a.time) - at.x).abs().total_cmp(&(time_to_x(b.time) - at.x).abs())
                        })
                        && (time_to_x(k.time) - at.x).abs() < 8.
                    {
                        t.time = k.time;
                    }
                    t.scrub = true;
                    t.playing = false;
                }
            }
        });
        if trim && let Some((_, _, hits)) = t.check.take() {
            match crate::clearance::exclude_generated(&mut self.scene, &r.resources, &hits) {
                Ok(n) => self
                    .log(format!("Excluded {n} generated instances. Run Clearance to see remaining contacts.")),
                Err(e) => self.error(e),
            }
        } else if audit {
            match crate::clearance::check(&self.scene, &r.resources, t.index, t.track, 120, 0.02) {
                Ok(hits) => t.check = Some((t.index, t.track, hits)),
                Err(e) => self.error(e),
            }
        }
    }
    pub(super) fn rule_form(&mut self, ui: &mut Ui) {
        let id = self.selection.id();
        let options: Vec<_> = self.scene.entities.iter().map(|e| (e.id, e.name.clone())).collect();
        let sequences = self.scene.sequences.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        let Some(e) = self.scene.get_mut(id) else {
            ui.horizontal(|ui| {
                quiet(ui, "Select an object to connect events to actions.");
                if flat(ui, "Create trigger", false).clicked() {
                    self.request(Command::Add("trigger".into()));
                }
            });
            return;
        };
        let index = &mut self.logic_index;
        *index = (*index).min(e.rules.len().saturating_sub(1));
        ui.horizontal_wrapped(|ui| {
            ui.strong(&e.name);
            ui.separator();
            for (i, rule) in e.rules.iter().enumerate() {
                if flat(ui, format!("{:?} → {:?}", rule.when, rule.action), *index == i).clicked() {
                    *index = i;
                }
            }
            if icon(ui, ic::PLUS, "New connection", false).clicked() {
                *index = e.rules.len();
                e.rules.push(Rule::default());
            }
            if !e.rules.is_empty() && icon(ui, ic::TRASH, "Remove selected connection", false).clicked() {
                e.rules.remove(*index);
                *index = index.saturating_sub(1);
            }
        });
        let Some(link) = e.rules.get_mut(*index) else {
            quiet(ui, "Add a connection to define a behavior.");
            return;
        };
        let event = (link.when, link.event.clone(), link.interval, link.radius);
        let assets = &self.assets;
        ScrollArea::both().id_salt("rule graph").auto_shrink([false, false]).show(ui, |ui| {
            let width = ((ui.available_width() - 115.) / 3.).max(218.);
            ui.horizontal_top(|ui| {
                let node = |ui: &mut Ui, name: &str, color: Color, body: &mut dyn FnMut(&mut Ui)| {
                    panel(FIELD, 9).corner_radius(5.).stroke(Pen::new(1., EDGE)).show(ui, |ui| {
                        ui.set_width(width);
                        ui.colored_label(color, Rich::new(name).strong());
                        ui.visuals_mut().widgets.inactive.weak_bg_fill = BAR;
                        body(ui);
                    });
                };
                let arrow = |ui: &mut Ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(12., 56.), Sense::hover());
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        ic::ARROW_RIGHT,
                        FontId::proportional(19.),
                        SUB,
                    );
                };
                node(ui, "When", SKY, &mut |ui| {
                    combo(ui, "Event", &mut link.when, Trigger::ALL);
                    if matches!(
                        link.when,
                        Trigger::Signal | Trigger::Key | Trigger::Contact | Trigger::Footfall
                    ) {
                        text(ui, "Name", &mut link.event);
                    }
                    match link.when {
                        Trigger::Timer => value(ui, "Interval", &mut link.interval, 0.016..=86400., 0.1),
                        Trigger::Enter | Trigger::Leave => {
                            value(ui, "Radius", &mut link.radius, 0.0..=65000., 0.05)
                        }
                        _ => {}
                    }
                    ui.checkbox(&mut link.once, "Only once");
                });
                arrow(ui);
                node(ui, "Condition", WARM, &mut |ui| {
                    text(ui, "Variable", &mut link.variable);
                    if !link.variable.is_empty() {
                        value(ui, "At least", &mut link.minimum, -1e9..=1e9, 0.25);
                    }
                    value(ui, "Delay (s)", &mut link.delay, 0.0..=86400., 0.05);
                    if link.variable.is_empty() {
                        quiet(ui, "Leave empty to run unconditionally.");
                    }
                });
                arrow(ui);
                node(ui, "Then", MINT, &mut |ui| {
                    combo(ui, "Action", &mut link.action, Action::ALL);
                    if !matches!(
                        link.action,
                        Action::SetSun
                            | Action::SetRain
                            | Action::SetVariable
                            | Action::AddVariable
                            | Action::Signal
                            | Action::Message
                            | Action::Win
                            | Action::Respawn
                            | Action::Objective
                            | Action::ClearGuide
                            | Action::Disconnect
                            | Action::LoadScene
                            | Action::Sequence
                    ) {
                        row(ui, "Target", |ui| {
                            let name = options
                                .iter()
                                .find(|(id, _)| *id == link.target)
                                .map_or("Self", |(_, n)| n.as_str());
                            eg::ComboBox::from_id_salt("target")
                                .selected_text(name)
                                .truncate()
                                .width(ui.available_width())
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut link.target, 0, "Self");
                                    for (id, n) in &options {
                                        ui.selectable_value(&mut link.target, *id, format!("{n}   #{id}"));
                                    }
                                });
                        });
                    }
                    match link.action {
                        Action::Translate | Action::Impulse | Action::Rotate | Action::Spawn => {
                            vector(ui, "Vector", &mut link.vector, 0.05)
                        }
                        Action::Message
                        | Action::Objective
                        | Action::Collect
                        | Action::Score
                        | Action::Win
                        | Action::AddVariable
                        | Action::SetVariable
                        | Action::Signal => text(ui, "Text / ID", &mut link.text),
                        Action::Guide => value(ui, "Lift (m)", &mut link.value, -25.0..=200., 0.05),
                        Action::LoadScene => file(
                            ui,
                            "Level",
                            &mut link.text,
                            assets.iter().filter(|s| project::ext(s) == "dream").map(String::as_str),
                            "Choose",
                        ),
                        Action::Sequence => {
                            file(ui, "Name", &mut link.text, sequences.iter().map(String::as_str), "Choose")
                        }
                        Action::PlaySound => file(
                            ui,
                            "Clip",
                            &mut link.text,
                            SYNTH
                                .iter()
                                .copied()
                                .chain(assets.iter().filter(|k| project::is_audio(k)).map(String::as_str)),
                            "From object",
                        ),
                        _ => {}
                    }
                    if matches!(
                        link.action,
                        Action::SetSun
                            | Action::SetRain
                            | Action::SetVariable
                            | Action::AddVariable
                            | Action::Collect
                            | Action::Score
                            | Action::Message
                            | Action::Damage
                            | Action::Emit
                            | Action::PlaySound
                            | Action::Animate
                    ) {
                        value(ui, "Value", &mut link.value, -1e9..=1e9, 0.1);
                    }
                });
            });
        });
        if event.0 != link.when {
            link.event.clear();
        }
        if event != (link.when, link.event.clone(), link.interval, link.radius) {
            link.diagram.input = None;
        }
    }
    fn script_editor(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let name = if self.script.path.is_empty() { "New behavior" } else { &self.script.path };
            quiet(ui, format!("{name}{}", if self.script.dirty { "  •" } else { "" }));
            if flat(ui, "Open selected", false).clicked() {
                self.request(Command::OpenScript);
            }
            if flat(ui, "Example", false).clicked() && !self.script.dirty {
                self.script.code = crate::script::EXAMPLE.into();
                self.script.dirty = true;
            }
            if primary(ui, "Compile & save", MINT).clicked() {
                self.request(Command::SaveScript);
            }
            ui.label(Rich::new(ic::INFO).size(16.).color(SKY)).on_hover_text(concat!(
                "Rhai · 60 ticks per second\n",
                "Read dt, time, player_x, player_y, player_z, score, interact, hit.\n",
                "Edit x, y, z, rx, ry, rz, visible, state, message or signal."
            ));
        });
        ScrollArea::both().id_salt("behavior source").auto_shrink([false, false]).show(ui, |ui| {
            let ed = eg::TextEdit::multiline(&mut self.script.code)
                .code_editor()
                .desired_width(ui.available_width())
                .desired_rows(10);
            if ui.add(ed).changed() {
                self.script.dirty = true;
            }
        });
    }
    fn mixer(&mut self, ui: &mut Ui) {
        let mut preview = false;
        let mut stop = false;
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.audio_enabled, "Enable audio");
            ui.separator();
            if flat(ui, format!("{}  Audition", ic::PLAY), false)
                .on_hover_text("Preview the selected object's clip")
                .clicked()
            {
                preview = true;
            }
            if icon(ui, ic::STOP, "Stop preview", false).clicked() {
                stop = true;
            }
            quiet(ui, format!("{} voices", self.audio.as_ref().map_or(0, Audio::voices)));
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().slider_width = (ui.available_width() / 5. - 67.).clamp(50., 145.);
            for (i, label) in ["Master", "Effects", "Ambience", "Dialogue", "Music"].into_iter().enumerate() {
                ui.vertical(|ui| {
                    ui.set_width(ui.spacing().slider_width + 57.);
                    ui.colored_label(if i == 0 { MINT } else { TEXT }, label);
                    let v =
                        if i == 0 { &mut self.scene.mixer.master } else { &mut self.scene.mixer.buses[i - 1] };
                    ui.add(eg::Slider::new(v, 0.0..=1.5).max_decimals(2));
                });
            }
        });
        if stop && let Some(a) = self.audio.as_mut() {
            a.stop();
        }
        if preview && !self.quiet && self.audio_enabled {
            let result = (|| -> Result<()> {
                let mut sound = self
                    .scene
                    .get(self.selection.id())
                    .and_then(|e| e.sound.clone())
                    .context("Select an object that has an audio component")?;
                sound.looping = false;
                sound.spatial = false;
                if self.audio.is_none() {
                    self.audio = Some(Audio::new()?);
                }
                self.audio.as_mut().unwrap().play(
                    root_of(&self.path),
                    Cue { id: 0, position: self.camera.position, sound },
                    &self.camera,
                    &self.scene.mixer,
                )
            })();
            if let Err(e) = result {
                self.error(e);
            }
        }
    }
    fn profiler(&mut self, ui: &mut Ui, r: &Renderer) {
        let stats = &r.stats;
        let ms = self.mean_ms();
        ui.horizontal_wrapped(|ui| {
            for (label, show) in [
                ("Frame", ProfilePage::Frame),
                ("Objects", ProfilePage::Objects),
                ("Textures", ProfilePage::Textures),
                ("Trace", ProfilePage::Trace),
            ] {
                if flat(ui, label, self.profile_page == show).clicked() {
                    self.profile_page = show;
                }
            }
            ui.separator();
            if self.profile_page == ProfilePage::Trace {
                self.trace_view_controls(ui);
                return;
            }
            ui.strong(&r.gpu.info.name);
            quiet(ui, format!("{:?}", r.gpu.info.backend));
            ui.separator();
            ui.colored_label(
                MINT,
                if self.quiet {
                    "Fixed timestep".into()
                } else {
                    format!("{:.1} FPS   {:.2} ms", 1000. / ms.max(0.05), ms)
                },
            );
            quiet(
                ui,
                format!(
                    "Renderer CPU {:.2} ms    ·    {} visible    ·    {} particles    ·    {} lights",
                    stats.cpu_ms, stats.visible, stats.particles, stats.lights
                ),
            );
        });
        match self.profile_page {
            ProfilePage::Textures => return self.texture_costs(ui, r),
            ProfilePage::Objects => return self.object_costs(ui, r),
            ProfilePage::Trace => return self.trace_ui(ui),
            ProfilePage::Frame => {}
        }
        let width = ui.available_width();
        ScrollArea::both().show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2((width * 0.39).max(188.), 79.), Sense::hover());
                    let p = ui.painter_at(rect);
                    p.rect_filled(rect, 4., FIELD);
                    let y = |x: f32| rect.bottom() - x / 40. * rect.height();
                    for v in [8.33, 16.67, 33.33] {
                        p.hline(rect.x_range(), y(v), Pen::new(1., EDGE));
                        p.text(
                            pos2(rect.left() + 5., y(v)),
                            Align2::LEFT_CENTER,
                            format!("{v:.1} ms"),
                            FontId::proportional(10.),
                            SUB,
                        );
                    }
                    let points = self
                        .frame_times
                        .iter()
                        .rev()
                        .enumerate()
                        .map(|(i, &dt)| pos2(rect.right() - i as f32 * rect.width() / 239., y(dt)))
                        .collect();
                    p.add(eg::Shape::line(points, Pen::new(1.6, MINT)));
                    quiet(ui, "Frame time · 240 frames · includes presentation");
                });
                ui.add_space(8.);
                ui.vertical(|ui| {
                    ui.set_min_width(199.);
                    quiet(ui, format!("Draws     {} + {} shadows", stats.draws, stats.shadow_draws));
                    quiet(ui, format!("Triangles     {:.2} M", stats.triangles as f64 / 1e6));
                    quiet(
                        ui,
                        format!("LOD     {} / {} / {}", stats.objects[0], stats.objects[1], stats.objects[2]),
                    );
                    quiet(ui, format!("Meshes     {:.1} MiB", stats.meshes as f64 / 1048576.));
                    quiet(ui, format!("Textures     {:.1} MiB", stats.textures as f64 / 1048576.));
                    if stats.bent > 0 {
                        quiet(ui, format!("Bending     {} instances", stats.bent));
                    }
                    if stats.voxel_bytes > 0 {
                        quiet(
                            ui,
                            format!(
                                "Air     {:.1} MiB  ·  {} volumes",
                                stats.voxel_bytes as f64 / 1048576.,
                                stats.mist
                            ),
                        );
                    }
                    if stats.decals>0{
                        quiet(ui,format!("Decals     {}   ·   {} passes   ·   {:.2} MP",stats.decals,stats.decal_passes,stats.decal_pixels as f32/1e6));
                    }
                    if stats.stain_bytes > 0 {
                        quiet(ui, format!("Surface marks     {:.2} MiB", stats.stain_bytes as f64 / 1048576.));
                    }
                    if stats.soil_bytes > 0 {
                        quiet(
                            ui,
                            format!(
                                "Tracks     {} tiles, {:.0} KiB sent, {:.1} MiB",
                                stats.soil_pages,
                                stats.soil_texels as f64 / 256.,
                                stats.soil_bytes as f64 / 1048576.
                            ),
                        );
                    }
                });
                ui.vertical(|ui| {
                    if let Some(t) = &self.gpu_times {
                        for (label, v, color) in [
                            ("Shadows", t.shadows, WARM),
                            ("Geometry", t.geometry, SKY),
                            ("Volume", t.volume, Color::from_rgb(143, 189, 240)),
                            ("Lighting", t.lighting, MINT),
                            ("Post", t.post, Color::from_rgb(207, 170, 255)),
                        ] {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [69., 16.],
                                    eg::Label::new(Rich::new(label).size(12.)).halign(eg::Align::Min),
                                );
                                let (bar, _) = ui.allocate_exact_size(
                                    vec2((width * 0.2 - 15.).max(60.), 7.),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(bar, 3., FIELD);
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        bar.min,
                                        vec2(bar.width() * v / t.total.max(0.001), 7.),
                                    ),
                                    3.,
                                    color,
                                );
                                quiet(ui, format!("{v:.2} ms"));
                            });
                        }
                        ui.colored_label(MINT, format!("GPU     {:.2} ms", t.total));
                        ui.add_enabled(self.options.quality!=Quality::Low,eg::Checkbox::new(&mut self.options.terrain_prepass,"Depth-first terrain"))
                            .on_hover_text("Fill depth first so plants and rocks hide expensive soil shading. Low quality always draws directly.");
                        if stats.terrain_prepass_triangles>0{
                            quiet(ui,format!("Depth pass     {:.2} M triangles",stats.terrain_prepass_triangles as f64*1e-6));
                        }
                        ui.checkbox(&mut self.options.spatial_cutouts,"Clip leaf clusters").on_hover_text("Reject whole sections of dense leaf meshes outside the camera or active shadow rectangle.");
                        if stats.sector_triangles>0{quiet(ui,format!("Skipped    {:.2} M triangles",stats.sector_triangles as f64*1.0e-6));}
                        ui.checkbox(&mut self.options.occlusion, "Cull hidden detail").on_hover_text("Check GPU timing with this on and off. The extra pass helps when opaque objects hide many meshes.");
                        if self.options.occlusion {
                            quiet(
                                ui,
                                format!(
                                    "{} hidden · {:.2}M triangles",
                                    t.hidden,
                                    t.hidden_triangles as f32 / 1e6
                                ),
                            );
                        }
                    } else {
                        quiet(ui, "Waiting for GPU timestamps");
                    }
                });
            })
        });
    }
    fn object_costs(&mut self, ui: &mut Ui, r: &Renderer) {
        let Some(rows) = &r.geometry_costs else {
            quiet(ui, "Waiting for a submitted frame");
            return;
        };
        let max = rows.first().map_or(1, |v| v.triangles().max(1)) as f32;
        let mut picked = None;
        ScrollArea::both().id_salt("geometry costs").show(ui, |ui| {
            eg::Grid::new("object counts").num_columns(8).spacing(vec2(15., 6.)).striped(true).show(ui, |ui| {
                for title in ["Object", "Parts", "Triangles", "Full", "Medium", "Coarse", "Shadows", "Share"] {
                    quiet(ui, title);
                }
                ui.end_row();
                for row in rows {
                    let id = row.id;
                    let s = if id == 0 { Selection::Terrain } else { Selection::Object(id) };
                    if id == crate::render::GeometryCost::DECALS {
                        let active = self.options.view == ViewMode::Decals;
                        if flat(ui, &row.name, active).on_hover_text("Inspect shared decal coverage").clicked()
                        {
                            self.options.view = if active { ViewMode::Lit } else { ViewMode::Decals };
                        }
                    } else if flat(ui, &row.name, self.selection == s)
                        .on_hover_text(format!("Select {}   ·   #{}", row.name, id))
                        .clicked()
                    {
                        picked = Some(s);
                    }
                    ui.monospace(row.instances.to_string());
                    let tri = row.triangles();
                    ui.colored_label(SKY, format!("{tri}"));
                    for n in row.lod {
                        ui.monospace(format!("{n}"));
                    }
                    ui.monospace(format!("{}", row.casters()))
                        .on_hover_text(format!("Cascades   {:?}", row.shadows));
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(94., 7.), Sense::hover());
                        ui.painter().rect_filled(rect, 2., FIELD);
                        ui.painter().rect_filled(
                            Rect::from_min_size(rect.min, vec2(94. * tri as f32 / max, 7.)),
                            2.,
                            MINT,
                        );
                        quiet(ui, format!("{:.1}%", 100. * tri as f32 / r.stats.triangles.max(1) as f32));
                    });
                    ui.end_row();
                }
            });
        });
        if let Some(pick) = picked {
            self.select(pick);
            self.inspector_open = true;
        }
    }
    fn console(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if flat(ui, "Clear", false).clicked() {
                self.logs.clear();
            }
            if flat(ui, "Copy log", false).clicked() {
                ui.ctx().copy_text(self.logs.iter().cloned().collect::<Vec<_>>().join("\n"));
            }
            quiet(ui, format!("{} messages", self.logs.len()));
        });
        ScrollArea::vertical().id_salt("events").stick_to_bottom(true).show(ui, |ui| {
            for message in &self.logs {
                ui.label(Rich::new(message).monospace().size(12.).color(if message.starts_with("Error") {
                    ALERT
                } else {
                    SUB
                }));
            }
        });
    }
}
