//! Read the ground under a selected rigid foot once the viewport has
//! stopped moving. There are no surface reads while playing or orbiting.
use super::*;
use crate::walker::footing::Underside;
use egui::{Color32 as Color, TextureHandle};

#[derive(PartialEq)]
struct Key {
    id: Id,
    index: usize,
    time: f32,
    foot: crate::walker::Foot,
    radius: f32,
    camera: Vec3,
    generation: u64,
    terrain: u64,
    pressure: f32,
    quality: Quality,
    source: String,
}
#[derive(Default)]
pub(super) struct Probe {
    key: Option<Key>,
    result: Option<Result<(Underside, TextureHandle), String>>,
}
impl Editor {
    pub fn inspect_sole(&mut self, index: usize) -> Result<()> {
        let walk = self.scene.get(self.selection.id()).and_then(|e| e.walker.as_ref());
        anyhow::ensure!(walk.is_some_and(|w| index < w.legs.len()), "Select a valid foot index");
        self.motion.leg = index;
        self.motion.page = Page::Surface;
        Ok(())
    }
    pub(in crate::editor) fn measure_sole(&mut self, ctx: &eg::Context, r: &Renderer) {
        if !self.in_motion() || !self.inspector_open || self.motion.page != Page::Surface || self.motion.playing
        {
            self.motion.probe = Probe::default();
            return;
        }
        let m = &mut self.motion;
        let Some(e) = self.scene.get(m.id) else { return };
        let Some(w) = &e.walker else { return };
        let Some(mesh) = &e.mesh else { return };
        let Some(model) = r.resources.model(&mesh.source) else { return };
        let pose = w.evaluate(self.scene.poses()[&e.id].model, r.resources.field.as_deref(), m.time);
        let Some(foot) = pose.feet.get(m.leg) else { return };
        let key = Key {
            id: m.id,
            index: m.leg,
            time: m.time,
            foot: foot.clone(),
            radius: w.legs[m.leg].radius,
            camera: self.camera.position,
            generation: r.generation,
            terrain: r.resources.terrain_revision,
            pressure: w.pressure,
            quality: self.options.quality,
            source: mesh.source.clone(),
        };
        if m.probe.key.as_ref() != Some(&key) || r.stats.soil_uploads > 0 {
            m.probe.key = Some(key);
            m.probe.result = None;
            ctx.request_repaint();
            return;
        }
        if m.probe.result.is_some() {
            return;
        }
        let sample = w
            .solve(model, e.animation.as_ref(), m.time, &pose)
            .and_then(|solution| w.underside(r, model, &pose, &solution, m.leg));
        m.probe.result = Some(
            sample
                .map(|map| {
                    let pixels = map
                        .gaps
                        .iter()
                        .map(|&gap| {
                            if !gap.is_finite() {
                                return VOID;
                            }
                            if gap < -0.003 {
                                return ALERT;
                            }
                            if gap <= 0.003 {
                                return MINT;
                            }
                            let mix = ((gap - 0.003) / 0.032).clamp(0., 1.).sqrt();
                            Color::from_rgb(
                                (123. - 80. * mix) as u8,
                                (191. - 117. * mix) as u8,
                                (255. - 140. * mix) as u8,
                            )
                        })
                        .collect();
                    let image = eg::ColorImage::new([map.side, map.side], pixels);
                    let tex = ctx.load_texture("Sole clearance", image, eg::TextureOptions::NEAREST);
                    (map, tex)
                })
                .map_err(|e| e.to_string()),
        );
        ctx.request_repaint();
    }
}
impl Desk {
    pub(super) fn sole(&mut self, ui: &mut Ui, w: &Walker) {
        let Some(leg) = w.legs.get(self.leg) else {
            return;
        };
        ui.horizontal(|ui| {
            heading(ui, "Foot clearance");
            right(ui, |ui| {
                eg::ComboBox::from_id_salt("footprint_tip").width(98.).selected_text(&leg.tip).show_ui(
                    ui,
                    |ui| {
                        for (i, limb) in w.legs.iter().enumerate() {
                            ui.selectable_value(&mut self.leg, i, &limb.tip);
                        }
                    },
                );
            });
        });
        if self.playing {
            quiet(ui, "Pause to inspect a foot on the current terrain.");
            return;
        }
        let Some(result) = &self.probe.result else {
            quiet(ui, "Sampling the terrain…");
            return;
        };
        let (map, image) = match result {
            Ok(pair) => pair,
            Err(message) => {
                quiet(ui, message);
                return;
            }
        };
        let data = &map.footing;
        let side = ui.available_width().min(208.);
        let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), side), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(outer, 4., VOID);
        let rect = Rect::from_center_size(outer.center(), vec2(side, side));
        painter.image(image.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color::WHITE);
        painter.text(
            outer.left_top() + vec2(9., 7.),
            Align2::LEFT_TOP,
            if data.planted { "STANCE" } else { "SWING" },
            FontId::monospace(11.),
            SUB,
        );
        let pitch = side / map.side as f32;
        let mut text = format!("{:.1} mm grid", map.spacing * 1000.);
        if let Some(p) = response.hover_pos().filter(|p| rect.contains(*p)) {
            let cell = (p - rect.min) / pitch;
            let x = (cell.x as usize).min(map.side - 1);
            let y = (cell.y as usize).min(map.side - 1);
            let v = map.gaps[y * map.side + x];
            if v.is_finite() {
                let center = rect.min + vec2(x as f32 + 0.5, y as f32 + 0.5) * pitch;
                painter.circle_stroke(center, 4., Stroke::new(1.5, Color::WHITE));
                text = format!("{:+.1} mm", v * 1000.);
            }
        }
        painter.text(
            outer.right_bottom() - vec2(9., 6.),
            Align2::RIGHT_BOTTOM,
            text,
            FontId::monospace(11.),
            TEXT,
        );
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(SKY, "● Gap");
            ui.colored_label(MINT, "● Within 3 mm");
            ui.colored_label(ALERT, "● Buried");
        });
        let error = data.clearance * 1000.;
        ui.horizontal(|ui| {
            quiet(ui, "Closest point");
            right(ui, |ui| {
                ui.label(Rich::new(format!("{error:+.2} mm")).monospace().color(if error.abs() <= 3. {
                    MINT
                } else if error < 0. {
                    ALERT
                } else {
                    SKY
                }));
            });
        });
        quiet(ui, format!("{:.0}% in contact   ·   {} samples", 100. * data.contact_fraction, data.samples));
    }
}
