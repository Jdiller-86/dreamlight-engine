//! Preview the actual scene mesh, its assigned materials and alternate triangle
//! lists in a private, neutral scene. No helper objects enter project data.
use super::{theme::*, *};
use crate::{
    assets::Model,
    fracture::stage::{SUBJECT, Stage},
    render::Options,
};
use egui::{Align2, FontId, Response, RichText as Rich, ScrollArea, Ui, Vec2 as V, vec2};
use egui_phosphor::regular as ic;
mod litter;
const IDENTIFIERS: [Id; 3] = [10, 11, 12];
const DETAIL: [&str; 3] = ["Full", "Medium", "Distant"];
const COLORS: [eg::Color32; 3] = [MINT, SKY, WARM];

#[derive(Clone, Copy, Debug, PartialEq, Default)]
enum Light {
    #[default]
    Studio,
    Daylight,
    Rim,
}
pub(super) struct Gallery {
    scene: Option<Scene>,
    cover: Option<litter::Swatch>,
    subject: Id,

    points: [Option<Vec3>; 3],
    camera: Camera,
    view: ViewMode,
    level: Option<usize>,
    state: Option<(Id, Option<usize>, Light, ViewMode)>,
    yaw: f32,
    tilt: f32,
    zoom: f32,
    pan: V,
    pan_scale: f32,
    fit_cache: Option<((String, i32, Vec3), f32)>,
    light: Light,
    turn: bool,
    moving: bool,
    wind: f32,
    time: f32,
    clip: usize,
}
impl Default for Gallery {
    fn default() -> Self {
        Self {
            scene: None,
            cover: None,
            subject: 0,
            points: [None; 3],
            camera: Camera::default(),
            view: ViewMode::Lit,
            level: None,
            state: None,
            yaw: -23.,
            tilt: 13.,
            zoom: 1.,
            pan: V::ZERO,
            pan_scale: 1.,
            fit_cache: None,
            light: Default::default(),
            turn: false,
            moving: false,
            wind: 0.55,
            time: 0.,
            clip: 0,
        }
    }
}
// Project lengths onto the plane through the specimen's center. This
// keeps the scale useful during dolly, zoom and model rotation.
fn draw_scale(painter: &eg::Painter, area: Rect, camera: &Camera, center: Vec3) {
    if area.width() < 617. || area.height() < 93. {
        return;
    }
    let depth = (center - camera.position).dot(camera.forward());
    let span = 2. * depth * (0.5 * camera.fov.to_radians()).tan();
    let per_pixel = span / area.height();
    if !per_pixel.is_finite() || per_pixel <= 0. {
        return;
    }
    let ideal = per_pixel * 143.;
    let base = 10_f32.powf(ideal.log10().floor());
    let units = if ideal >= 5. * base {
        5.
    } else if ideal >= 2. * base {
        2.
    } else {
        1.
    };
    let length = units * base;
    let label = if length >= 0.999 {
        format!("{length:.0} m")
    } else if length >= 0.00099 {
        format!("{:.0} mm", length * 1000.)
    } else {
        format!("{:.0} µm", length * 1e6)
    };
    let width = length / per_pixel;
    let caption = painter.layout_no_wrap(label, FontId::monospace(12.), TEXT);
    let card = Align2::RIGHT_BOTTOM
        .anchor_size(area.right_bottom() - vec2(10., 11.), vec2(width + caption.size().x + 31., 25.));
    painter.rect_filled(card, 5., eg::Color32::from_black_alpha(180));
    let start = card.left_center() + vec2(10., 0.);
    painter.line_segment([start, start + vec2(width, 0.)], eg::Stroke::new(1.5, TEXT));
    for i in 0..=4 {
        let h = if i % 2 == 0 { 4.5 } else { 2.5 };
        let p = start + vec2(i as f32 * 0.25 * width, 0.);
        painter.line_segment([p - vec2(0., h), p + vec2(0., h)], eg::Stroke::new(1.5, TEXT));
    }
    painter.galley(start + vec2(width + 11., -0.5 * caption.size().y), caption, TEXT);
}

fn budget(model: &Model, part: i32) -> Vec<(String, [usize; 3])> {
    let mut result = vec![];
    for part in model.parts_for(part) {
        let mesh = &part.geometry;
        let mut counts = [mesh.indices.len() / 3; 3];
        for (i, a) in mesh.lods.iter().enumerate() {
            counts[i + 1] = if a.is_empty() { counts[i] } else { a.len() / 3 };
        }
        let label = if part.material.slot.is_empty() {
            format!("Part {}", result.len() + 1)
        } else {
            part.material.slot.to_string()
        };
        result.push((label, counts));
    }
    result
}
fn formatted(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{},{:03},{:03}", n / 1_000_000, n / 1000 % 1000, n % 1000)
    } else if n >= 1000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}
impl Gallery {
    pub(super) fn close(&mut self, r: &mut Renderer) {
        if self.scene.take().is_some() {
            r.invalidate_shadows();
            self.state = None;
            self.fit_cache = None;
            self.cover = None;
        }
    }
    fn frame(&mut self) {
        self.zoom = 1.;
        self.pan = V::ZERO;
    }
    pub(super) fn world(&self, options: &mut Options) -> Option<(&Scene, &Camera)> {
        let scene = self.scene.as_ref()?;
        options.preview_lods = Some(IDENTIFIERS);
        options.grid = false;
        options.selected = 0;
        options.grade_split = false;
        options.preview_mask = 0;
        options.time = self.time;
        options.view = self.view;
        Some((scene, &self.camera))
    }
    fn advance(&mut self, item: &Entity, sky: &str, aspect: f32, dt: f32, r: &mut Renderer) {
        let Some(mesh) = item.mesh.as_ref() else {
            self.close(r);
            return;
        };
        let Some(bounds) = r.resources.bounds(mesh) else {
            self.close(r);
            return;
        };
        if self.subject != item.id {
            self.subject = item.id;
            self.tilt = if self.cover.is_some() { 33. } else { 13. };
            self.frame();
            self.clip = item.animation.as_ref().map_or(0, |a| a.clip);
            self.time = 0.;
        }
        let state = (item.id, self.level, self.light, self.view);
        if self.state != Some(state) {
            r.invalidate_shadows();
            self.state = Some(state);
        }
        if self.turn {
            self.yaw = (self.yaw + dt * 23.) % 360.;
        }
        if self.moving {
            self.time += dt;
        }
        let mut stage = Stage::new(item, bounds, sky);
        let radius = stage.radius;
        let comparison = self.level.is_none();
        let center = stage.origin - stage.full.transform.position;
        let key = (mesh.source.clone(), mesh.part, item.transform.scale);
        if self.fit_cache.as_ref().is_none_or(|(old, _)| *old != key)
            && let Some(model) = r.resources.mesh_model(mesh)
        {
            let mut radial = 0f32;
            for part in model.parts_for(mesh.part) {
                let rest = if mesh.part < 0 { model.rest[part.node] } else { glam::Mat4::IDENTITY };
                for vertex in &part.geometry.vertices {
                    let v = rest.transform_point3(vertex.p()) * item.transform.scale - center;
                    radial = radial.max(v.xz().length_squared());
                }
            }
            self.fit_cache = Some((key, radial.sqrt().max(0.001)));
        }
        let radial = self.fit_cache.as_ref().map_or(radius, |(_, s)| *s);
        let a = aspect.clamp(0.25, 6.);
        let (s, c) = self.tilt.to_radians().sin_cos();
        let v = bounds.half().y * item.transform.scale.y.abs() * c.abs() + s.abs() * radial;
        let columns = if comparison { 3. } else { 1. };
        let window = (radial * columns * 1.17 / a).max(v * 1.24).max(radius * 0.08);
        let spacing = 2. * window * a / columns;
        let half = (window / radius * self.zoom).clamp(0.012, 38.);
        self.pan_scale = 2. * half;
        let distance = if comparison { 13.5 } else { 5.5 };
        let mut cam = stage.camera(0., self.tilt, distance, 1.);
        cam.fov = (half / distance).atan().to_degrees() * 2.;
        if cam.fov < 5. {
            let want = radius * half / (2.5_f32).to_radians().tan();
            cam.position = stage.origin - cam.forward() * want;
            cam.fov = 5.;
        }
        stage.world.environment.shadow_distance = radius * distance * 1.6;
        if let Some(floor) = stage.world.get_mut(1).and_then(|e| e.mesh.as_mut()) {
            floor.surface.tint = if self.cover.is_some() {
                Vec3::new(0.113, 0.123, 0.136)
            } else {
                Vec3::new(0.024, 0.03, 0.041)
            };
        }
        stage.world.entities.retain(|e| e.id != SUBJECT);
        stage.world.environment.wind = self.wind;
        stage.world.name = "Model inspection".into();
        stage.world.post.vignette = 0.13;
        stage.world.post.sharpness = 0.13;
        match self.light {
            Light::Studio => {}
            Light::Daylight => {
                stage.world.environment.sun_azimuth = 211.;
                stage.world.environment.sun_altitude = 35.;
                stage.world.environment.sun_strength = 6.5;
                stage.world.environment.sun_radius = 1.3;
                stage.world.environment.sky_light = 0.86;
            }
            Light::Rim => {
                stage.world.environment.sun_azimuth = 33.;
                stage.world.environment.sun_altitude = 23.;
                stage.world.environment.sun_strength = 8.8;
                stage.world.environment.sun_radius = 1.7;
                stage.world.environment.sky_light = 0.46;
            }
        }
        // Move the edge light farther away for a consistent falloff across
        // all three samples. Recenter each copy about its scaled bounds.
        if let Some(key) = stage.world.get_mut(3) {
            key.transform.position *= 4.;
            if let Some(light) = &mut key.light {
                light.intensity *= 13.;
                light.range *= 4.;
            }
        }
        let has_clip = r.resources.model(&mesh.source).is_some_and(|m| !m.rig.clips.is_empty());
        self.points = [None; 3];
        for (level, &id) in IDENTIFIERS.iter().enumerate() {
            if self.level.is_some_and(|l| l != level) {
                continue;
            }
            let mut copy = stage.full.clone();
            copy.breakable = None;
            copy.body = None;
            copy.id = id;
            copy.name = DETAIL[level].into();
            if self.cover.is_some()
                && let Some(m) = &mut copy.mesh
            {
                m.cast_shadows = true;
            }
            if has_clip {
                copy.animation = Some(Animation { clip: self.clip, ..Default::default() });
            }
            let offset = if comparison { (level as f32 - 1.) * spacing } else { 0. };
            let position = stage.origin + Vec3::X * offset;
            // Match the viewing azimuth in all three columns.
            copy.transform.rotation.y =
                self.yaw + (-offset).atan2(cam.position.z.max(radius * 0.24)).to_degrees();
            copy.transform.position = position - copy.transform.quat() * center;
            if self.cover.is_some() {
                copy.transform.position.y -= 0.0195 * radius;
            }
            self.points[level] = Some(position);
            stage.world.entities.push(copy);
        }
        cam.position += radius * (cam.right() * self.pan.x + cam.up() * self.pan.y);
        self.camera = cam;
        self.scene = Some(stage.world);
    }
    pub(super) fn tools(&mut self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            let old = self.level;
            if flat(ui, "Compare", self.level.is_none()).clicked() {
                self.level = None;
            }
            for (i, label) in DETAIL.iter().enumerate() {
                if flat(ui, *label, self.level == Some(i)).clicked() {
                    self.level = Some(i);
                }
            }
            if self.level != old {
                self.frame();
            }
            ui.separator();
            if icon(ui, ic::ARROWS_CLOCKWISE, "Rotate the model", self.turn).clicked() {
                self.turn = !self.turn;
            }
            if icon(ui, ic::CORNERS_OUT, "Fit the model", false).clicked() {
                self.frame();
            }
            if ui.available_width() > 95. {
                right(ui, |ui| {
                    choices(
                        ui,
                        &mut self.view,
                        &[
                            ViewMode::Lit,
                            ViewMode::BaseColor,
                            ViewMode::Normals,
                            ViewMode::Roughness,
                            ViewMode::Metallic,
                            ViewMode::Shadows,
                            ViewMode::Occlusion,
                        ],
                        93.,
                    );
                    if ui.available_width() > 98. {
                        choices(ui, &mut self.light, &[Light::Studio, Light::Daylight, Light::Rim], 90.);
                    }
                });
            }
        });
    }
    pub(super) fn orbit(&mut self, ui: &Ui, response: &Response) {
        let rect = response.rect;
        let aspect = rect.aspect_ratio();
        let movement = ui.input(|i| i.pointer.delta());
        if response.dragged_by(eg::PointerButton::Secondary)
            || response.dragged_by(eg::PointerButton::Middle)
            || response.dragged() && ui.input(|i| i.modifiers.shift)
        {
            self.pan += vec2(-movement.x, movement.y) * (self.pan_scale / rect.height());
        } else if response.dragged() {
            self.yaw += movement.x * 0.47;
            self.tilt = (self.tilt + movement.y * 0.39).clamp(-82., 88.);
        }
        if response.hovered() {
            self.zoom = (self.zoom * (-0.0023 * ui.input(|i| i.smooth_scroll_delta.y)).exp()).clamp(0.044, 4.5);
        }
        if response.double_clicked() {
            self.frame();
        }
        let painter = ui.painter_at(rect);
        if self.level.is_none() {
            for (i, point) in self.points.iter().enumerate() {
                if let Some(p) = point.and_then(|p| self.camera.project(p, aspect)) {
                    let center = eg::pos2(rect.min.x + rect.width() * p.x, rect.min.y + 20.);
                    let box_rect = Rect::from_center_size(center, vec2(103., 22.));
                    if rect.contains_rect(box_rect) {
                        painter.rect_filled(box_rect, 4., eg::Color32::from_black_alpha(161));
                        painter.text(
                            center,
                            Align2::CENTER_CENTER,
                            format!("LOD {i}   {}", DETAIL[i]),
                            FontId::proportional(12.),
                            COLORS[i],
                        );
                    }
                }
            }
        }
        if let Some(&p) = self.points.iter().flatten().next() {
            draw_scale(&painter, rect, &self.camera, p);
        }
        let at = rect.left_bottom() + vec2(10., -11.);
        let galley = painter.layout_no_wrap(
            "Drag to turn    ·    Shift drag to pan    ·    Scroll to zoom".into(),
            FontId::proportional(12.),
            TEXT,
        );
        let hint = Align2::LEFT_BOTTOM.anchor_size(at, galley.size() + vec2(16., 10.));
        painter.rect_filled(hint, 5., eg::Color32::from_black_alpha(170));
        painter.galley(hint.min + vec2(8., 5.), galley, TEXT);
    }
}
impl Editor {
    pub(super) fn inspecting(&self) -> bool {
        self.drawer == Drawer::Model && self.drawer_open && self.game.is_none() && self.gallery.scene.is_some()
    }
    pub(super) fn prepare_gallery(&mut self, r: &mut Renderer, dt: f32) {
        if self.drawer == Drawer::Model
            && self.drawer_open
            && self.game.is_none()
            && let Some(item) = self.scene.get(self.selection.id())
        {
            let aspect = if self.viewport.is_positive() { self.viewport.aspect_ratio() } else { 1.65 };
            let preview = self.gallery.swatch(item, root_of(&self.path));
            self.gallery.advance(preview.as_ref().unwrap_or(item), &self.scene.environment.sky, aspect, dt, r);
        } else {
            self.gallery.close(r);
        }
    }
    pub(super) fn inspect_model(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let mut id = self.selection.id();
        let targets = self
            .scene
            .entities
            .iter()
            .filter(|e| e.mesh.is_some())
            .map(|e| (e.id, format!("{}    #{}", e.name, e.id)))
            .collect::<Vec<_>>();
        if id == 0
            && let Some(first) = targets.first()
        {
            id = first.0;
        }
        let narrow = ui.available_width() < 684.;
        ui.horizontal_wrapped(|ui| {
            eg::ComboBox::from_id_salt("object-gallery")
                .width(197.)
                .truncate()
                .selected_text(
                    targets.iter().find(|(k, _)| *k == id).map_or("Choose mesh", |(_, s)| s.as_str()),
                )
                .show_ui(ui, |ui| {
                    for (key, label) in targets {
                        ui.selectable_value(&mut id, key, label);
                    }
                });
            if self.selection.id() != id {
                self.select(Selection::Object(id));
            }
            if !narrow
                && let Some(mesh) = self.scene.get(id).and_then(|e| e.mesh.as_ref())
                && let Some(bounds) = r.resources.bounds(self.gallery.displayed(id, mesh))
            {
                let d = (bounds.max - bounds.min) * self.scene.get(id).unwrap().transform.scale.abs();
                if d.max_element() < 0.95 {
                    quiet(ui, format!("{:.1} × {:.1} × {:.1} mm", d.x * 1000., d.y * 1000., d.z * 1000.));
                } else {
                    quiet(ui, format!("{:.2} × {:.2} × {:.2} m", d.x, d.y, d.z));
                }
            }
            let gallery = &mut self.gallery;
            ui.separator();
            if let Some(cover) = gallery.cover.as_mut() {
                if let Some(single) = cover.controls(ui) {
                    gallery.level = single.then_some(0);
                    gallery.frame();
                }
                return;
            }
            if flat(ui, if gallery.moving { "Pause" } else { "Animate" }, gallery.moving)
                .on_hover_text("Run wind and the selected animation clip")
                .clicked()
            {
                gallery.moving = !gallery.moving;
            }
            if icon(ui, ic::SKIP_FORWARD, "Step one frame", false).clicked() {
                gallery.moving = false;
                gallery.time += 1. / 60.;
            }
            quiet(ui, "Wind");
            ui.add(eg::Slider::new(&mut gallery.wind, 0.0..=2.0).fixed_decimals(2));
            if let Some(m) =
                self.scene.get(id).and_then(|e| e.mesh.as_ref()).and_then(|m| r.resources.model(&m.source))
                && !m.rig.clips.is_empty()
            {
                eg::ComboBox::from_id_salt("tool-clip")
                    .width(136.)
                    .truncate()
                    .selected_text(m.rig.clips.get(gallery.clip).map_or("Choose clip", |c| &c.name))
                    .show_ui(ui, |ui| {
                        for (i, clip) in m.rig.clips.iter().enumerate() {
                            if ui.selectable_value(&mut gallery.clip, i, &clip.name).clicked() {
                                gallery.time = 0.;
                                gallery.moving = true;
                            }
                        }
                    });
                if let Some(clip) = m.rig.clips.get(gallery.clip) {
                    let mut at = gallery.time.rem_euclid(clip.duration.max(0.001));
                    if ui.add(eg::Slider::new(&mut at, 0.0..=clip.duration).suffix(" s")).changed() {
                        gallery.time = at;
                        gallery.moving = false;
                    }
                }
            }
        });
        let Some(mesh) = self.scene.get(id).and_then(|e| e.mesh.as_ref()) else {
            quiet(ui, "Select an object with a mesh to inspect its levels of detail.");
            return;
        };
        let mesh = self.gallery.displayed(id, mesh);
        let Some(model) = r.resources.mesh_model(mesh) else {
            quiet(ui, "Loading the selected mesh…");
            return;
        };
        let rows = budget(model, mesh.part);
        let total: [usize; 3] = std::array::from_fn(|i| rows.iter().map(|(_, a)| a[i]).sum());
        let mut level = self.gallery.level;
        ScrollArea::both().id_salt("parts-and-detail").auto_shrink([false, false]).show(ui, |ui| {
            let width = ui.available_width().clamp(611., 1450.);
            let left = (width * 0.24).min(297.);
            let col = (width - left - 29.) / 3.;
            let draw = |ui: &mut Ui, s: &str, counts: [usize; 3], all: bool, level: &mut Option<usize>| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    ui.add_sized(
                        [left, 19.],
                        eg::Label::new(if all {
                            Rich::new(s).color(TEXT).strong()
                        } else {
                            Rich::new(s).color(SUB)
                        })
                        .halign(eg::Align::Min)
                        .truncate(),
                    )
                    .on_hover_text(s);
                    for i in 0..3 {
                        let n = counts[i];
                        let ratio = n as f32 / counts[0].max(1) as f32;
                        ui.allocate_ui_with_layout(
                            vec2(col, 19.),
                            eg::Layout::left_to_right(eg::Align::Center),
                            |ui| {
                                if all
                                    && flat(ui, format!("LOD {i}"), *level == Some(i))
                                        .on_hover_text("Show this level alone")
                                        .clicked()
                                {
                                    *level = Some(i);
                                }
                                ui.label(Rich::new(formatted(n)).monospace().color(if all {
                                    COLORS[i]
                                } else {
                                    TEXT
                                }));
                                let available = ui.available_width().max(10.);
                                let (line, tip) =
                                    ui.allocate_exact_size(vec2(available - 4., 4.), eg::Sense::hover());
                                ui.painter().rect_filled(line, 1., EDGE);
                                ui.painter().rect_filled(
                                    Rect::from_min_size(line.min, vec2(line.width() * ratio.min(1.), 4.)),
                                    1.,
                                    COLORS[i],
                                );
                                tip.on_hover_text(format!("{:.1}% of full detail", ratio * 100.));
                            },
                        );
                    }
                });
            };
            draw(ui, "Triangles", total, true, &mut level);
            line(ui);
            if let Some(cover) = self.gallery.cover.as_mut() {
                cover.show_variants(ui, r, width);
            } else {
                for (slot, counts) in rows {
                    draw(ui, &slot, counts, false, &mut level);
                }
            }
        });
        if level != self.gallery.level {
            self.gallery.level = level;
            self.gallery.frame();
        }
    }
}
