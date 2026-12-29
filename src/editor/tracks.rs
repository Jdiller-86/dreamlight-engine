//! Non-destructive tracks and per-surface footstep sounds.
use super::{
    inspector::{file, stem},
    theme::*,
    *,
};
use crate::{audio, terrain::pressure};
use egui::{RichText, Ui};
use egui_phosphor::regular as ic;

pub(super) struct TrackTools {
    pub tab: usize,
    stamp: Imprint,
    space: f32,
    alternate: bool,
    follow: bool,
    selected: usize,
}
impl Default for TrackTools {
    fn default() -> Self {
        Self { tab: 0, stamp: Imprint::default(), space: 0.675, alternate: true, follow: true, selected: 0 }
    }
}
impl TrackTools {
    fn next(&self, at: Vec2, prev: Option<Vec2>) -> Imprint {
        let mut m = self.stamp.clone();
        m.center = at;
        if let Some(v) = prev {
            let dir = at - v;
            if self.follow && dir.length_squared() > 0.0001 {
                m.yaw = dir.x.atan2(-dir.y).to_degrees();
            }
            if self.alternate && matches!(m.kind, Print::Left | Print::Right) {
                let side = if m.kind == Print::Left { -1. } else { 1. };
                let a = m.yaw.to_radians();
                m.center += Vec2::from_angle(a) * (side * m.length * 0.289);
                m.yaw += side * 4.8;
            }
        }
        m
    }
    pub fn place(&mut self, at: Vec2, prev: &mut Option<Vec2>, marks: &mut Vec<Imprint>, erase: bool) {
        if erase {
            let r = self.stamp.length * 0.64;
            marks.retain(|m| m.center.distance_squared(at) > r * r);
            *prev = Some(at);
            return;
        }
        if marks.len() >= 32768 || prev.is_some_and(|v| at.distance(v) < self.space) {
            return;
        }
        let point = prev.map_or(at, |old| old + (at - old).normalize_or_zero() * self.space);
        marks.push(self.next(point, *prev));
        if self.alternate {
            self.stamp.kind = match self.stamp.kind {
                Print::Left => Print::Right,
                Print::Right => Print::Left,
                k => k,
            };
        }
        *prev = Some(point);
    }

    // Trace the actual stamp boundary in terrain coordinates. The outline
    // and its arrow remain legible on banks oriented away from the camera.
    pub fn guide(&self, at: Vec2, prev: Option<Vec2>, erase: bool) -> Vec<(Vec2, Vec2)> {
        if erase {
            let p =
                |i| at + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 40.) * self.stamp.length * 0.64;
            return (0..40).map(|i| (p(i), p(i + 1))).collect();
        }
        let mark = self.next(at, prev);
        let right = Vec2::from_angle(mark.yaw.to_radians());
        let fwd = Vec2::new(right.y, -right.x);
        let world = |v: Vec2| mark.center + mark.length * (right * v.x + fwd * v.y);
        let mut out = vec![];
        const N: usize = 26;
        let point = |x: usize, z: usize| (Vec2::new(x as f32, z as f32) / N as f32 - 0.5) * 1.06;
        let mut field = [[0.; N + 1]; N + 1];
        for (i, row) in field.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = pressure::profile(mark.kind, point(i, j)).0;
            }
        }
        for x in 0..N {
            for z in 0..N {
                let cells = [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)];
                let mut last = None;
                for i in 0..4 {
                    let ((a, b), (c, d)) = (cells[i], cells[(i + 1) % 4]);
                    let (s, t) = (field[a][b], field[c][d]);
                    if (s > 0.) == (t > 0.) {
                        continue;
                    }
                    let crossing = world(point(a, b).lerp(point(c, d), s / (s - t)));
                    if let Some(a) = last.take() {
                        out.push((a, crossing));
                    } else {
                        last = Some(crossing);
                    }
                }
            }
        }
        for x in [-0.08, 0.08] {
            out.push((world(Vec2::new(x, 0.55)), world(Vec2::new(0., 0.645))));
        }
        out
    }
}

impl Editor {
    pub fn show_tracks(&mut self) {
        self.select(Selection::Terrain);
        self.tracks.tab = 2;
        self.inspector_open = true;
    }
    pub(super) fn track_tools(&mut self, ui: &mut Ui, r: &Renderer) {
        let Some(t) = &mut self.scene.terrain else { return };
        if !t.detail.geometry {
            quiet(ui, "Tracks use the adaptive terrain mesh.");
            if primary(ui, "Enable displacement", MINT).clicked() {
                t.detail.geometry = true;
            }
            return;
        }
        let tools = &mut self.tracks;
        let soil = &mut self.scene.soil;
        let marks = &mut self.scene.impressions;
        section(ui, ic::FOOTPRINTS, "Track brush", true, |ui| {
            if self.tool != Tool::Sculpt && primary(ui, "Activate brush", MINT).clicked() {
                self.tool = Tool::Sculpt;
            }
            let previous = tools.stamp.kind;
            combo(ui, "Shape", &mut tools.stamp.kind, Print::ALL);
            if previous != tools.stamp.kind {
                let (len, space) = match tools.stamp.kind {
                    Print::Left | Print::Right => (soil.length, 0.675),
                    Print::Hoof => (0.121, 0.47),
                    Print::Paw => (0.095, 0.31),
                    Print::Scuff => (0.314, 0.165),
                    Print::Impact => (0.134, 0.211),
                };
                tools.stamp.length = len;
                tools.space = space;
            }
            value(ui, "Length (m)", &mut tools.stamp.length, 0.025..=1.6, 0.002);
            slider(ui, "Heading (°)", &mut tools.stamp.yaw, -180.0..=180.);
            slider(ui, "Pressure", &mut tools.stamp.pressure, 0.01..=4.);
            value(ui, "Spacing (m)", &mut tools.space, 0.02..=12., 0.005);
            ui.horizontal(|ui| {
                ui.checkbox(&mut tools.follow, "Follow stroke");
                if matches!(tools.stamp.kind, Print::Left | Print::Right) {
                    ui.checkbox(&mut tools.alternate, "Alternate feet");
                }
            });
            ui.horizontal(|ui| {
                quiet(ui, format!("{} marks", marks.len()));
                if !marks.is_empty() && ui.button("Remove last").clicked() {
                    marks.pop();
                }
            });
            if flat(ui, "Preview pressure", self.options.view == ViewMode::Pressure).clicked() {
                self.options.view =
                    if self.options.view == ViewMode::Pressure { ViewMode::Lit } else { ViewMode::Pressure };
            }
            quiet(ui, "Click to place, drag for a trail or hold Ctrl to erase.");
        });
        section(ui, ic::GAME_CONTROLLER, "Player contact", true, |ui| {
            ui.checkbox(&mut soil.footsteps, "Leave tracks during play");
            value(ui, "Boot (m)", &mut soil.length, 0.05..=0.8, 0.002);
            value(ui, "Stride (m)", &mut soil.stride, 0.05..=10., 0.01);
            slider(ui, "Footstep gain", &mut soil.volume, 0.0..=4.);
        });
        section(ui, ic::STACK, "Material response", true, |ui| {
            let i = &mut tools.selected;
            row(ui, "Layer", |ui| {
                let label = |idx: usize| {
                    if idx == 4 {
                        "Standing water".to_owned()
                    } else {
                        format!("{}   {}", idx + 1, stem(&t.layers[idx]))
                    }
                };
                eg::ComboBox::from_id_salt("soil layer")
                    .selected_text(label(*i))
                    .truncate()
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for index in 0..=4 {
                            ui.selectable_value(i, index, label(index));
                        }
                    });
            });
            let clips = if *i == 4 {
                quiet(ui, "Plays in water at least 1.5 mm deep. The soil below still controls the imprint.");
                &mut soil.splashes
            } else {
                let layer = &mut soil.layers[*i];
                let mut mm = layer.sink * 1000.;
                value(ui, "Sink (mm)", &mut mm, 0.0..=40., 0.1);
                if (mm - layer.sink * 1000.).abs() > 0.00001 {
                    layer.sink = mm * 0.001;
                }
                &mut layer.clips
            };
            let n = clips.len();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{n} step sounds")).color(TEXT));
                if n < 64 && icon(ui, ic::PLUS, "Add a variation", false).clicked() {
                    clips.push("step".into());
                }
                if n > 0 && icon(ui, ic::MINUS, "Remove last variation", false).clicked() {
                    clips.pop();
                }
            });
            for (j, track) in clips.iter_mut().enumerate() {
                ui.push_id(j, |ui| {
                    file(
                        ui,
                        &format!("Take {}", j + 1),
                        track,
                        audio::SYNTH
                            .iter()
                            .copied()
                            .chain(self.assets.iter().filter(|s| project::is_audio(s)).map(String::as_str)),
                        "",
                    )
                });
            }
            if n == 0 {
                quiet(
                    ui,
                    if *i == 4 {
                        "Uses the underlying material sounds."
                    } else {
                        "The default step sound is synthesized."
                    },
                );
            }
        });
        if r.stats.soil_pages > 0 {
            quiet(
                ui,
                format!(
                    "{} active tiles   ·   {:.1} MiB",
                    r.stats.soil_pages,
                    r.stats.soil_bytes as f32 / 1048576.
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn walking_brush_places_both_feet_turns_and_erases() {
        let mut tool = TrackTools::default();
        let mut marks = vec![];
        let mut cursor = None;
        for i in 0..41 {
            tool.place(Vec2::X * (i as f32 * 0.05), &mut cursor, &mut marks, false);
        }
        assert_eq!(marks.len(), 3);
        assert_eq!(marks[0].kind, Print::Left);
        assert_eq!(marks[1].kind, Print::Right);
        assert!(marks[1].center.y > 0. && marks[2].center.y < 0.);
        assert!((marks[2].yaw - 85.2).abs() < 0.1);
        assert!(tool.guide(Vec2::ZERO, None, false).len() > 20);
        tool.place(marks[1].center, &mut cursor, &mut marks, true);
        assert_eq!(marks.len(), 2);
    }
}
