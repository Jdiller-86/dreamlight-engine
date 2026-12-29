use super::*;
use egui::{Color32, ScrollArea, Shape};

const LABEL: f32 = 106.;
const HEAD: f32 = 24.;
const ROW: f32 = 23.;
const HOLD: Color32 = Color32::from_rgb(40, 110, 97);
const SWING: Color32 = Color32::from_rgb(74, 57, 40);

impl Desk {
    pub(super) fn timeline(&mut self, ui: &mut Ui, walk: &Walker, path: &Course) {
        let duration = path.duration(walk);
        let width = (ui.available_width() - 8.).max(260.);
        let height = HEAD + ROW * walk.legs.len() as f32;
        ScrollArea::vertical().id_salt("gait_tracks").auto_shrink([false, true]).show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
            let start = rect.left() + LABEL;
            let rail = rect.right() - start - 12.;
            let x = |t: f32| start + rail * (t / duration).clamp(0., 1.);
            if (response.dragged() || response.clicked() || response.is_pointer_button_down_on())
                && let Some(pos) = response.interact_pointer_pos()
            {
                if pos.x >= start || response.dragged() {
                    self.time = ((pos.x - start) / rail).clamp(0., 1.) * duration;
                    self.playing = false;
                } else if pos.y > rect.top() + HEAD {
                    self.leg = (((pos.y - rect.top() - HEAD) / ROW) as usize).min(walk.legs.len() - 1);
                    self.page = Page::Rig;
                }
            }
            let paint = ui.painter_at(rect);
            paint.rect_filled(rect, 4., FIELD);
            let label = |p, a, s: String, c| paint.text(p, a, s, FontId::monospace(11.5), c);
            label(rect.min + vec2(9., 12.), Align2::LEFT_CENTER, "CONTACT".into(), SUB);
            let raw = duration / (rail / 85.).max(2.);
            let unit = 10_f32.powf(raw.log10().floor());
            let step = [1., 2., 5., 10.].into_iter().find(|k| k * unit >= raw).unwrap_or(10.) * unit;
            for i in 0..=128 {
                let t = i as f32 * step;
                if t > duration {
                    break;
                }
                let mark = x(t);
                paint.vline(mark, rect.y_range(), Stroke::new(1., EDGE));
                let message = if step >= 1. { format!("{t:.0}s") } else { format!("{t:.2}s") };
                if mark + 34. < rect.right() {
                    label(pos2(mark + 5., rect.top() + 12.), Align2::LEFT_CENTER, message, SUB);
                }
            }
            let stride = path.stride(walk);
            let count = (path.length / stride).round();
            let half = walk.stance * 0.5;
            let at = |cycle: f32| x(path.time_at(walk, (cycle * stride).clamp(0., path.length)));
            for (i, leg) in walk.legs.iter().enumerate() {
                let y = rect.top() + HEAD + i as f32 * ROW;
                let band = Rect::from_min_size(pos2(rect.left(), y), vec2(width, ROW));
                if !ui.is_rect_visible(band) {
                    continue;
                }
                let selected = i == self.leg;
                if selected {
                    paint.rect_filled(band, 2., MARK);
                }
                let name = paint.with_clip_rect(
                    band.intersect(Rect::from_min_max(band.min, pos2(start - 6., band.bottom())))
                        .intersect(ui.clip_rect()),
                );
                name.text(
                    pos2(rect.left() + 9., y + ROW * 0.5),
                    Align2::LEFT_CENTER,
                    &leg.tip,
                    FontId::proportional(12.),
                    if selected { WARM } else { TEXT },
                );
                if count > rail * 0.65 {
                    label(pos2(start, y + ROW * 0.5), Align2::LEFT_CENTER, format!("{count:.0} cycles"), SUB);
                    continue;
                }
                for k in 0..=count as i32 + 1 {
                    let station = k as f32 - leg.phase;
                    let a = at(station - half);
                    let b = at(station + half);
                    let c = at(station + 1. - half);
                    let area =
                        |a: f32, b: f32| Rect::from_min_max(pos2(a + 0.5, y + 3.), pos2(b - 0.5, y + ROW - 3.));
                    if b - a > 1. {
                        paint.rect_filled(area(a, b), 2., HOLD);
                        paint.hline(a..=b, y + ROW - 5., Stroke::new(1.4, MINT));
                    }
                    if c - b > 1. {
                        paint.rect_filled(area(b, c), 2., SWING);
                        let arc = (0..=10)
                            .map(|j| {
                                let t = j as f32 / 10.;
                                pos2(b + (c - b) * t, y + ROW - 5. - 10. * (4. * t * (1. - t)).powi(2))
                            })
                            .collect::<Vec<_>>();
                        paint.add(Shape::line(arc, Stroke::new(1.2, WARM)));
                    }
                }
            }
            let now = x(self.time);
            paint.vline(now, rect.y_range(), Stroke::new(3., VOID));
            paint.vline(now, rect.y_range(), Stroke::new(1.5, TEXT));
            let p = pos2(now, rect.top());
            paint.add(Shape::convex_polygon(
                vec![p + vec2(-5., 0.), p + vec2(5., 0.), p + vec2(0., 8.)],
                TEXT,
                Stroke::NONE,
            ));
            if let Some(at) = response.hover_pos() {
                if at.x >= start {
                    ui.ctx().set_cursor_icon(eg::CursorIcon::ResizeHorizontal);
                    let time = ((at.x - start) / rail).clamp(0., 1.) * duration;
                    paint.vline(x(time), rect.y_range(), Stroke::new(1., Color32::from_white_alpha(120)));
                    response.on_hover_text(format!(
                        "{time:.2} s    {:.2} m   ·   Drag to scrub",
                        path.distance(walk, time)
                    ));
                } else {
                    response.on_hover_text("Select a joint to edit its placement and phase");
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(MINT, format!("{}  Planted", ic::MINUS));
            ui.colored_label(WARM, format!("{}  In flight", ic::WAVE_SINE));
            ui.separator();
            quiet(ui, format!("{:.2} m stride   ·   {:.0}% on ground", path.stride(walk), walk.stance * 100.));
        });
    }
}
