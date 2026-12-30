use super::*;
use egui::{Align2, Color32 as Ink, FontFamily, FontId, Painter, Pos2, Stroke, pos2, vec2};
use egui_phosphor::regular as ic;

const PAPER: Ink = Ink::from_rgb(252, 249, 231);
const GOLD: Ink = Ink::from_rgb(255, 197, 104);
const MUTED: Ink = Ink::from_rgb(196, 201, 185);
const FAINT: Ink = Ink::from_rgba_premultiplied(64, 64, 64, 64);
const PAGE: usize = 4;

fn shade(p: &Painter, screen: Rect, width: f32, opacity: f32) {
    let mut mesh = eg::Mesh::default();
    let stops = [(0., 241.), (0.3, 207.), (0.54, 159.), (0.68, 94.), (0.85, 27.), (1., 0.)];
    for (i, (t, a)) in stops.into_iter().enumerate() {
        let x = screen.left() + width * t;
        let ink = Ink::from_rgba_unmultiplied(9, 15, 12, (a * opacity) as u8);
        mesh.colored_vertex(pos2(x, screen.top()), ink);
        mesh.colored_vertex(pos2(x, screen.bottom()), ink);
        if i > 0 {
            let a = 2 * i as u32;
            mesh.add_triangle(a - 2, a - 1, a);
            mesh.add_triangle(a - 1, a, a + 1);
        }
    }
    p.add(eg::Shape::mesh(mesh));
}
fn display(points: f32) -> FontId {
    FontId::new(points, FontFamily::Name("Display".into()))
}
/// Keep even translated strings inside their allocated column.
fn label(p: &Painter, at: Pos2, value: &str, font: FontId, color: Ink, width: f32, spacing: f32) {
    use eg::text::{LayoutJob, TextFormat};
    let layout = |font_id: FontId, extra_letter_spacing| {
        let mut job = LayoutJob::default();
        job.append(value, 0., TextFormat { font_id, color, extra_letter_spacing, ..Default::default() });
        job.wrap.max_width = width;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        p.layout_job(job)
    };
    let mut line = layout(font.clone(), spacing);
    if line.elided {
        let w = p.layout_no_wrap(value.to_owned(), font.clone(), color).size().x
            + spacing * value.chars().count() as f32;
        // Leave room for glyphs that round up at the new DPI. A long
        // completion title still needs to fit in the same column as the choices.
        let scale = (width * 0.965 / (w + 1.)).clamp(0.48, 1.);
        line = layout(FontId::new(font.size * scale, font.family), spacing * scale);
    }
    p.galley(at - vec2(0., line.size().y * 0.5), line, color);
}
fn horizon(p: &Painter, base: Pos2, scale: f32) {
    let point = |x, y| base + vec2(x, y) * scale;
    let arc: Vec<_> = (0..=30)
        .map(|i| {
            let a = std::f32::consts::PI * i as f32 / 30.;
            point(-13. * a.cos(), 3. - 13. * a.sin())
        })
        .collect();
    let stroke = Stroke::new(2.2 * scale, GOLD);
    p.add(eg::Shape::line(arc, stroke));
    p.circle_filled(point(0., -2.), 4.2 * scale, GOLD);
    for (w, y) in [(17., 3.), (11., 7.), (5., 11.)] {
        p.line_segment([point(-w, y), point(w, y)], stroke);
    }
}
struct Action {
    at: Rect,
    intent: Intent,
    adjust: bool,
}
impl Action {
    fn new(at: Rect, intent: Intent) -> Self {
        Self { at, intent, adjust: false }
    }
}
struct Layout {
    bounds: Rect,
    s: f32,
    left: f32,
    width: f32,
    mid: f32,
}
impl Layout {
    fn new(bounds: Rect) -> Self {
        let s = (bounds.width() / 1360.).min(bounds.height() / 820.).clamp(0.58, 2.);
        let left = bounds.left() + bounds.width().min(1680. * s) * 0.067;
        Self { bounds, s, left, width: (450. * s).max(322.).min(bounds.width() * 0.45), mid: bounds.center().y }
    }
    fn row(&self, y: f32, h: f32) -> Rect {
        Rect::from_center_size(pos2(self.left + self.width * 0.5, y), vec2(self.width, h * self.s))
    }
    fn masthead(&self, p: &Painter, title: &str, location: &str, y: f32, large: bool) {
        let s = self.s;
        if !location.is_empty() {
            let a = pos2(self.left, y - if large { 80. * s } else { 57. * s });
            p.line_segment([a, a + vec2(35. * s, 0.)], Stroke::new(2. * s, GOLD));
            label(
                p,
                a + vec2(48. * s, 0.),
                &location.to_uppercase(),
                FontId::monospace((14. * s).max(11.)),
                GOLD,
                self.width - 48. * s,
                1.65 * s,
            );
        }
        let size = if large {
            115.
        } else if title.chars().count() > 12 {
            51.
        } else {
            68.
        };
        label(
            p,
            pos2(self.left - 4. * s, y),
            &title.to_uppercase(),
            display(size * s),
            PAPER,
            self.width * 1.15,
            -0.046 * size * s,
        );
    }
    fn footer(&self, p: &Painter, options: bool) {
        let s = self.s;
        let at = pos2(self.left, self.bounds.bottom() - 48. * s);
        // Keep the controls legible over bright grass and changing skies.
        let mut shadow = eg::Mesh::default();
        for (i, (h, a)) in [(145., 0), (80., 53), (48., 131), (0., 177)].into_iter().enumerate() {
            for x in [self.bounds.left(), self.bounds.right()] {
                shadow.colored_vertex(pos2(x, self.bounds.bottom() - h * s), Ink::from_black_alpha(a));
            }
            if i > 0 {
                let v = 2 * i as u32;
                shadow.add_triangle(v - 2, v - 1, v);
                shadow.add_triangle(v - 1, v, v + 1);
            }
        }
        p.add(eg::Shape::mesh(shadow));
        let s = s.max(0.86);
        horizon(p, at + vec2(17. * s, 0.), s);
        label(p, at + vec2(48. * s, 0.), "DREAMLIGHT ENGINE", display(13. * s), PAPER, self.width, 1.5 * s);
        let right = pos2(self.bounds.right() - (self.left - self.bounds.left()), at.y);
        let hint = if options {
            "← →   Adjust      Esc   Back"
        } else {
            "↑ ↓   Select      Enter   Confirm      F11   Fullscreen"
        };
        let font = FontId::monospace(13.5 * s);
        let shadow = Ink::from_black_alpha(222);
        p.text(right + vec2(1., 1.), Align2::RIGHT_CENTER, hint, font.clone(), shadow);
        p.text(right, Align2::RIGHT_CENTER, hint, font, PAPER);
    }
    fn stroke(&self, p: &Painter, r: Rect, active: bool) {
        let s = self.s;
        if active {
            p.rect_filled(r, 0., Ink::from_rgba_unmultiplied(220, 214, 173, 24));
            p.rect_filled(Rect::from_min_size(r.min, vec2(3.5 * s, r.height())), 0., GOLD);
        }
        p.hline(r.x_range(), r.bottom(), Stroke::new(1., FAINT));
    }
}
fn toggle(yes: bool) -> String {
    if yes { "On" } else { "Off" }.to_owned()
}

impl Editor {
    fn adjust(&mut self, index: usize, d: i32) {
        let f = &mut self.front;
        match index {
            0 => {
                let q = [Quality::Low, Quality::Balanced, Quality::High, Quality::Ultra];
                let i = q.iter().position(|k| k == &self.options.quality).unwrap_or(2) as i32;
                self.options.quality = q[(i + d).rem_euclid(4) as usize];
            }
            1 => self.render_scale = ((20. * self.render_scale).round() as i32 + d).clamp(10, 30) as f32 / 20.,
            2 => {
                let current = f.volume.unwrap_or(self.scene.mixer.master);
                f.volume = Some(((20. * current).round() as i32 + d).clamp(0, 20) as f32 / 20.);
            }
            3 => f.sensitivity = (f.sensitivity + d).clamp(-18, 60),
            4 => f.invert = !f.invert,
            5 => f.still = !f.still,
            _ => {}
        }
    }
    fn options_list(&self, l: &Layout, p: &Painter, items: &mut Vec<Action>) {
        let s = l.s;
        let y = l.mid - 144. * s;
        l.masthead(p, "Settings", &self.scene.name, l.mid - 239. * s, false);
        let rows = [
            ("Graphics quality", format!("{:?}", self.options.quality)),
            ("Render scale", format!("{:.0}%", self.render_scale * 100.)),
            ("Master volume", format!("{:.0}%", self.front.volume.unwrap_or(self.scene.mixer.master) * 100.)),
            ("Mouse sensitivity", format!("{}%", 100 + self.front.sensitivity * 5)),
            ("Invert vertical look", toggle(self.front.invert)),
            ("Title camera drift", toggle(!self.front.still)),
            ("Back", String::new()),
        ];
        for (i, (title, value)) in rows.iter().enumerate() {
            let rect = l.row(y + 60. * s * i as f32, 60.);
            let active = i == self.front.cursor;
            let color = if active { GOLD } else { PAPER };
            l.stroke(p, rect, active);
            label(
                p,
                rect.left_center() + vec2(19. * s, 0.),
                title,
                display((20. * s).max(15.)),
                color,
                0.60 * l.width,
                -0.25 * s,
            );
            if !value.is_empty() {
                for (x, arrow) in [(147., ic::CARET_LEFT), (21., ic::CARET_RIGHT)] {
                    p.text(
                        rect.right_center() - vec2(x * s, 0.),
                        Align2::CENTER_CENTER,
                        arrow,
                        FontId::proportional(18. * s),
                        color,
                    );
                }
                p.text(
                    rect.right_center() - vec2(84. * s, 0.),
                    Align2::CENTER_CENTER,
                    value,
                    FontId::monospace((16. * s).max(12.)),
                    color,
                );
            }
            items.push(Action { at: rect, adjust: !value.is_empty(), intent: Intent::Back });
        }
    }
    fn pause_list(&self, l: &Layout, p: &Painter, items: &mut Vec<Action>) {
        let s = l.s;
        let game = self.game.as_ref().unwrap();
        let menu = self.scene.player.menu.as_ref();
        let entry = menu.and_then(|m| m.entries.get(self.front.slot));
        let name = entry.map_or(&game.scene.name, |e| &e.title);
        let mut rows = Vec::new();
        if self.at_results() {
            let title = &game.scene.player.completion;
            l.masthead(p, title, name, l.mid - 191. * s, false);
            if let Some(next) = menu.and_then(|m| m.entries.get(self.front.slot + 1)) {
                rows.push((next.title.as_str(), Intent::Launch(self.front.slot + 1)));
            }
            rows.push(("Play again", Intent::Restart));
        } else {
            l.masthead(p, "Paused", name, l.mid - 191. * s, false);
            rows.extend([
                ("Resume", Intent::Resume),
                ("Restart", Intent::Restart),
                ("Settings", Intent::Settings),
            ]);
        }
        if menu.is_some() {
            rows.push(("Start screen", Intent::Back));
        }
        rows.push(if self.player_only {
            ("Quit game", Intent::Quit)
        } else {
            ("Return to Studio", Intent::Studio)
        });
        for (i, (text, intent)) in rows.into_iter().enumerate() {
            let r = l.row(l.mid + (-87. + 66. * i as f32) * s, 66.);
            let active = i == self.front.cursor;
            l.stroke(p, r, active);
            label(
                p,
                r.left_center() + vec2(22. * s, 0.),
                text,
                display(25. * s),
                if active { GOLD } else { PAPER },
                l.width * 0.8,
                -0.35 * s,
            );
            if active {
                p.text(
                    r.right_center() - vec2(26. * s, 0.),
                    Align2::CENTER_CENTER,
                    ic::ARROW_RIGHT,
                    FontId::proportional(24. * s),
                    GOLD,
                );
            }
            items.push(Action::new(r, intent));
        }
    }
    fn destinations(&self, l: &Layout, p: &Painter, items: &mut Vec<Action>) {
        let s = l.s;
        let menu = self.scene.player.menu.as_ref().unwrap();
        let n = menu.entries.len();
        let rows = n.min(PAGE);
        let active = self.front.cursor;
        let first = (self.front.slot / PAGE) * PAGE;
        let origin = l.mid - (44. * (rows as f32 - 2.)) * s;
        let title = if menu.heading.is_empty() { &self.scene.name } else { &menu.heading };
        l.masthead(p, title, &menu.location, origin - 133. * s, true);
        let mut bottom = origin;
        for (i, entry) in menu.entries.iter().enumerate() {
            if i < first || i >= first + rows {
                items.push(Action::new(Rect::NOTHING, Intent::Launch(i)));
                continue;
            }
            let r = l.row(origin + (25. + 94. * (i - first) as f32) * s, 94.);
            bottom = r.bottom();
            let on = i == active;
            let ink = if on { GOLD } else { PAPER };
            if first == i {
                p.hline(r.x_range(), r.top(), Stroke::new(1., FAINT));
            }
            l.stroke(p, r, on);
            let a = r.left_center();
            let low = if entry.description.is_empty() { 0. } else { 12. };
            p.text(
                a + vec2(27. * s, -low * s),
                Align2::CENTER_CENTER,
                format!("{:02}", i + 1),
                FontId::monospace((15. * s).max(11.5)),
                if on { GOLD } else { MUTED },
            );
            label(
                p,
                a + vec2(56. * s, -low * s),
                &entry.title,
                display((27. * s).max(17.)),
                ink,
                l.width - 100. * s,
                -0.48 * s,
            );
            label(
                p,
                a + vec2(56. * s, 16. * s),
                &entry.description,
                FontId::proportional((15.1 * s).max(11.75)),
                if on { PAPER } else { MUTED },
                l.width - 74. * s,
                0.,
            );
            if on {
                p.text(
                    r.right_center() - vec2(26. * s, low * s),
                    Align2::CENTER_CENTER,
                    ic::ARROW_RIGHT,
                    FontId::proportional(23. * s),
                    GOLD,
                );
            }
            items.push(Action::new(r, Intent::Launch(i)));
        }
        let choices = [
            (ic::SLIDERS_HORIZONTAL, "Settings", Intent::Settings),
            if self.player_only {
                (ic::POWER, "Quit", Intent::Quit)
            } else {
                (ic::ARROW_BEND_UP_LEFT, "Studio", Intent::Studio)
            },
        ];
        for (i, (icon, caption, intent)) in choices.into_iter().enumerate() {
            let a = pos2(l.left + (i as f32) * 144. * s, bottom + 50. * s);
            let r = Rect::from_center_size(a + vec2(54. * s, 0.), vec2(123. * s, 43. * s));
            let on = active == n + i;
            let color = if on { GOLD } else { PAPER };
            p.text(a + vec2(12. * s, 0.), Align2::CENTER_CENTER, icon, FontId::proportional(22. * s), color);
            label(
                p,
                a + vec2(30. * s, 0.),
                caption,
                display((18. * s).max(13.)),
                color,
                r.width() - 24. * s,
                0.,
            );
            if on {
                p.hline(r.x_range(), r.bottom(), Stroke::new(2. * s, GOLD));
            }
            items.push(Action::new(r, intent));
        }
        if n > PAGE {
            p.text(
                pos2(l.left + l.width, bottom + 50. * s),
                Align2::RIGHT_CENTER,
                format!("{} / {}", first / PAGE + 1, n.div_ceil(PAGE)),
                FontId::monospace((14. * s).max(11.)),
                MUTED,
            );
        }
    }
    pub(super) fn front_panel(&mut self, ui: &mut Ui, home: bool) -> Intent {
        let l = Layout::new(self.viewport);
        let mut p = ui
            .ctx()
            .layer_painter(eg::LayerId::new(eg::Order::Background, eg::Id::unique("live start screen")));
        let results = self.at_results();
        if results && !self.paused {
            p.set_opacity(self.game.as_ref().unwrap().results_opacity());
        }
        shade(&p, l.bounds, ((l.left - l.bounds.left()) + l.width) * 1.67, 1.);
        let mut items = Vec::new();
        if self.front.settings {
            self.options_list(&l, &p, &mut items);
        } else if home {
            self.destinations(&l, &p, &mut items);
        } else {
            self.pause_list(&l, &p, &mut items);
        }
        l.footer(&p, self.front.settings);
        if self.last_error.is_some() || self.pending.is_some() {
            return Intent::None;
        }
        let key = |k| ui.input(|i| i.key_pressed(k));
        if key(Key::Escape) {
            if self.front.settings {
                return Intent::Back;
            }
            if results && self.player_only && self.scene.player.menu.is_some() {
                return Intent::Back;
            }
            if (home || results) && !self.player_only {
                return Intent::Studio;
            }
        }
        let (pointer, moved, clicked, wheel, shift) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.delta().length_sq() > 0.,
                i.pointer.primary_clicked(),
                i.events
                    .iter()
                    .find_map(
                        |e| if let eg::Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None },
                    )
                    .unwrap_or_default(),
                i.modifiers.shift,
            )
        });
        let hovered = pointer.and_then(|pos| items.iter().position(|it| it.at.contains(pos)));
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(eg::CursorIcon::PointingHand);
        }
        let n = items.len();
        let f = &mut self.front;
        if key(Key::ArrowUp) || key(Key::W) || (key(Key::Tab) && shift) || wheel > 0. {
            f.cursor = (f.cursor + n - 1) % n;
        } else if key(Key::ArrowDown) || key(Key::S) || key(Key::Tab) || wheel < 0. {
            f.cursor = (f.cursor + 1) % n;
        } else if let Some(i) = hovered
            && (moved || clicked)
        {
            f.cursor = i;
        }
        f.cursor = f.cursor.min(n - 1);
        let item = &items[f.cursor];
        if home
            && let Intent::Launch(i) = item.intent
            && i != f.slot
        {
            f.slot = i;
            f.changed = f.clock;
        }
        let click = clicked && hovered == Some(f.cursor);
        // A held skip key must not immediately launch the next trip.
        let enter = ui.input(|i| {
            i.events.iter().any(|e| {
                matches!(e, eg::Event::Key { key: Key::Enter | Key::Space, pressed: true, repeat: false, .. })
            })
        });
        if item.adjust {
            let left = key(Key::ArrowLeft) || key(Key::A);
            if click || enter || left || key(Key::ArrowRight) || key(Key::D) {
                let minus = click && pointer.unwrap().x < item.at.right() - 84. * l.s;
                self.adjust(self.front.cursor, if left || minus { -1 } else { 1 });
            }
        } else if click || enter {
            return item.intent;
        }
        Intent::None
    }
}
