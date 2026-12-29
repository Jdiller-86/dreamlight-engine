//! Scrub live procedural movement without modifying the scene clock.
//! The timeline, viewport handles, collision and film exports all use
//! the same distance-to-time mapping as the controller.
mod controls;
mod overlay;
mod sole;
mod timeline;
use super::{theme::*, *};
use crate::{
    assets::Model,
    walker::{Course, Walker},
};
use egui::{Align2, FontId, Pos2, RichText as Rich, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as ic;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Gait,
    Rig,
    Route,
    Surface,
    Drive,
}

pub(super) struct Desk {
    probe: sole::Probe,
    pub time: f32,
    id: Id,
    page: Page,
    point: Option<usize>,
    dragging: Option<usize>,
    insert: bool,
    pub leg: usize,
    playing: bool,
    repeat: bool,
    rate: f32,
    rig: bool,
    path: bool,
    follow: bool,
    last: Option<Vec3>,
}
impl Default for Desk {
    fn default() -> Self {
        Self {
            probe: Default::default(),
            time: 0.,
            id: 0,
            page: Page::Gait,
            point: None,
            dragging: None,
            insert: false,
            leg: 0,
            playing: false,
            repeat: true,
            rate: 1.,
            rig: true,
            path: false,
            follow: false,
            last: None,
        }
    }
}

impl Editor {
    pub fn show_motion(&mut self, time: f32) -> Result<()> {
        let e = self
            .scene
            .get(self.selection.id())
            .filter(|e| e.walker.is_some())
            .or_else(|| self.scene.entities.iter().find(|e| e.walker.is_some()))
            .context("Choose an object with a walking rig")?;
        let id = e.id;
        self.select(Selection::Object(id));
        self.sequencer.scrub = false;
        self.sequencer.playing = false;
        self.open_drawer(Drawer::Motion);
        self.inspector_open = true;
        self.motion = Desk { id, time: time.max(0.), ..Default::default() };
        Ok(())
    }
    pub(super) fn in_motion(&self) -> bool {
        self.drawer == Drawer::Motion
            && self.drawer_open
            && !self.maximized
            && self.game.is_none()
            && self.scene.get(self.selection.id()).is_some_and(|e| e.walker.is_some())
    }
    pub(super) fn advance_motion(&mut self, dt: f32, r: &Renderer) {
        if !self.in_motion() {
            self.motion.playing = false;
            self.motion.last = None;
            self.motion.dragging = None;
            return;
        }
        let id = self.selection.id();
        let Some(w) = self.scene.get(id).and_then(|e| e.walker.as_ref()) else {
            return;
        };
        let m = &mut self.motion;
        if m.id != id {
            *m = Desk { id, ..Default::default() };
        }
        if m.leg >= w.legs.len() {
            m.leg = 0;
        }
        if m.point.is_some_and(|k| k >= w.route.len()) {
            m.point = None;
            m.dragging = None;
        }
        let home = self.scene.poses()[&id].model;
        let path = Course::build(home, w);
        let end = path.duration(w);
        m.time = m.time.clamp(0., end);
        if m.playing {
            m.time += dt * m.rate;
            if m.time >= end {
                if m.repeat && end > 0. {
                    m.time = m.time.rem_euclid(end);
                } else {
                    m.time = end;
                    m.playing = false;
                }
            }
        }
        if m.follow {
            let pos = w.sample(&path, r.resources.field.as_deref(), m.time).model.w_axis.truncate();
            if let Some(last) = m.last {
                self.camera.position += pos - last;
                self.orbit += pos - last;
            }
            m.last = Some(pos);
        } else {
            m.last = None;
        }
    }
    pub(super) fn motion_drawer(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let id = self.selection.id();
        let Some((e, w)) = self.scene.get(id).and_then(|e| e.walker.as_ref().map(|w| (e, w))) else {
            let mut pick = None;
            ui.horizontal_wrapped(|ui| {
                heading(ui, "Motion");
                for e in &self.scene.entities {
                    if e.walker.is_some() && flat(ui, &e.name, false).clicked() {
                        pick = Some(e.id);
                    }
                }
            });
            quiet(
                ui,
                "Select a glTF model with at least three linked joints. Add a walking rig in the Inspector to begin.",
            );
            if let Some(id) = pick {
                self.select(Selection::Object(id));
                self.motion = Desk { id, ..Default::default() };
            }
            return;
        };
        let Some(model) = e.mesh.as_ref().and_then(|m| r.resources.model(&m.source)) else {
            quiet(ui, "Waiting for the selected model");
            return;
        };
        let home = self.scene.poses()[&id].model;
        let path = Course::build(home, w);
        let end = path.duration(w);
        let m = &mut self.motion;
        let mut focus = false;
        ui.horizontal_wrapped(|ui| {
            let w_display = ui.available_width();
            if icon(ui, ic::SKIP_BACK, "First frame", false).clicked() {
                m.time = 0.;
                m.playing = false;
            }
            if icon(ui, if m.playing { ic::PAUSE } else { ic::PLAY }, "Play or pause the walk", m.playing)
                .clicked()
            {
                if m.time >= end {
                    m.time = 0.;
                }
                m.playing = !m.playing;
            }
            if icon(ui, ic::SKIP_FORWARD, "Last frame", false).clicked() {
                m.time = end;
                m.playing = false;
            }
            if icon(ui, ic::REPEAT, "Repeat preview", m.repeat).clicked() {
                m.repeat = !m.repeat;
            }
            ui.monospace(format!("{:.2} / {:.2} s", m.time, end));
            eg::ComboBox::from_id_salt("motion_speed")
                .width(62.)
                .selected_text(format!("{}×", m.rate))
                .show_ui(ui, |ui| {
                    for rate in [0.1, 0.25, 0.5, 1., 2.] {
                        ui.selectable_value(&mut m.rate, rate, format!("{rate}×"));
                    }
                });
            ui.separator();
            if flat(ui, format!("{}  Joints", ic::BONE), m.rig).clicked() {
                m.rig = !m.rig;
            }
            if flat(ui, format!("{}  Route", ic::PATH), m.path).clicked() {
                m.path = !m.path;
            }
            if flat(ui, format!("{}  Follow", ic::VIDEO_CAMERA), m.follow).clicked() {
                m.follow = !m.follow;
                if m.follow {
                    m.last = None;
                    focus = true;
                }
            }
            if w_display > 767. {
                let pose = w.sample(&path, r.resources.field.as_deref(), m.time);
                ui.separator();
                let count = pose.feet.iter().filter(|a| a.planted).count();
                ui.label(Rich::new(format!("{count} / {} planted", w.legs.len())).color(MINT));
                if w_display > 980. {
                    quiet(ui, format!("{:.2} m of {:.2} m", pose.distance, path.length));
                }
                if let Ok(solution) = w.solve(model, e.animation.as_ref(), m.time, &pose) {
                    let miss = solution.legs.iter().map(|l| l.error).fold(0., f32::max) * 1000.;
                    ui.label(Rich::new(format!("{miss:.2} mm error")).color(if miss > 1. {
                        ALERT
                    } else {
                        SUB
                    }))
                    .on_hover_text("Largest distance from a foot joint to its requested landing at this time");
                }
            }
        });
        if let Err(error) = w.validate(e).and_then(|_| w.bind(model).map(|_| ())) {
            ui.colored_label(ALERT, error.to_string());
        } else if w.legs.is_empty() {
            if ui.button("Bind feet").clicked() {
                m.page = Page::Rig;
                self.inspector_open = true;
            }
        } else if end <= 0. {
            if ui.button("Lay out a path").clicked() {
                m.page = Page::Route;
                m.path = true;
                m.insert = true;
                self.inspector_open = true;
            }
        } else {
            m.timeline(ui, w, &path);
        }
        if focus {
            self.focus(r);
        }
    }
}
