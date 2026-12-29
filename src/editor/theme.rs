use egui::{
    self as eg, Align, Button, Color32 as Color, FontId, Frame, Layout, Margin, Pos2, Rect, Response, RichText,
    Stroke, TextStyle, Ui, Vec2,
};
use egui_phosphor::regular as ic;
use glam::Vec3;
use std::fmt::Debug;

pub const VOID: Color = Color::from_rgb(18, 21, 25);
pub const PANEL: Color = Color::from_rgb(31, 35, 41);
pub const BAR: Color = Color::from_rgb(39, 44, 51);
pub const FIELD: Color = Color::from_rgb(22, 26, 31);
pub const EDGE: Color = Color::from_rgb(58, 65, 74);
pub const TEXT: Color = Color::from_rgb(226, 231, 236);
pub const SUB: Color = Color::from_rgb(165, 176, 189);
pub const WARM: Color = Color::from_rgb(255, 190, 101);
pub const MINT: Color = Color::from_rgb(122, 226, 186);
pub const SKY: Color = Color::from_rgb(130, 194, 255);
pub const ALERT: Color = Color::from_rgb(255, 133, 118);
pub const MARK: Color = Color::from_rgb(73, 60, 43);
pub const AXES: [Color; 3] =
    [Color::from_rgb(247, 121, 119), Color::from_rgb(147, 214, 119), Color::from_rgb(116, 179, 252)];
pub fn install(ctx: &eg::Context) {
    let mut fonts = eg::FontDefinitions::default();
    let face = eg::FontData::from_static(include_bytes!("../../resources/Studio.ttf"));
    fonts.font_data.insert("Studio Sans".into(), face.into());
    fonts.families.get_mut(&eg::FontFamily::Proportional).unwrap().insert(0, "Studio Sans".into());
    let mono = eg::FontData::from_static(include_bytes!("../../resources/IBMPlexMono-Regular.ttf"));
    fonts.font_data.insert("IBM Plex Mono".into(), mono.into());
    fonts.families.entry(eg::FontFamily::Monospace).or_default().insert(0, "IBM Plex Mono".into());
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let display = eg::FontData::from_static(include_bytes!("../../resources/SpaceGrotesk-Bold.ttf"));
    fonts.font_data.insert("Space Grotesk".into(), display.into());
    let mut family = fonts.families[&eg::FontFamily::Proportional].clone();
    family.insert(0, "Space Grotesk".into());
    fonts.families.insert(eg::FontFamily::Name("Display".into()), family);
    ctx.set_fonts(fonts);
    ctx.set_theme(eg::Theme::Dark);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(7., 5.);
        s.spacing.interact_size = Vec2::new(26., 26.);
        s.spacing.button_padding = Vec2::new(8., 4.);
        s.spacing.slider_width = 105.;
        s.spacing.combo_width = 118.;
        s.spacing.indent = 15.;
        for (k, v) in [
            (TextStyle::Body, 13.),
            (TextStyle::Button, 13.),
            (TextStyle::Heading, 17.),
            (TextStyle::Small, 11.5),
        ] {
            s.text_styles.insert(k, FontId::proportional(v));
        }
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
        let v = &mut s.visuals;
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1., EDGE);
        v.window_corner_radius = 6.into();
        v.menu_corner_radius = 5.into();
        v.override_text_color = Some(TEXT);
        v.weak_text_color = Some(SUB);
        v.faint_bg_color = BAR;
        v.extreme_bg_color = FIELD;
        v.selection.bg_fill = MARK;
        v.selection.stroke = Stroke::new(1., WARM);
        v.hyperlink_color = SKY;
        v.warn_fg_color = WARM;
        v.error_fg_color = ALERT;
        for (w, bg, fg, edge) in [
            (&mut v.widgets.noninteractive, PANEL, TEXT, EDGE),
            (&mut v.widgets.inactive, FIELD, TEXT, Color::from_rgb(46, 52, 59)),
            (&mut v.widgets.hovered, Color::from_rgb(57, 65, 75), Color::WHITE, SUB),
            (&mut v.widgets.active, MARK, WARM, WARM),
            (&mut v.widgets.open, Color::from_rgb(51, 59, 67), TEXT, SKY),
        ] {
            w.corner_radius = 4.into();
            w.bg_fill = bg;
            w.weak_bg_fill = bg;
            w.fg_stroke = Stroke::new(1.4, fg);
            w.bg_stroke = Stroke::new(1., edge);
            w.expansion = 0.;
        }
        s.animation_time = 0.115;
    });
}
pub fn panel(fill: Color, pad: i8) -> Frame {
    Frame::NONE.fill(fill).inner_margin(Margin::same(pad))
}
pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(14.5).color(TEXT));
}
pub fn quiet(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text).color(SUB).size(12.))
}
pub fn icon(ui: &mut Ui, s: &str, hint: &str, active: bool) -> Response {
    let c = if active { WARM } else { TEXT };
    let b = Button::new(RichText::new(s).color(c).size(17.)).frame_when_inactive(active).selected(active);
    ui.add_sized([27., 26.], b).on_hover_text(hint)
}
pub fn flat(ui: &mut Ui, label: impl Into<String>, active: bool) -> Response {
    ui.add(
        Button::new(RichText::new(label).color(if active { WARM } else { TEXT }))
            .frame_when_inactive(active)
            .selected(active),
    )
}
pub fn primary(ui: &mut Ui, label: impl Into<String>, color: Color) -> Response {
    ui.add(
        Button::new(RichText::new(label).size(13.).color(VOID).strong())
            .fill(color)
            .stroke(Stroke::NONE)
            .min_size(Vec2::new(66., 28.)),
    )
}
pub fn right(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::right_to_left(Align::Center), content);
}
pub fn line(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.), eg::Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1., EDGE));
}
pub fn section(ui: &mut Ui, icon: &str, title: &str, open: bool, content: impl FnOnce(&mut Ui)) {
    ui.add_space(3.);
    line(ui);
    eg::CollapsingHeader::new(RichText::new(format!("{icon}  {title}")).size(13.5).strong().color(TEXT))
        .default_open(open)
        .show_background(false)
        .show_unindented(ui, |ui| {
            ui.add_space(2.);
            content(ui);
            ui.add_space(5.);
        });
}
pub fn row(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            let w = (ui.available_width() * 0.37).clamp(74., 112.);
            ui.add_sized(
                [w, 22.],
                eg::Label::new(RichText::new(label).color(SUB).size(12.5)).halign(Align::Min).truncate(),
            )
            .on_hover_text(label);
            content(ui);
        });
    });
}
pub fn value(ui: &mut Ui, label: &str, x: &mut f32, range: std::ops::RangeInclusive<f32>, speed: f32) {
    row(ui, label, |ui| {
        ui.add_sized(
            [ui.available_width(), 24.],
            eg::DragValue::new(x).speed(speed).range(range).max_decimals(4),
        );
    });
}
pub fn slider(ui: &mut Ui, label: &str, x: &mut f32, range: std::ops::RangeInclusive<f32>) {
    row(ui, label, |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 60.).max(36.);
        ui.add(eg::Slider::new(x, range).max_decimals(3));
    });
}
pub fn vector(ui: &mut Ui, label: &str, v: &mut Vec3, speed: f32) {
    ui.push_id(label, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let w = (ui.available_width() * 0.235).clamp(47., 77.);
            ui.add_sized(
                [w, 22.],
                eg::Label::new(RichText::new(label).color(SUB).size(12.)).halign(Align::Min).truncate(),
            )
            .on_hover_text(label);
            let col = ((ui.available_width() - 6.) / 3.).floor();
            for (i, x) in ["X", "Y", "Z"].into_iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.visuals_mut().override_text_color = Some(AXES[i]);
                    ui.add_sized(
                        [col, 24.],
                        eg::DragValue::new(&mut v[i]).speed(speed).max_decimals(3).min_decimals(1),
                    )
                    .on_hover_text(format!("{label} {x} · drag or type"));
                });
            }
        });
    });
}
pub fn rgb(ui: &mut Ui, label: &str, v: &mut Vec3) {
    row(ui, label, |ui| {
        let mut color = v.to_array();
        if ui.color_edit_button_rgb(&mut color).changed() {
            *v = Vec3::from_array(color);
        }
        let bytes = v.clamp(Vec3::ZERO, Vec3::ONE).powf(1. / 2.2) * 255.;
        quiet(ui, format!("#{:02X}{:02X}{:02X}", bytes.x as u8, bytes.y as u8, bytes.z as u8));
    });
}
pub fn combo<T: PartialEq + Debug + Copy>(ui: &mut Ui, label: &str, v: &mut T, items: &[T]) {
    row(ui, label, |ui| {
        choices(ui, v, items, ui.available_width());
    });
}
pub fn choices<T: PartialEq + Debug + Copy>(ui: &mut Ui, v: &mut T, items: &[T], width: f32) -> Response {
    eg::ComboBox::from_id_salt(ui.next_auto_id())
        .selected_text(format!("{v:?}"))
        .width(width)
        .show_ui(ui, |ui| {
            for &item in items {
                ui.selectable_value(v, item, format!("{item:?}"));
            }
        })
        .response
}
pub fn logo(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(28.), eg::Sense::hover());
    let p = ui.painter();
    let center = r.center() + Vec2::new(0., 3.);
    let arc: Vec<_> = (0..=32)
        .map(|i| {
            let a = std::f32::consts::PI * (1. + i as f32 / 32.);
            center + Vec2::angled(a) * 10.
        })
        .collect();
    p.add(eg::Shape::line(arc, Stroke::new(2.4, WARM)));
    p.circle_filled(center - Vec2::Y * 1.6, 3.8, WARM);
    p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), center.y), r.right_bottom()), 0., PANEL);
    for (y, w) in [(0., 12.), (4., 7.)] {
        p.line_segment([center + Vec2::new(-w, y), center + Vec2::new(w, y)], Stroke::new(2., WARM));
    }
}
pub fn filter(ui: &mut Ui, text: &mut String, label: &str) {
    let width = ui.available_width();
    ui.horizontal(|ui| {
        ui.label(RichText::new(ic::MAGNIFYING_GLASS).size(16.).color(SUB));
        ui.add_sized([(width - 28.).max(50.), 25.], eg::TextEdit::singleline(text).hint_text(label));
    });
}
