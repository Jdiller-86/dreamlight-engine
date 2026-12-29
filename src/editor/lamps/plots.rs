use super::*;
use crate::photometry::Profile;
use eg::{Align2, Color32 as Color, FontId, Pos2, Sense, Stroke, pos2, vec2};

pub(super) struct Beam<'a> {
    pub lamp: &'a Light,
    pub data: Option<&'a Profile>,
    pub shape: Option<Shape>,
}
#[derive(PartialEq)]
struct FieldKey {
    light: Light,
    shape: Option<Shape>,
    source: usize,
    distance: f32,
    width: f32,
    size: [usize; 2],
}
#[derive(Default)]
pub(super) struct Field {
    key: Option<FieldKey>,
    handle: Option<eg::TextureHandle>,
}

const RAMP: [[u8; 3]; 7] = [
    [11, 15, 19],
    [28, 46, 92],
    [18, 122, 179],
    [41, 201, 163],
    [237, 217, 89],
    [255, 107, 31],
    [255, 245, 219],
];
fn color(value: f32) -> Color {
    let x = (value.max(0.001).log10() + 3.).clamp(0., 6.);
    let i = (x as usize).min(5);
    let [r, g, b] = std::array::from_fn(|k| {
        let l = RAMP[i][k] as f32;
        (l + (RAMP[i + 1][k] as f32 - l) * (x - i as f32)).round() as u8
    });
    Color::from_rgb(r, g, b)
}
fn curve(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
impl Beam<'_> {
    fn profile(&self, polar: f32, c: f32) -> f32 {
        if let Some(design) = self.shape {
            return design.relative(polar, c);
        }
        self.data.map_or(1., |p| p.candela(polar, c) / p.peak)
    }
    fn gain(&self, polar: f32, c: f32) -> f32 {
        let scale = if self.lamp.kind == LightKind::Spot {
            let edge = (self.lamp.angle * 0.5).to_radians().cos();
            curve((polar.to_radians().cos() - edge) / ((1. - edge) * 0.36).max(1e-6))
        } else {
            1.
        };
        self.profile(polar, c) * scale
    }
    fn lux(&self, d: f32, offset: eg::Vec2) -> f32 {
        let polar = offset.length().atan2(d).to_degrees();
        let az = offset.y.atan2(offset.x).to_degrees();
        let d2 = d * d + offset.length_sq();
        let mask = (1. - (d2 / (self.lamp.range * self.lamp.range).max(0.001)).powi(2)).max(0.).powi(2);
        let intensity = self.lamp.intensity * self.lamp.color.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        self.gain(polar, az) * intensity * d / d2.sqrt() * mask / d2.max(0.04)
    }
    pub fn polar(&self, ui: &mut Ui, side: f32, height: f32) {
        ui.horizontal(|ui| {
            heading(ui, "Beam");
            right(ui, |ui| {
                ui.label(eg::RichText::new("C90").size(12.).color(MINT));
                ui.label(eg::RichText::new("C0").size(12.).color(WARM));
            });
        });
        let (rect, response) = ui.allocate_exact_size(vec2(side, height), Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 4., FIELD);
        let up = self.lamp.kind == LightKind::Point
            && (92..=180).step_by(4).any(|a| self.gain(a as f32, 0.) > 0.02 || self.gain(a as f32, 90.) > 0.02);
        let radius = (rect.width() * 0.45).min(height * if up { 0.445 } else { 0.76 });
        let center = pos2(rect.center().x, if up { rect.center().y } else { rect.top() + height * 0.135 });
        let pen = Stroke::new(1., EDGE);
        for i in 1..=4 {
            let s = radius * i as f32 * 0.25;
            p.circle_stroke(center, s, pen);
        }
        for i in 0..12 {
            let (s, c) = (i as f32 * std::f32::consts::PI / 6.).sin_cos();
            p.line_segment([center, center + vec2(s, c) * radius], pen);
        }
        for (axis, col) in [(0., WARM), (90., MINT)] {
            let line: Vec<Pos2> = (-180..=180)
                .map(|a| {
                    let f = a as f32;
                    let (s, c) = f.to_radians().sin_cos();
                    center + vec2(s, c) * (self.gain(f.abs(), if a < 0 { axis + 180. } else { axis }) * radius)
                })
                .collect();
            p.add(eg::Shape::line(line, Stroke::new(1.8, col)));
        }
        p.circle_filled(center, 2.5, TEXT);
        p.text(
            rect.left_bottom() + vec2(7., -5.),
            Align2::LEFT_BOTTOM,
            format!("{:.1} cd", self.lamp.intensity),
            FontId::monospace(11.),
            SUB,
        );
        if let Some(pos) = response.hover_pos() {
            let v = pos - center;
            let polar = v.x.abs().atan2(v.y).to_degrees();
            let c = if v.x >= 0. { 0. } else { 180. };
            p.line_segment([center, pos], Stroke::new(1., TEXT));
            response.on_hover_text(format!(
                "Polar {polar:.1}°\nC{c}   {:.2} cd\nC{}   {:.2} cd",
                self.gain(polar, c) * self.lamp.intensity,
                c + 90.,
                self.gain(polar, c + 90.) * self.lamp.intensity
            ));
        }
    }
    pub fn plot(&self, ui: &mut Ui, field: &mut Field, distance: &mut f32, width: &mut f32, size: eg::Vec2) {
        ui.horizontal(|ui| {
            heading(ui, "Target");
            quiet(ui, "at");
            ui.add(eg::DragValue::new(distance).suffix(" m").speed(0.025).range(0.05..=500.));
            quiet(ui, "width");
            ui.add(eg::DragValue::new(width).suffix(" m").speed(0.025).range(0.05..=500.));
        });
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter_at(rect);
        let d = *distance;
        let span = *width;
        let w = (size.x.round() as usize).clamp(90, 380);
        let h = ((w as f32 / rect.aspect_ratio()).round() as usize).clamp(36, 250);
        let key = FieldKey {
            light: self.lamp.clone(),
            shape: self.shape,
            source: self.data.map_or(0, |p| p as *const _ as usize),
            distance: d,
            width: span,
            size: [w, h],
        };
        if field.key.as_ref() != Some(&key) {
            let mut pixels = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let at = vec2(
                        (x as f32 + 0.5) / w as f32 - 0.5,
                        (0.5 - (y as f32 + 0.5) / h as f32) / rect.aspect_ratio(),
                    ) * span;
                    pixels.push(color(self.lux(d, at)));
                }
            }
            let image = eg::ColorImage::new([w, h], pixels);
            if let Some(t) = &mut field.handle {
                t.set(image, eg::TextureOptions::LINEAR);
            } else {
                field.handle = Some(ui.ctx().load_texture("Light meter", image, eg::TextureOptions::LINEAR));
            }
            field.key = Some(key);
        }
        let tex = field.handle.as_ref().unwrap();
        p.image(tex.id(), rect, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color::WHITE);
        let pitch = rect.width() / span;
        let unit = 10.0_f32.powf((span * 0.21).log10().floor());
        let step = [unit, 2. * unit, 5. * unit, 10. * unit]
            .into_iter()
            .find(|t| t * pitch >= 39.)
            .unwrap_or(10. * unit);
        for axis in [eg::Vec2::X, eg::Vec2::Y] {
            let across = axis.rot90() * rect.size().length();
            for i in -18..=18 {
                let pt = rect.center() + axis * (i as f32 * step * pitch);
                if rect.contains(pt) {
                    p.line_segment(
                        [pt - across, pt + across],
                        Stroke::new(1., Color::from_white_alpha(if i == 0 { 86 } else { 31 })),
                    );
                }
            }
        }
        let probe = response.hover_pos().unwrap_or(rect.center());
        let offset = (probe - rect.center()) * vec2(1., -1.) / pitch;
        let value = self.lux(d, offset);
        p.circle_stroke(probe, 4., Stroke::new(3., VOID));
        p.circle_stroke(probe, 4., Stroke::new(1., Color::WHITE));
        let corner = rect.left_top() + vec2(7., 6.);
        let label = format!("{:.2} lx", value);
        let text = p.layout_no_wrap(label, FontId::monospace(12.5), Color::WHITE);
        p.rect_filled(
            Rect::from_min_size(corner, text.size() + vec2(12., 7.)),
            3.,
            Color::from_black_alpha(184),
        );
        p.galley(corner + vec2(6., 3.), text, Color::WHITE);
        response.on_hover_text(format!("Right {:.2} m    Up {:.2} m\nGrid {step:.2} m   ·   direct light on a clear plane\nFlicker and scene obstructions are excluded",offset.x,offset.y));
    }
}
pub(super) fn legend(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 23.), Sense::hover());
    let p = ui.painter();
    let ramp = rect.shrink2(vec2(19., 0.));
    for i in 0..96 {
        let t = i as f32 / 96.;
        let w = ramp.width() / 96.;
        p.rect_filled(
            Rect::from_min_size(pos2(ramp.left() + t * ramp.width(), ramp.top()), vec2(w + 1., 4.)),
            0.,
            color(10f32.powf(6. * t - 3.)),
        );
    }
    for (i, text) in ["0.001", "0.01", "0.1", "1 lx", "10", "100", "1k"].iter().enumerate() {
        if width < 300. && i % 2 == 1 {
            continue;
        }
        p.text(
            pos2(ramp.left() + i as f32 / 6. * ramp.width(), ramp.bottom()),
            Align2::CENTER_BOTTOM,
            text,
            FontId::monospace(10.),
            SUB,
        );
    }
}
pub(in crate::editor) fn thumbnail(profile: &Profile) -> image::RgbaImage {
    image::RgbaImage::from_fn(176, 110, |x, y| {
        let v = vec2(x as f32 - 87.5, 54.5 - y as f32) / 42.;
        let a = v.length().atan().to_degrees();
        let b = v.y.atan2(v.x).to_degrees();
        let t = (profile.candela(a, b) / profile.peak).cbrt();
        image::Rgba([(19. + 231. * t) as u8, (22. + 180. * t) as u8, (27. + 98. * t) as u8, 255])
    })
}
