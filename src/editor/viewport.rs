//! Projected handles and paint tools use the same camera matrices and field as the renderer.
use super::{theme::*, *};
use crate::runtime::Input;
use egui::{
    Align2, Color32 as Color, FontId, Key, Painter, PointerButton as Mouse, Pos2, Rect, Response, Sense,
    Stroke as Pen, Ui, Vec2 as V, pos2, vec2,
};
use egui_phosphor::regular as ic;
use glam::Mat4;
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
struct View<'a> {
    cam: &'a Camera,
    rect: Rect,
}
impl View<'_> {
    fn uv(&self, p: Pos2) -> Vec2 {
        let d = (p - self.rect.min) / self.rect.size();
        Vec2::new(d.x, d.y)
    }
    fn project(&self, p: Vec3) -> Option<Pos2> {
        let uv = self.cam.project(p, self.rect.aspect_ratio())?;
        Some(self.rect.min + vec2(uv.x, uv.y) * self.rect.size())
    }
    fn line(&self, p: &Painter, a: Vec3, b: Vec3, color: Color) {
        if let (Some(a), Some(b)) = (self.project(a), self.project(b)) {
            p.line_segment([a, b], Pen::new(1.45, color));
        }
    }
    fn units_per_pixel(&self, p: Vec3) -> f32 {
        let dist = (p - self.cam.position).dot(self.cam.forward()).max(0.03);
        2. * dist * (self.cam.fov.to_radians() * 0.5).tan() / self.rect.height().max(1.)
    }
}
pub(super) struct Manipulation {
    id: Id,
    axis: usize,
    origin: Pos2,
    direction: V,
    units: f32,
    before: Transform,
    world_to_local: Mat4,
    tool: Tool,
}
fn segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    p.distance(a + d * ((p - a).dot(d) / d.length_sq().max(0.00001)).clamp(0., 1.))
}
fn axis(index: usize) -> Vec3 {
    [Vec3::X, Vec3::Y, Vec3::Z][index]
}
fn compass(p: &Painter, r: Rect, cam: &Camera) {
    let center = r.right_top() + vec2(-48., 49.);
    let side = cam.right();
    let up = side.cross(cam.forward());
    let mut axes = [0, 1, 2];
    axes.sort_by(|a, b| cam.forward().dot(axis(*b)).total_cmp(&cam.forward().dot(axis(*a))));
    p.circle_filled(center, 37., Color::from_black_alpha(74));
    for i in axes {
        let c = AXES[i];
        let delta = vec2(axis(i).dot(side), -axis(i).dot(up)) * 25.;
        p.line_segment([center - delta, center + delta], Pen::new(1.65, c));
        p.circle_filled(center - delta, 2.5, c);
        p.circle_filled(center + delta, 8., c);
        p.text(center + delta, Align2::CENTER_CENTER, ["X", "Y", "Z"][i], FontId::proportional(10.5), VOID);
    }
}
fn badge(p: &Painter, at: Pos2, anchor: Align2, label: &str, size: f32, color: Color) {
    let galley = p.layout_no_wrap(label.into(), FontId::proportional(size), color);
    let bounds = anchor.anchor_size(at, galley.size());
    p.rect_filled(bounds.expand2(vec2(9., 5.)), 4., Color::from_black_alpha(168));
    p.galley(bounds.min, galley, color);
}
fn waypoint(p: &Painter, rect: Rect, cam: &Camera, target: Vec3, distance: f32, edge_only: bool) {
    if rect.width() < 220. || rect.height() < 165. {
        return;
    }
    let direction = target - cam.position;
    let center = rect.center();
    let inside = rect.shrink2(vec2(57., 115_f32.min(rect.height() * 0.35)));
    let projected = (View { cam, rect }).project(target);
    let on_screen = projected.is_some_and(|pos| inside.contains(pos));
    if edge_only && on_screen {
        return;
    }
    // When a goal is behind the camera, indicate the shorter turn.
    // A height difference alone should never point into the ground.
    let mut delta =
        projected.map_or_else(|| if direction.dot(cam.right()) < 0. { -V::X } else { V::X }, |v| v - center);
    if delta.length_sq() < 0.01 {
        delta = V::X;
    }
    let extent = inside.size() * 0.5;
    let position = if on_screen {
        projected.unwrap()
    } else {
        center + delta * (extent.x / delta.x.abs().max(0.001)).min(extent.y / delta.y.abs().max(0.001))
    };
    let point = |x: f32, y: f32| position + vec2(x, y);
    let shape = if on_screen {
        vec![point(0., -8.), point(8., 0.), point(0., 8.), point(-8., 0.)]
    } else {
        let f = delta.normalized();
        let n = vec2(-f.y, f.x);
        vec![position + f * 10., position - f * 6. + n * 7., position - f * 6. - n * 7.]
    };
    p.add(eg::Shape::convex_polygon(
        shape.clone(),
        Color::from_black_alpha(163),
        Pen::new(4., Color::from_black_alpha(185)),
    ));
    p.add(eg::Shape::closed_line(shape, Pen::new(2., WARM)));
    p.circle_filled(position, 1.7, WARM);
    badge(p, point(0., -16.), Align2::CENTER_BOTTOM, &format!("{distance:.1} m"), 12.5, WARM);
}
fn image(ui: &mut Ui, texture: eg::TextureId) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(ui.available_size().max(V::splat(1.)), Sense::click_and_drag());
    ui.painter().image(texture, rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color::WHITE);
    response
}
fn keyboard(i: &eg::InputState, fly: bool) -> Vec3 {
    let key = |k| i32::from(i.key_down(k)) as f32;
    Vec3::new(
        key(Key::D) - key(Key::A),
        if fly { key(Key::Space) - key(Key::Q) } else { key(Key::E) - key(Key::Q) },
        key(Key::W) - key(Key::S),
    )
}
impl Editor {
    pub(super) fn focus(&mut self, r: &Renderer) {
        let (center, radius) = match self.selection {
            Selection::Player => {
                self.camera = self.scene.spawn.clone();
                self.orbit = self.camera.position + self.camera.forward() * 8.;
                return;
            }
            Selection::Object(id) => {
                let Some(e) = self.scene.get(id) else { return };
                let poses = self.scene.poses();
                let Some(p) = poses.get(&id) else { return };
                let mut p = *p;
                if self.in_motion()
                    && let Some(w) = &e.walker
                {
                    p.model = w.evaluate(p.model, r.resources.field.as_deref(), self.motion.time).model;
                }
                if let Some(s) = &e.scatter {
                    (p.position(), s.radius.max(2.))
                } else if let Some(b) = e.mesh.as_ref().and_then(|m| r.resources.bounds(m)) {
                    let b = b.transform(p.model);
                    (b.center(), b.radius().max(0.3))
                } else {
                    (p.position(), 1.5)
                }
            }
            Selection::Terrain | Selection::Biomes => {
                (Vec3::ZERO, self.scene.terrain.as_ref().map_or(8., |t| t.size * 0.46))
            }
            Selection::Lighting => {
                let g = &self.scene.illumination.grid;
                let min = g.position(0, r.resources.field.as_deref());
                let max = g.position(g.count() - 1, r.resources.field.as_deref());
                (min.lerp(max, 0.5), 0.51 * min.distance(max))
            }
            Selection::World => {
                self.camera = self.scene.camera.clone();
                self.orbit = self.camera.position + self.camera.forward() * 8.;
                return;
            }
        };
        self.orbit = center;
        if matches!(self.selection, Selection::Terrain | Selection::Biomes) || radius > 10. {
            self.camera.pitch = -38.;
        }
        self.camera.position =
            center - self.camera.forward() * radius * 1.25 / (self.camera.fov.to_radians() * 0.5).sin();
    }
    fn toolbar(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        ui.spacing_mut().item_spacing.x = 3.;
        ui.horizontal_centered(|ui| {
            for (tool, glyph, help) in [
                (Tool::Select, ic::CURSOR, "Select · Q"),
                (Tool::Move, ic::ARROWS_OUT_CARDINAL, "Move · W"),
                (Tool::Rotate, ic::ARROWS_CLOCKWISE, "Rotate · E"),
                (Tool::Scale, ic::BOUNDING_BOX, "Scale · R"),
                (Tool::Sculpt, ic::MOUNTAINS, "Sculpt or paint · T"),
            ] {
                if icon(ui, glyph, help, self.tool == tool).clicked() {
                    self.tool = tool;
                    if tool == Tool::Sculpt {
                        self.tracks.tab = 0;
                        self.select(Selection::Terrain);
                        self.inspector_open = true;
                    }
                }
            }
            if w >= 490. {
                ui.add_space(3.);
                ui.separator();
                ui.add_space(3.);
                if icon(ui, ic::MAGNET, "Snap to increments · hold Ctrl to invert", self.snap).clicked() {
                    self.snap = !self.snap;
                }
                if self.snap && w >= 585. {
                    ui.add(eg::DragValue::new(&mut self.increment).speed(0.05).range(0.01..=100.).suffix(" m"));
                }
                if w >= 641.
                    && icon(
                        ui,
                        ic::EYEDROPPER,
                        "Inspect a material and its population · Shift + click",
                        self.probing,
                    )
                    .clicked()
                {
                    self.probing = !self.probing;
                }
                if icon(ui, ic::GRID_FOUR, "Ground grid · G", self.options.grid).clicked() {
                    self.options.grid = !self.options.grid;
                }
                if icon(ui, ic::CUBE_FOCUS, "Frame selection · F", false).clicked() {
                    self.request(Command::Frame);
                }
            }
            right(ui, |ui| {
                if icon(ui, ic::CORNERS_OUT, "Maximize viewport · F11", false).clicked() {
                    self.maximized = true;
                }
                if w >= 405. {
                    ui.menu_button(eg::RichText::new(ic::SLIDERS_HORIZONTAL).size(16.), |ui| {
                        ui.checkbox(&mut self.show_icons, "Scene icons");
                        ui.checkbox(&mut self.show_bounds, "Colliders");
                        ui.checkbox(&mut self.show_nav, "Navigation surface");
                        ui.checkbox(&mut self.show_stats, "Statistics");
                        ui.add(eg::Slider::new(&mut self.render_scale, 0.45..=1.5).text("Render scale"));
                        ui.add(
                            eg::Slider::new(&mut self.fly_speed, 0.25..=140.)
                                .logarithmic(true)
                                .text("Fly speed"),
                        );
                    })
                    .response
                    .on_hover_text("Viewport settings");
                }
                if w >= 450. {
                    choices(ui, &mut self.options.quality, Quality::ALL, 83.);
                }
                if w > 310. {
                    choices(ui, &mut self.options.view, ViewMode::ALL, 94.);
                }
            });
        });
    }
    pub(super) fn scene_view(&mut self, ui: &mut Ui, r: &mut Renderer, texture: eg::TextureId, dt: f32) {
        if !self.maximized {
            eg::Panel::top("View tools").resizable(false).exact_size(39.).frame(panel(BAR, 6)).show(ui, |ui| {
                if self.inspecting() {
                    self.gallery.tools(ui);
                } else if self.fracture_active() {
                    self.bench.tools(ui, r);
                } else {
                    self.toolbar(ui)
                }
            });
        }
        eg::CentralPanel::default().frame(panel(VOID, 0)).show(ui, |ui| {
            let response = image(ui, texture);
            let rect = response.rect;
            self.viewport = rect;
            self.options.passage = None;
            if self.inspecting() {
                self.gallery.orbit(ui, &response);
                return;
            }
            if self.fracture_active() {
                self.bench.orbit(ui, &response);
                return;
            }
            let sample_camera = self.sequence_preview.as_ref().map_or(&self.camera, |(_, c)| c);
            if self.game.is_none()
                && let Some(world) = self.pixel.as_ref().and_then(|s| s.world)
                && let Some(at) = (View { cam: sample_camera, rect }).project(world)
                && rect.contains(at)
            {
                let p = ui.painter().with_clip_rect(rect);
                for (width, color) in [(3.7, Color::from_black_alpha(193)), (1.6, MINT)] {
                    let pen = Pen::new(width, color);
                    p.circle_stroke(at, 8., pen);
                    for d in [V::X, -V::X, V::Y, -V::Y] {
                        p.line_segment([at + d * 8., at + d * 13.], pen);
                    }
                }
            }
            let p = ui.painter_at(rect);
            // Key-up and pointer-up can arrive in the same frame. Use
            // the modifiers carried by the click itself when available.
            let sample = self.probing
                || ui.input(|i| {
                    i.events
                        .iter()
                        .rev()
                        .find_map(|e| match e {
                            eg::Event::PointerButton {
                                button: eg::PointerButton::Primary,
                                pressed: false,
                                modifiers,
                                ..
                            } => Some(modifiers.shift),
                            _ => None,
                        })
                        .unwrap_or(i.modifiers.shift)
                });
            if self.sequencer.scrub || self.sequencer.playing {
                if sample && response.hovered() {
                    ui.ctx().set_cursor_icon(eg::CursorIcon::Crosshair);
                    if response.clicked()
                        && let Some(at) = response.interact_pointer_pos()
                    {
                        self.sequencer.playing = false;
                        let q = (at - rect.min) / rect.size();
                        if let Err(e) = self.sample_surface(r, Vec2::new(q.x, q.y)) {
                            self.error(e);
                        }
                    }
                }
                badge(
                    &p,
                    rect.left_top() + vec2(22., 20.),
                    Align2::LEFT_TOP,
                    &format!("{}  Preview   {:.2} s     Esc to exit", ic::FILM_STRIP, self.sequencer.time),
                    12.,
                    WARM,
                );
                return;
            }
            let mouse = ui.input(|i| i.pointer.interact_pos()).filter(|q| rect.contains(*q));
            let can_edit = self.pending.is_none() && !self.palette && !self.help && self.last_error.is_none();
            let dragging = response.dragged();
            let accepts = can_edit && (response.hovered() || dragging || response.is_pointer_button_down_on());
            let (delta, scroll, alt, ctrl, down, press, secondary, middle) = ui.input(|i| {
                (
                    i.pointer.delta(),
                    i.smooth_scroll_delta().y,
                    i.modifiers.alt,
                    i.modifiers.command,
                    i.pointer.primary_down(),
                    i.pointer.primary_pressed(),
                    i.pointer.secondary_down(),
                    i.pointer.button_down(Mouse::Middle),
                )
            });
            if !down {
                self.drag = None;
                self.last_paint = None;
            }
            if accepts {
                let c = &mut self.camera;
                let forward = c.forward();
                let side = c.right();
                let up = side.cross(forward);
                if secondary {
                    let motion = ui.input(|i| keyboard(i, false) * if i.modifiers.shift { 3.2 } else { 1. });
                    c.yaw = (c.yaw + delta.x * 0.19).rem_euclid(360.);
                    c.pitch = (c.pitch - delta.y * 0.19).clamp(-89., 89.);
                    c.position +=
                        (side * motion.x + Vec3::Y * motion.y + forward * motion.z) * dt * self.fly_speed;
                    self.orbit = c.position + c.forward() * 8.;
                    self.fly_speed = (self.fly_speed * (scroll * 0.003).exp()).clamp(0.25, 140.);
                } else if middle {
                    let dp = (-side * delta.x + up * delta.y) * c.position.distance(self.orbit).max(1.)
                        / rect.height();
                    c.position += dp;
                    self.orbit += dp;
                } else if alt && down {
                    let distance = c.position.distance(self.orbit);
                    c.yaw += delta.x * 0.24;
                    c.pitch = (c.pitch - delta.y * 0.24).clamp(-89., 89.);
                    c.position = self.orbit - c.forward() * distance;
                } else if scroll.abs() > 0.0001 {
                    c.position += forward * scroll * 0.0028 * self.fly_speed;
                }
            }
            let view = View { rect, cam: &self.camera };
            let testing_plants = self.options.view == ViewMode::PlantMotion && self.tool != Tool::Sculpt;
            if testing_plants
                && accepts
                && !secondary
                && !middle
                && !alt
                && !self.probing
                && let (Some(m), Some(field)) = (mouse, &r.resources.field)
                && let Some(hit) = field.raycast(
                    self.camera.position,
                    self.camera.ray(view.uv(m), rect.aspect_ratio()),
                    self.camera.far,
                )
            {
                use crate::passage::Passage;
                let player = &self.scene.player;
                self.options.passage = Some(Passage::standing(hit + Vec3::Y * player.eye_height));
                let at = |i: usize| {
                    let xz = hit.xz()
                        + Passage::radius(player) * Vec2::from_angle(i as f32 * std::f32::consts::TAU / 48.);
                    Vec3::new(xz.x, field.height(xz) + 0.023, xz.y)
                };
                let mut last = at(0);
                for i in 1..=48 {
                    let pos = at(i);
                    view.line(&p, last, pos, WARM);
                    last = pos;
                }
            }
            if let Some(key) = response.dnd_release_payload::<String>() {
                let ray = mouse.map(|m| self.camera.ray(view.uv(m), rect.aspect_ratio()));
                let hit = ray.and_then(|ray| {
                    r.resources.field.as_ref()?.raycast(self.camera.position, ray, self.camera.far)
                });
                let next = self.scene.next_id();
                if let Err(e) = self.use_asset(&key, r) {
                    self.error(e);
                } else if let Some(hit) = hit
                    && self.selection.id() >= next
                    && let Some(e) = self.scene.get_mut(self.selection.id())
                {
                    e.transform.position = hit + Vec3::Y * 0.5;
                }
            }
            if self.show_nav || self.show_bounds || self.show_icons || self.show_probes || self.show_reflections
            {
                self.debug_overlay(&p, r);
            }
            if self.lamp_active() && self.lamps.guides {
                self.lamp_guides(&p, r);
            }
            if self.in_motion() {
                self.motion_view(&p, r, &response, accepts && !secondary && !middle && !alt);
            } else if accepts && !secondary && !middle && !alt {
                let mut handled = false;
                if self.lamp_active() && self.lamps.aim {
                    handled = true;
                    ui.ctx().set_cursor_icon(eg::CursorIcon::Crosshair);
                    if response.clicked()
                        && let Some(m) = mouse
                        && let Err(err) = self.aim_lamp(r, View { rect, cam: &self.camera }.uv(m))
                    {
                        self.error(err);
                    }
                } else if sample {
                    handled = true;
                    ui.ctx().set_cursor_icon(eg::CursorIcon::Crosshair);
                    if response.clicked()
                        && let Some(m) = mouse
                        && let Err(e) = self.sample_surface(
                            r,
                            Vec2::new((m.x - rect.left()) / rect.width(), (m.y - rect.top()) / rect.height()),
                        )
                    {
                        self.error(e);
                    }
                } else if self.tool == Tool::Sculpt {
                    if let Some(m) = mouse {
                        self.paint(&p, m, r, down, ctrl);
                    }
                    handled = true;
                } else if self.tool != Tool::Select && !(self.lamp_active() && self.lamps.animate) {
                    handled = self.handles(&p, mouse, press, ctrl);
                }
                if !handled
                    && response.clicked()
                    && let Some(m) = mouse
                {
                    let view = View { rect, cam: &self.camera };
                    let sprite = if self.show_icons {
                        self.scene
                            .poses()
                            .into_iter()
                            .filter(|(id, pose)| *id != 0 && pose.active)
                            .find(|(id, pose)| {
                                self.scene.get(*id).is_some_and(|e| e.mesh.is_none())
                                    && view.project(pose.position()).is_some_and(|a| a.distance(m) < 13.)
                            })
                            .map(|(id, _)| id)
                    } else {
                        None
                    };
                    match sprite.map(Ok).unwrap_or_else(|| r.pick(view.uv(m))) {
                        Ok(id) if id != 0 && self.scene.get(id).is_some() => {
                            self.select(Selection::Object(id));
                            if response.double_clicked() {
                                self.focus(r);
                            }
                        }
                        Ok(_) => self.select(Selection::World),
                        Err(e) => self.error(e),
                    }
                }
            } else if self.tool != Tool::Sculpt
                && self.tool != Tool::Select
                && !(self.lamp_active() && self.lamps.animate)
            {
                self.handles(&p, None, false, ctrl);
            }
            compass(&p, rect, &self.camera);
            if self.show_stats {
                let s = &r.stats;
                badge(
                    &p,
                    rect.left_top() + vec2(18., 17.),
                    Align2::LEFT_TOP,
                    &format!(
                        "{} / {} instances     {} draws     {:.2} ms CPU",
                        s.visible, s.submitted, s.draws, s.cpu_ms
                    ),
                    12.,
                    TEXT,
                );
            }
            if rect.width() > 455. && self.drag.is_none() {
                let hint = if self.maximized {
                    "F11   Restore studio"
                } else if self.lamp_active() && self.lamps.aim {
                    "Click a surface to aim the selected lamp"
                } else if self.in_motion() {
                    "Click ankle   Select foot     F   Frame rig     Alt + drag   Orbit"
                } else if self.tool == Tool::Sculpt && self.selection == Selection::Biomes {
                    if self.layers.path {
                        "Click   Add knot     Ctrl + click   Remove nearest"
                    } else {
                        "Drag   Paint density     Ctrl   Erase     B   Biomes"
                    }
                } else if self.tool == Tool::Sculpt && self.tracks.tab == 2 {
                    "Click   Place     Drag   Draw tracks     Ctrl   Erase"
                } else if self.tool == Tool::Sculpt {
                    "Drag to paint    Ctrl   Invert    T   Brush"
                } else if testing_plants && !secondary {
                    "Hover terrain to test    Blue   Flexible    Amber   Bending"
                } else if secondary {
                    "WASD   Fly     Q / E   Elevation     Shift   Fast     Scroll   Speed"
                } else {
                    "Right drag + WASD   Fly     Alt + drag   Orbit     F   Focus"
                };
                badge(&p, rect.left_bottom() + vec2(18., -16.), Align2::LEFT_BOTTOM, hint, 11.5, TEXT);
            }
        });
    }
    fn paint(&mut self, p: &Painter, m: Pos2, r: &Renderer, down: bool, invert: bool) {
        let view = View { cam: &self.camera, rect: self.viewport };
        let ray = self.camera.ray(view.uv(m), view.rect.aspect_ratio());
        let Some(f) = &r.resources.field else { return };
        let Some(hit) = f.raycast(self.camera.position, ray, self.camera.far) else { return };
        let active = self.selection == Selection::Biomes;
        if active
            && let Some(b) = self
                .scene
                .terrain
                .as_mut()
                .and_then(|t| t.biomes.iter_mut().find(|b| b.id == self.layers.selected))
            && b.domain == Domain::Corridor
        {
            let above = |v: Vec2| Vec3::new(v.x, f.height(v) + 0.08, v.y);
            let path = crate::ecology::spline(&b.points);
            for pair in path.windows(2) {
                view.line(p, above(pair[0]), above(pair[1]), WARM);
            }
            for &v in &b.points {
                if let Some(at) = view.project(above(v)) {
                    p.circle_filled(at, 4., WARM);
                }
            }
            if self.layers.path {
                p.circle_filled(m, 3., MINT);
                if let Some(&last) = b.points.last() {
                    view.line(p, above(last), hit, MINT);
                }
                if down && self.last_paint.is_none() {
                    let v = hit.xz();
                    if invert {
                        if let Some((index, _)) =
                            b.points.iter().enumerate().min_by(|(_, a), (_, b)| {
                                a.distance_squared(v).total_cmp(&b.distance_squared(v))
                            })
                        {
                            b.points.remove(index);
                        }
                    } else {
                        b.points.push(v);
                    }
                    self.last_paint = Some(v);
                }
                return;
            }
        }
        if self.tracks.tab == 2 && !active {
            if !f.spec.detail.geometry {
                return;
            }
            let terrain = |v: Vec2| Vec3::new(v.x, f.height(v) + 0.008, v.y);
            let outline = self.tracks.guide(hit.xz(), self.last_paint, invert);
            for (a, b) in outline {
                view.line(p, terrain(a), terrain(b), if invert { ALERT } else { MINT });
            }
            p.circle_filled(m, 2.3, WARM);
            if down {
                self.tracks.place(hit.xz(), &mut self.last_paint, &mut self.scene.impressions, invert);
            }
            return;
        }
        let brush = &self.brush;
        for (rad, color) in [(brush.radius, WARM), (brush.radius * brush.hardness, MINT)] {
            let mut previous = None;
            for i in 0..=72 {
                let v = hit.xz() + Vec2::from_angle(i as f32 * TAU / 72.) * rad;
                let world = Vec3::new(v.x, f.height(v) + 0.045, v.y);
                if let Some(last) = previous {
                    view.line(p, last, world, color);
                }
                previous = Some(world);
            }
        }
        p.circle_filled(m, 3., WARM);
        if down
            && self.last_paint.is_none_or(|v| v.distance(hit.xz()) > brush.radius * 0.12)
            && let Some(t) = &mut self.scene.terrain
        {
            let mut s = brush.clone();
            s.center = hit.xz();
            if self.tracks.tab == 1 && !active {
                s.tool = Brush::Paint;
                s.amount = s.amount.min(1.);
            }
            if invert {
                s.tool = match s.tool {
                    Brush::Lower => Brush::Raise,
                    Brush::Raise => Brush::Lower,
                    Brush::Paint => Brush::Erase,
                    Brush::Erase => Brush::Paint,
                    Brush::Exclude => Brush::Restore,
                    Brush::Restore => Brush::Exclude,
                    b => b,
                };
            }
            if active {
                if let Some(b) = t.biomes.iter_mut().find(|b| b.id == self.layers.selected) {
                    b.paint.push(Dab {
                        center: s.center,
                        radius: s.radius,
                        amount: s.amount.min(1.) * if invert { -1. } else { 1. },
                        hardness: s.hardness,
                    });
                }
            } else {
                t.strokes.push(s);
            }
            self.last_paint = Some(hit.xz());
        }
    }
    fn handles(&mut self, p: &Painter, mouse: Option<Pos2>, press: bool, ctrl: bool) -> bool {
        let id = self.selection.id();
        let Some(obj) = self.scene.get(id).filter(|e| !e.locked) else { return false };
        let view = View { cam: &self.camera, rect: self.viewport };
        let poses = self.scene.poses();
        let Some(pose) = poses.get(&id) else { return false };
        let center = pose.position();
        let Some(pivot) = view.project(center) else { return false };
        let units = view.units_per_pixel(center);
        let mut best: Option<(usize, f32, V, f32)> = None;
        let mut shapes = Vec::new();
        for i in 0..3 {
            let delta = axis(i) * units * 79.;
            let mut vertices = vec![];
            if self.tool == Tool::Rotate {
                let a = axis((i + 1) % 3) * units * 63.;
                let b = axis((i + 2) % 3) * units * 63.;
                for j in 0..=80 {
                    let (sin, cos) = (j as f32 * TAU / 80.).sin_cos();
                    if let Some(pt) = view.project(center + a * cos + b * sin) {
                        vertices.push(pt);
                    }
                }
            } else if let Some(end) = view.project(center + delta) {
                vertices.extend([pivot, end]);
            }
            if let Some(m) = mouse {
                for pair in vertices.windows(2) {
                    let dist = segment(m, pair[0], pair[1]);
                    let line = pair[1] - pair[0];
                    if dist <= 9. && line.length() > 0.05 && best.is_none_or(|(_, d, ..)| dist < d) {
                        best = Some((i, dist, line.normalized(), units * 79. / line.length().max(12.)));
                    }
                }
            }
            shapes.push(vertices);
        }
        if let (true, Some(m), Some((i, _, dir, per_px))) = (press, mouse, best) {
            self.drag = Some(Manipulation {
                id,
                axis: i,
                origin: m,
                direction: dir,
                units: per_px,
                before: obj.transform.clone(),
                world_to_local: poses[&obj.parent].model.inverse(),
                tool: self.tool,
            });
        }
        for (i, vertices) in shapes.into_iter().enumerate() {
            if vertices.len() < 2 {
                continue;
            }
            let color = if self.drag.as_ref().map(|d| d.axis).or(best.map(|b| b.0)) == Some(i) {
                WARM
            } else {
                AXES[i]
            };
            let last = *vertices.last().unwrap();
            p.add(eg::Shape::line(vertices.clone(), Pen::new(5., Color::from_black_alpha(110))));
            p.add(eg::Shape::line(vertices, Pen::new(2.5, color)));
            if self.tool == Tool::Scale {
                p.rect_filled(Rect::from_center_size(last, V::splat(11.)), 2., color);
            }
            if self.tool == Tool::Move {
                let dir = (last - pivot).normalized();
                p.add(eg::Shape::convex_polygon(
                    vec![
                        last + dir * 6.,
                        last - dir * 9. + dir.rot90() * 5.,
                        last - dir * 9. - dir.rot90() * 5.,
                    ],
                    color,
                    Pen::NONE,
                ));
            }
        }
        p.circle(pivot, 4., TEXT, Pen::new(1.2, VOID));
        if let (Some(d), Some(m)) = (&self.drag, mouse)
            && let Some(e) = self.scene.get_mut(d.id)
        {
            let along = (m - d.origin).dot(d.direction);
            let snap =
                |value: f32, step: f32| if self.snap != ctrl { (value / step).round() * step } else { value };
            let mut t = d.before.clone();
            let label = match d.tool {
                Tool::Move => {
                    let v = snap(along * d.units, self.increment);
                    t.position += d.world_to_local.transform_vector3(axis(d.axis) * v);
                    format!("{v:+.2} m")
                }
                Tool::Rotate => {
                    let v = snap(along * 0.95, 15.);
                    let a = d.world_to_local.transform_vector3(axis(d.axis)).normalize_or_zero();
                    t.set_quat(glam::Quat::from_axis_angle(a, v.to_radians()) * d.before.quat());
                    format!("{v:+.1}°")
                }
                _ => {
                    let v = snap(1. + along / 79., 0.1).max(0.01);
                    t.scale[d.axis] = (d.before.scale[d.axis] * v).max(0.0001);
                    format!("{v:.2}×")
                }
            };
            e.transform = t;
            badge(p, m + vec2(24., 21.), Align2::LEFT_TOP, &label, 12., WARM);
        }
        best.is_some() || self.drag.is_some()
    }
    fn lamp_guides(&self, p: &Painter, r: &Renderer) {
        let id = self.selection.id();
        let Some(light) = self.scene.get(id).and_then(|e| e.light.as_ref()) else {
            return;
        };
        let poses = self.lamp_poses(r);
        let Some(pose) = poses.get(&id) else {
            return;
        };
        let view = View { cam: &self.camera, rect: self.viewport };
        let origin = pose.position();
        let axis = pose.model.transform_vector3(Vec3::NEG_Z).normalize_or(Vec3::NEG_Z);
        let up = pose.model.transform_vector3(Vec3::Y);
        let right = axis.cross(up).normalize_or(axis.any_orthonormal_vector());
        let up = right.cross(axis);
        let color = WARM.gamma_multiply(0.62);
        let circle = |center: Vec3, a: Vec3, b: Vec3, radius: f32, cone: bool| {
            let point = |i: usize| {
                let (s, c) = (TAU * i as f32 / 72.).sin_cos();
                center + (a * c + b * s) * radius
            };
            for i in 0..72 {
                view.line(p, point(i), point(i + 1), color);
                if cone && i % 18 == 0 {
                    view.line(p, origin, point(i), color);
                }
            }
        };
        if light.kind == LightKind::Spot {
            let (s, c) = (light.angle.to_radians() * 0.5).sin_cos();
            circle(origin + axis * (light.range * c), right, up, light.range * s, true);
        } else {
            for (a, b) in [(right, axis), (axis, up), (up, right)] {
                circle(origin, a, b, light.range, false);
            }
        }
        view.line(p, origin, origin + axis * light.range, MINT);
        if let Some(pt) = view.project(origin) {
            p.circle_stroke(pt, 5., Pen::new(1.5, WARM));
        }
    }
    fn debug_overlay(&mut self, p: &Painter, r: &Renderer) {
        let view = View { cam: &self.camera, rect: self.viewport };
        let poses = self.scene.poses();
        if self.show_reflections {
            for b in &self.scene.illumination.reflections {
                let corner = |i: usize| {
                    let sign = |mask| if i & mask != 0 { 1. } else { -1. };
                    b.position + b.half_size * Vec3::new(sign(1), sign(2), sign(4))
                };
                for i in 0..8 {
                    for bit in [1, 2, 4] {
                        if i & bit == 0 {
                            view.line(p, corner(i), corner(i ^ bit), WARM);
                        }
                    }
                }
                if let Some(pt) = view.project(b.position).filter(|p| view.rect.contains(*p)) {
                    p.circle(pt, 6., WARM, Pen::new(1., VOID));
                    badge(p, pt + vec2(10., 0.), Align2::LEFT_CENTER, &b.name, 11., WARM);
                }
            }
        }
        if self.show_probes {
            let light = &self.scene.illumination;
            let g = &light.grid;
            let data = r.probes(&light.file).filter(|v| v.grid == *g);
            let (nx, ny) = (g.counts.x as usize, g.counts.y as usize);
            for i in 0..g.count() {
                let pos = g.position(i, r.resources.field.as_deref());
                let Some(pt) = view.project(pos).filter(|p| view.rect.contains(*p)) else { continue };
                let dist = pos.distance(self.camera.position);
                let size = (13. / (dist * 0.28 + 1.)).clamp(1.85, 8.);
                let mut color = SUB;
                if let Some(v) = data {
                    let probe = &v.probes[i];
                    let rgb = Vec3::from_array([probe.sh[0][0], probe.sh[0][1], probe.sh[0][2]]) * 3.1;
                    let tint = rgb.max(Vec3::ZERO).sqrt() * 202. + Vec3::splat(37.);
                    color = if probe.position[3] < 0.34 {
                        ALERT
                    } else {
                        Color::from_rgb(tint.x as u8, tint.y as u8, tint.z as u8)
                    };
                }
                if g.count() <= 2200 && i / nx % ny != 0 {
                    let under = g.position(i - nx, r.resources.field.as_deref());
                    if let Some(q) = view.project(under) {
                        p.line_segment([pt, q], Pen::new(0.75, Color::from_white_alpha(43)));
                    }
                }
                p.circle(pt, size, color, Pen::new(0.9, VOID));
            }
        }
        for e in &self.scene.entities {
            if (self.show_bounds || self.selection.id() == e.id)
                && let Some(mark) = &e.decal
                && let Some(pose) = poses.get(&e.id).filter(|p| p.active && p.visible)
            {
                let bounds = |world_from_mark: glam::Mat4| {
                    let world = |q: Vec3| world_from_mark.transform_point3(q * mark.size);
                    let color = if e.id == self.selection.id() { WARM } else { SKY };
                    let corner = |i: usize| {
                        world(Vec3::new((i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32) - 0.5)
                    };
                    for i in 0..8 {
                        for bit in [1, 2, 4] {
                            if i & bit == 0 {
                                view.line(p, corner(i), corner(i | bit), color);
                            }
                        }
                    }
                    if mark.shape != StampShape::Box {
                        let ring = |i: usize| {
                            let (s, c) = (std::f32::consts::TAU * i as f32 / 48.).sin_cos();
                            world(Vec3::new(s, 0., c) * 0.5)
                        };
                        for i in 0..48 {
                            view.line(p, ring(i), ring(i + 1), color);
                        }
                    }
                    let tip = world(Vec3::NEG_Y * 0.5);
                    view.line(p, world(Vec3::Y * 0.5), tip, color);
                    for side in [-0.07, 0.07] {
                        view.line(p, tip, world(Vec3::new(side, -0.33, 0.)), color);
                    }
                };
                if let Some(s) = &e.scatter {
                    let mut near: Vec<_> = r
                        .resources
                        .placements(e.id)
                        .unwrap_or_default()
                        .iter()
                        .map(|a| (a.model.w_axis.truncate().distance_squared(self.camera.position), a.model))
                        .filter(|(d, _)| *d < s.distance * s.distance)
                        .collect();
                    if near.len() > 32 {
                        near.select_nth_unstable_by(32, |a, b| a.0.total_cmp(&b.0));
                        near.truncate(32);
                    }
                    for (_, model) in near {
                        bounds(model);
                    }
                } else {
                    bounds(pose.model);
                }
            }
            let Some(mist) = e.mist.as_ref().filter(|_| self.show_bounds || e.id == self.selection.id()) else {
                continue;
            };
            let Some(pose) = poses.get(&e.id).filter(|p| p.active && p.visible) else { continue };
            let world = |pt: Vec3| pose.model.transform_point3(pt * 0.5);
            let tint = if mist.clear > 0. { WARM } else { SKY };
            match mist.shape {
                FogShape::Box => {
                    let corner = |i: usize| {
                        let sign = |flag| if i & flag == 0 { -1. } else { 1. };
                        world(Vec3::new(sign(1), sign(2), sign(4)))
                    };
                    for i in 0..8 {
                        for mask in [1, 2, 4] {
                            if i & mask == 0 {
                                view.line(p, corner(i), corner(i | mask), tint);
                            }
                        }
                    }
                }
                FogShape::Ellipsoid => {
                    for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::Z), (Vec3::Z, Vec3::X)] {
                        let arc = |i: usize| {
                            let (s, c) = (std::f32::consts::TAU * i as f32 / 48.).sin_cos();
                            world(s * u + c * v)
                        };
                        for i in 0..48 {
                            view.line(p, arc(i), arc(i + 1), tint);
                        }
                    }
                }
            }
        }
        if self.show_bounds || self.show_icons {
            for e in &self.scene.entities {
                let Some(pose) = poses.get(&e.id).filter(|p| p.active) else { continue };
                if self.show_icons
                    && e.mesh.is_none()
                    && let Some(pt) = view.project(pose.position())
                    && view.rect.contains(pt)
                {
                    let glyph = if e.light.is_some() {
                        ic::LIGHTBULB
                    } else if e.sound.is_some() {
                        ic::WAVEFORM
                    } else if e.decal.is_some() {
                        ic::STAMP
                    } else if e.mist.is_some() {
                        ic::CLOUD
                    } else if e.emitter.is_some() {
                        ic::SPARKLE
                    } else if !e.rules.is_empty() {
                        ic::FLOW_ARROW
                    } else {
                        ic::CUBE_TRANSPARENT
                    };
                    p.circle_filled(pt, 12., Color::from_black_alpha(160));
                    p.text(
                        pt,
                        Align2::CENTER_CENTER,
                        glyph,
                        FontId::proportional(17.),
                        if e.id == self.selection.id() { WARM } else { TEXT },
                    );
                }
                if self.show_bounds
                    && let Some(b) = &e.body
                {
                    let vertex = |i: usize| {
                        pose.model.transform_point3(
                            b.offset
                                + b.extents
                                    * Vec3::new(
                                        if i & 1 > 0 { 1. } else { -1. },
                                        if i & 2 > 0 { 1. } else { -1. },
                                        if i & 4 > 0 { 1. } else { -1. },
                                    ),
                        )
                    };
                    for i in 0..8 {
                        for bit in [1, 2, 4] {
                            if i & bit == 0 {
                                view.line(p, vertex(i), vertex(i | bit), MINT);
                            }
                        }
                    }
                }
                if let Some(a) = &e.agent {
                    for pair in a.path.windows(2) {
                        view.line(p, pair[0], pair[1], WARM);
                    }
                    for &pt in &a.path {
                        if let Some(pt) = view.project(pt) {
                            p.circle_filled(pt, 4., WARM);
                        }
                    }
                }
            }
        }
        if self.show_nav {
            let nav = self.nav.get_or_insert_with(|| {
                crate::navigation::Navigation::bake_with(
                    &self.scene,
                    r.resources.field.as_deref(),
                    self.scene.player.radius,
                    |id| r.resources.placements(id),
                )
            });
            let c = self.camera.position;
            for i in 0..nav.side * nav.side {
                let pos = nav.point(i);
                if pos.distance_squared(c) > 33. * 33. {
                    continue;
                }
                if let Some(pt) = view.project(pos)
                    && view.rect.contains(pt)
                {
                    p.circle_filled(pt, 2., if nav.walkable(i) { MINT } else { ALERT });
                }
            }
        }
    }
    fn level(&mut self, r: &mut Renderer, key: &str) -> Result<()> {
        let path = resolve(&r.resources.root, key)?;
        let s = Scene::load(&path)?;
        let root = root_of(&path);
        project::Dependencies::gather(&path)?;
        r.reload(root);
        r.prepare(&s)?;
        let mut game = Game::start(&s, root, Some(&r.resources))?;
        if let Some(a) = &mut self.audio {
            a.stop();
        }
        if let Some(volume) = self.front.volume {
            game.scene.mixer.master = volume;
        }
        self.game = Some(game);
        Ok(())
    }
    pub(super) fn play_view(&mut self, ui: &mut Ui, r: &mut Renderer, texture: eg::TextureId, dt: f32) {
        let pressed = |k| ui.input(|i| i.key_pressed(k));
        let results = self.at_results();
        let settings = self.player_only && self.paused && self.front.settings;
        if !results && ((pressed(Key::Escape) && !settings) || pressed(Key::F5)) {
            if !self.player_only {
                self.request(Command::Stop);
            } else {
                self.pause(!self.paused);
            }
        } else if !results && (pressed(Key::P) || pressed(Key::F6)) {
            self.pause(!self.paused);
        }
        if !results && !self.player_only && pressed(Key::F10) {
            self.pause(true);
            self.step_requested = true;
        }
        if pressed(Key::F2) {
            self.show_stats = !self.show_stats;
        }
        let mut input = Input::default();
        if !self.paused && self.grab {
            input = ui.input(|i| {
                let d = i.pointer.motion().unwrap_or(i.pointer.delta());
                let delta = if self.raw_look != Vec2::ZERO { self.raw_look } else { Vec2::new(d.x, d.y) };
                Input {
                    movement: keyboard(i, true),
                    look: self.front.look(delta),
                    sprint: i.modifiers.shift,
                    jump: i.key_pressed(Key::Space),
                    respawn: i.key_pressed(Key::R),
                    interact: i.key_pressed(Key::E),
                    fire: i.pointer.primary_down() || i.pointer.primary_pressed(),
                    toggle_flight: i.key_pressed(Key::F),
                    keys: i
                        .events
                        .iter()
                        .filter_map(|e| {
                            if let eg::Event::Key { key, pressed: true, repeat: false, .. } = e {
                                Some(format!("{key:?}"))
                            } else {
                                None
                            }
                        })
                        .collect(),
                }
            });
        }
        self.raw_look = Vec2::ZERO;
        let Some(g) = &mut self.game else { return };
        if self.step_requested || !self.paused {
            let delta = if self.step_requested { STEP } else { dt };
            if let Some(p) = &mut self.playback {
                let done = p.done();
                if let Err(err) = p.advance(g, delta) {
                    self.error(err);
                    self.playback = None;
                    self.pause(true);
                    return;
                }
                if !done && p.done() {
                    self.logs.push_back(format!(
                        "Playback complete   ·   {} ticks   ·   {} checkpoints passed",
                        p.tick, p.checks
                    ));
                }
            } else {
                g.advance(delta, input);
            }
            self.step_requested = false;
            for cue in g.sounds.drain(..) {
                if let Some(a) = &mut self.audio
                    && self.audio_enabled
                    && let Err(e) = a.play(&r.resources.root, cue, &g.camera, &g.scene.mixer)
                {
                    g.diagnostics.push_back(e.to_string());
                }
            }
            if let Some(a) = &mut self.audio {
                a.update(&g.scene, &g.camera, Some(&g.physics), dt);
            }
            for b in g.bursts.drain(..) {
                r.effects.burst(&b.emitter, b.position, b.count);
            }
        }
        let next = g.next_scene.take();
        while let Some(msg) = g.diagnostics.pop_front() {
            self.logs.push_back(msg);
            if self.logs.len() > 180 {
                self.logs.pop_front();
            }
        }
        let results = self.at_results();
        if results && self.grab {
            self.front.pause();
            self.grab = false;
            self.wait_for_click = false;
        }
        let g = self.game.as_ref().unwrap();
        let (mut resume, mut quit, mut step) = (false, false, false);
        let ms = self.mean_ms();
        let mut master = g.scene.mixer.master;
        let screen = eg::CentralPanel::default()
            .frame(panel(VOID, 0))
            .show(ui, |ui| {
                let response = image(ui, texture);
                self.viewport = response.rect;
                let rect = response.rect;
                let p = ui.painter_at(rect);
                let center = rect.center();
                if g.playing_sequence.is_some() && !self.paused {
                    badge(
                        &p,
                        rect.right_bottom() - vec2(24., 23.),
                        Align2::RIGHT_BOTTOM,
                        "Enter   Skip",
                        12.,
                        SUB,
                    );
                }
                if g.playing_sequence.is_none() && !self.paused && !g.finishing() {
                    let game = &g.scene.player;
                    if !game.objective.is_empty() {
                        let score = if game.goal > 0 {
                            format!("    {} / {}", g.score, game.goal)
                        } else {
                            String::new()
                        };
                        badge(
                            &p,
                            rect.left_top() + vec2(34., 33.),
                            Align2::LEFT_TOP,
                            &format!(
                                "{}   {}{score}",
                                if g.won { ic::CHECK_CIRCLE } else { ic::DIAMOND },
                                if g.won { "Objective complete" } else { &game.objective }
                            ),
                            15.,
                            if g.won { MINT } else { TEXT },
                        );
                    }
                    if g.interaction.is_none()
                        && let Some((point, range)) = g.waypoint()
                    {
                        waypoint(&p, rect, &g.camera, point, range, g.guide.is_none());
                    }
                    if let Some(id) = g.pilot()
                        && let Some(e) = g.scene.get(id)
                    {
                        let title = if e.tag.is_empty() { &e.name } else { &e.tag };
                        badge(
                            &p,
                            rect.right_top() + vec2(-34., 33.),
                            Align2::RIGHT_TOP,
                            &format!(
                                "{}   {}    {:.1} m/s",
                                ic::BROADCAST,
                                title,
                                g.pilot_speed().unwrap_or(0.)
                            ),
                            14.,
                            MINT,
                        );
                    }
                    if g.pilot().is_none() || g.scene.player.damage > 0. || g.interaction.is_some() {
                        p.circle(center, 2.35, Color::WHITE, Pen::new(1., Color::from_black_alpha(165)));
                    }
                    if let Some(id) = g.interaction
                        && let Some(e) = g.scene.get(id)
                    {
                        p.circle_stroke(center, 9., Pen::new(1.8, WARM));
                        badge(
                            &p,
                            center + vec2(0., 43.),
                            Align2::CENTER_TOP,
                            &format!("E    {}", e.name),
                            15.,
                            WARM,
                        );
                    }
                    if !g.message.is_empty() {
                        let msg = &g.message;
                        badge(
                            &p,
                            center - vec2(0., rect.height() * if g.pilot().is_some() { 0.373 } else { 0.26 }),
                            Align2::CENTER_CENTER,
                            msg,
                            21.,
                            MINT,
                        );
                    }
                    if let Some(start) = g.driving_since() {
                        if g.time < start + 7.5 && !g.won {
                            badge(
                                &p,
                                rect.center_bottom() - vec2(0., 32.),
                                Align2::CENTER_BOTTOM,
                                "WASD  Steer     Mouse  Orbit     Shift  Sprint     R  Reset",
                                13.,
                                TEXT,
                            );
                        }
                    } else if g.time < 10. || g.flying {
                        let flight = if g.flying {
                            "    Space / Q  Elevation     F  Walk"
                        } else if game.allow_flight {
                            "     F  Fly"
                        } else {
                            ""
                        };
                        let end = if self.player_only { "Esc  Menu" } else { "P  Pause     Esc  Stop" };
                        let fire = if game.damage > 0. { "     Click  Impact" } else { "" };
                        badge(
                            &p,
                            rect.center_bottom() - vec2(0., 32.),
                            Align2::CENTER_BOTTOM,
                            &format!("WASD  Move     Shift  Sprint     E  Use{fire}{flight}     {end}"),
                            13.,
                            TEXT,
                        );
                    }
                }
                if let Some(play) = &self.playback
                    && !self.player_only
                {
                    let status = if play.done() {
                        "Playback complete    Esc to return".to_owned()
                    } else {
                        format!("Replay    {:.2} / {:.2} s", play.tick as f32 * STEP, play.total as f32 * STEP)
                    };
                    badge(&p, rect.center_top() + vec2(0., 31.), Align2::CENTER_TOP, &status, 13., MINT);
                }
                if let Some(t) = g.walk_take_time() {
                    badge(
                        &p,
                        rect.center_top() + vec2(0., 31.),
                        Align2::CENTER_TOP,
                        &format!("{}   Recording walk    {t:.2} s    Esc to finish", ic::RECORD),
                        13.,
                        WARM,
                    );
                }
                if self.show_stats {
                    let text = format!("{:.1} ms    {} draws    {} ticks", ms, r.stats.draws, g.ticks);
                    badge(&p, rect.right_top() + vec2(-26., 28.), Align2::RIGHT_TOP, &text, 12., MINT);
                }
                if self.paused {
                    p.rect_filled(rect, 0., Color::from_black_alpha(120));
                }
                response
            })
            .inner;
        if results || (self.paused && self.player_only) {
            self.pause_player(ui, r);
            return;
        }
        if self.paused {
            eg::Window::new("Playback")
                .title_bar(false)
                .resizable(false)
                .collapsible(false)
                .anchor(Align2::CENTER_CENTER, V::ZERO)
                .frame(panel(PANEL, 22).corner_radius(9.))
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(268.);
                    heading(ui, "Paused");
                    quiet(ui, format!("{}   ·   {:.2} s", g.scene.name, g.time));
                    ui.add_space(7.);
                    if primary(ui, format!("{}  Resume", ic::PLAY), MINT).clicked() {
                        resume = true;
                    }
                    if ui.button("Step one tick    F10").clicked() {
                        step = true;
                    }
                    if ui.button("Stop and return to editor").clicked() {
                        quit = true;
                    }
                    ui.add(eg::Slider::new(&mut master, 0.0..=1.).text("Volume"));
                    combo(ui, "Quality", &mut self.options.quality, Quality::ALL);
                    slider(ui, "Resolution", &mut self.render_scale, 0.5..=1.5);
                });
        }
        if self.paused {
            self.game.as_mut().unwrap().scene.mixer.master = master;
        }
        if self.wait_for_click && screen.clicked() {
            resume = true;
        }
        if resume {
            self.pause(false);
        }
        if step {
            self.step_requested = true;
        }
        if quit {
            self.request(Command::Stop);
        }
        if let Some(path) = next {
            if self.game.as_ref().is_some_and(|g| g.walk_take_time().is_some()) {
                self.log("Walk ended at the scene boundary");
                self.request(Command::Stop);
            } else if let Err(e) = self.level(r, &path) {
                self.pause(true);
                self.error(e);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn near_plane_to_mouse_roundtrip() {
        let camera = Camera::default();
        let rect = Rect::from_min_size(pos2(231., 56.), vec2(892., 481.));
        let v = View { cam: &camera, rect };
        for uv in [Vec2::new(0.2, 0.9), Vec2::splat(0.5), Vec2::new(0.99, 0.1)] {
            let ray = camera.ray(uv, rect.aspect_ratio());
            let p = camera.position + ray * 5.;
            assert!(v.uv(v.project(p).unwrap()).distance(uv) < 0.00002);
        }
    }
}
