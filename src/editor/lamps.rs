//! Direct light metering, placement and photometric design.
use super::{theme::*, *};
use crate::photometry::{Profile, Shape};
use eg::{RichText, ScrollArea, Ui, vec2};
use egui_phosphor::regular as ic;
use glam::{Mat4, Quat};
mod plots;
pub(super) use plots::thumbnail;

pub(super) struct Desk {
    pub solo: bool,
    pub aim: bool,
    pub guides: bool,
    pub time: f32,
    pub animate: bool,
    plane: f32,
    width: f32,
    pub design: Option<(Id, Shape)>,
    field: plots::Field,
}
impl Default for Desk {
    fn default() -> Self {
        Self {
            solo: false,
            aim: false,
            guides: false,
            time: 0.,
            animate: false,
            plane: 2.,
            width: 3.5,
            design: None,
            field: Default::default(),
        }
    }
}

pub(super) fn inspector(ui: &mut Ui, l: &mut Light, assets: &[String], r: &Renderer) -> bool {
    combo(ui, "Type", &mut l.kind, LightKind::ALL);
    rgb(ui, "Color", &mut l.color);
    value(ui, "Peak cd", &mut l.intensity, 0.0..=1e12, 0.25);
    value(ui, "Range", &mut l.range, 0.01..=5000., 0.05);
    if l.kind == LightKind::Spot {
        slider(ui, "Angle", &mut l.angle, 1.0..=175.);
    }
    inspector::file(
        ui,
        "Beam",
        &mut l.profile,
        assets.iter().filter(|k| project::ext(k) == "ies").map(String::as_str),
        "Uniform",
    );
    if let Some(data) = r.resources.profile(&l.profile) {
        ui.horizontal(|ui| {
            quiet(ui, format!("{:.1} cd    ·    {:.1} lm", data.peak, data.lumens));
            if flat(ui, "Use peak", false)
                .on_hover_text("Restore the peak candela value in the IES file")
                .clicked()
            {
                l.intensity = data.peak;
            }
        });
    }
    slider(ui, "Flicker", &mut l.flicker, 0.0..=1.);
    ui.checkbox(&mut l.cast_shadows, "Cast shadows").on_hover_text(if l.kind == LightKind::Spot {
        "Uses one perspective view"
    } else {
        "Uses all six faces of a cube"
    });
    flat(ui, "Inspect beam", false).clicked()
}

fn aim(e: &mut Entity, parent: Mat4, target: Vec3) -> Result<()> {
    let inv = parent.inverse();
    ensure!(inv.is_finite(), "The lamp parent has a collapsed scale");
    let to = inv.transform_point3(target) - e.transform.position;
    let forward = Vec3::NEG_Z * e.transform.scale.z.signum();
    let dir = to.try_normalize().context("Choose a point away from the lamp")?;
    ensure!(forward.length_squared() > 0., "The lamp has a collapsed scale");
    let base = e.transform.quat();
    let q = Quat::from_rotation_arc(base * forward, dir);
    e.transform.set_quat((q * base).normalize());
    Ok(())
}

fn lamp_list(
    ui: &mut Ui,
    scene: &Scene,
    id: Id,
    stats: &crate::render::RenderStats,
    list_width: f32,
    height: f32,
) -> (bool, Option<Id>) {
    let mut add = false;
    let mut selection = None;
    ui.set_width(list_width);
    ui.horizontal(|ui| {
        heading(ui, "Lamps");
        quiet(ui, format!("{}/12 views", stats.local_faces)).on_hover_text(format!(
            "{} shadow views reused\n{} triangles in local shadows\n{} over budget\n{} lights in view · {} KiB index",
            stats.reused_faces,
            stats.local_triangles,
            stats.unshadowed_lamps,
            stats.lights,
            stats.light_index_bytes.div_ceil(1024)
        ));
        right(ui, |ui| {
            add = icon(ui, ic::PLUS, "Add a spot light", false).clicked();
        });
    });
    let by_id: HashMap<_, _> = stats.light_usage.iter().map(|row| (row.id, row)).collect();
    let rows: Vec<_> = scene.entities.iter().filter_map(|e| Some((e, e.light.as_ref()?))).collect();
    let mut area = ScrollArea::vertical().id_salt("Lamps").max_height(height - 32.);
    let key = ui.scope_id().with("Revealed lamp");
    let changed = ui.data_mut(|data| {
        let changed = data.get_temp::<Id>(key) != Some(id);
        data.insert_temp(key, id);
        changed
    });
    if changed
        && rows.len() > 12
        && let Some(i) = rows.iter().position(|(e, _)| e.id == id)
    {
        area = area.vertical_scroll_offset(
            ((22. + ui.spacing().item_spacing.y) * i as f32 - (height - 64.) * 0.5).max(0.),
        );
    }
    area.show_rows(ui, 22., rows.len(), |ui, range| {
        for &(obj, l) in &rows[range] {
            let (suffix, col) = match by_id.get(&obj.id) {
                None => ("—", SUB),
                Some(u) if u.over_budget => ("Limit", ALERT),
                Some(u) if u.faces == 1 => ("1", MINT),
                Some(u) if u.faces == 6 => ("6", MINT),
                _ => ("Off", SUB),
            };
            let tint = (l.color.max(Vec3::ZERO).powf(1. / 2.2) * 255.).to_array().map(|v| v as u8);
            ui.push_id(obj.id, |ui| {
                ui.horizontal(|ui| {
                    let (bullet, _) = ui.allocate_exact_size(vec2(10., 20.), eg::Sense::hover());
                    ui.painter().circle_filled(
                        bullet.center(),
                        4.,
                        eg::Color32::from_rgb(tint[0], tint[1], tint[2]),
                    );
                    let text = if obj.id == id { WARM } else { TEXT };
                    let width = (list_width - 67.).max(40.);
                    if ui
                        .add_sized(
                            [width, 22.],
                            eg::Button::selectable(
                                id == obj.id,
                                RichText::new(&obj.name).size(12.5).color(text),
                            )
                            .truncate(),
                        )
                        .on_hover_text(format!(
                            "{}   #{}\n{:?}   ·   {:.2} cd",
                            obj.name, obj.id, l.kind, l.intensity
                        ))
                        .clicked()
                    {
                        selection = Some(obj.id);
                    }
                    ui.label(RichText::new(suffix).size(11.).monospace().color(col)).on_hover_text(
                        "Shadow views used by this light. A dash means the light is outside this render.",
                    );
                });
            });
        }
    });
    (add, selection)
}
impl Desk {
    fn design(&mut self, ui: &mut Ui, id: Id, lamp: &Light, mut shape: Shape) -> Option<(Shape, f32)> {
        let mut save = None;
        ui.horizontal(|ui| {
            heading(ui, "Shape a beam");
            right(ui, |ui| {
                if flat(ui, "Cancel", false).clicked() {
                    self.design = None;
                }
            });
        });
        ui.spacing_mut().item_spacing.y = 2.;
        slider(ui, "Width °", &mut shape.width, 5.0..=150.);
        slider(ui, "Height °", &mut shape.height, 5.0..=150.);
        slider(ui, "Tilt °", &mut shape.tilt, -55.0..=55.);
        slider(ui, "Edge", &mut shape.edge, 1.0..=8.);
        slider(ui, "Split °", &mut shape.split, 0.0..=50.);
        if self.design.is_some() {
            self.design = Some((id, shape));
        }
        if primary(ui, "Save and apply IES", WARM)
            .on_hover_text("Create a reusable beam in the project library. The viewport updates after saving.")
            .clicked()
        {
            save = Some((shape, lamp.intensity.clamp(0.001, 1e9)));
        }
        save
    }
    fn controls(
        &mut self,
        ui: &mut Ui,
        id: Id,
        beam: &plots::Beam,
        stats: &crate::render::RenderStats,
        view_mode: &mut ViewMode,
        rig: bool,
    ) {
        let data = beam.data;
        let lamp = beam.lamp;
        ui.horizontal(|ui| {
            heading(ui, "Inspection");
            right(ui, |ui| {
                if flat(ui, "Design", false).clicked() {
                    self.design = Some((id, data.and_then(|p| p.design).unwrap_or_default()));
                }
            });
        });
        ui.horizontal(|ui| {
            for (view, text, tip) in [
                (ViewMode::Lit, "Lit", "Show the full image"),
                (
                    ViewMode::Illuminance,
                    "Lux",
                    "Direct illuminance from local lights, using the scale under the target",
                ),
                (
                    ViewMode::LocalShadows,
                    "Shadows",
                    "Red is blocked, blue is lit and gray lies outside the beam",
                ),
                (ViewMode::LightDensity,"Density","Lights tested per pixel. Blue 1, green 8, gold 32, red 128+. Shift-click for the exact count."),
            ] {
                if flat(ui, text, *view_mode == view).on_hover_text(tip).clicked() {
                    *view_mode = view;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.solo, "Solo")
                .on_hover_text("Temporarily isolate this lamp among local lights");
            ui.checkbox(&mut self.guides, "Guides");
            if flat(ui, "Aim", self.aim).on_hover_text("Click a surface in the viewport to aim at it").clicked()
            {
                self.aim = !self.aim;
            }
        });
        if let Some(u) = stats.light_usage.iter().find(|u| u.id == id) {
            if u.over_budget {
                ui.colored_label(ALERT, "No free shadow views");
            } else if u.faces > 0 {
                quiet(
                    ui,
                    format!(
                        "{} × {} px   ·   {}",
                        u.side,
                        u.side,
                        if u.faces == 1 { "1 view" } else { "6 views" }
                    ),
                );
            } else {
                quiet(ui, "Shadows off");
            }
        } else {
            quiet(ui, "Outside the current view");
        }
        if let Some(web) = data {
            quiet(ui,format!("{:?}   ·   {:.2} lm",web.symmetry,web.lumens*f64::from(lamp.intensity/web.peak)))
                                .on_hover_text("Integrated white output of this profile at the chosen peak. Cone clipping, range, tint and flicker are excluded.");
        }
        if rig {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.animate, "Preview rig");
                if ui
                    .add(eg::DragValue::new(&mut self.time).range(0.0..=600.).speed(0.015).suffix(" s"))
                    .changed()
                {
                    self.animate = true;
                }
            });
        }
    }
}
impl Editor {
    pub fn show_lamps(&mut self, time: f32) {
        self.open_drawer(Drawer::Lamps);
        self.lamps.time = time.max(0.);
        self.lamps.animate = time > 0.;
        if self.scene.get(self.selection.id()).is_none_or(|e| e.light.is_none())
            && let Some(id) = self.scene.entities.iter().find(|e| e.light.is_some()).map(|e| e.id)
        {
            self.select(Selection::Object(id));
        }
    }
    pub(super) fn lamp_active(&self) -> bool {
        self.drawer_open
            && self.drawer == Drawer::Lamps
            && !self.maximized
            && self.game.is_none()
            && self.scene.get(self.selection.id()).is_some_and(|e| e.light.is_some())
    }
    pub(super) fn lamp_poses(&self, r: &Renderer) -> HashMap<Id, Pose> {
        self.scene.poses_with(|e, model| {
            let Some(walk) = &e.walker else { return model };
            let time = if self.lamps.animate { walk.preview_time(self.lamps.time) } else { walk.offset };
            walk.evaluate(model, r.resources.field.as_deref(), time).model
        })
    }
    pub(super) fn aim_lamp(&mut self, r: &Renderer, uv: Vec2) -> Result<()> {
        let target = r.inspect(uv)?.world.context("Aim at a visible surface")?;
        let poses = self.lamp_poses(r);
        let Some(obj) = self.scene.get_mut(self.selection.id()) else { return Ok(()) };
        let parent = poses.get(&obj.parent).context("Missing light parent")?.model;
        aim(obj, parent, target)?;
        self.lamps.plane = poses[&obj.id].position().distance(target).clamp(0.05, 500.);
        self.lamps.aim = false;
        Ok(())
    }
    pub(super) fn assign_profile(&mut self, key: &str, r: &Renderer) -> Result<()> {
        let data = Profile::load(&resolve(self.root(), key)?)?;
        let existing = self.scene.get(self.selection.id()).is_some_and(|e| e.light.is_some());
        let id = if existing { self.selection.id() } else { self.create("point light", r)? };
        let obj = self.scene.get_mut(id).unwrap();
        let light = obj.light.as_mut().unwrap();
        light.profile = key.into();
        if !existing {
            obj.name = inspector::stem(key);
            light.intensity = data.peak;
            obj.transform.rotation.x = -75.;
        }
        self.lamps.design = None;
        self.open_drawer(Drawer::Lamps);
        self.inspector_open = true;
        Ok(())
    }
    pub(super) fn lamps_panel(&mut self, ui: &mut Ui, r: &Renderer) {
        let mut selection = None;
        let mut save = None;
        let id = self.selection.id();
        let height = (ui.available_height() - 11.).max(194.);
        let total = ui.available_width().max(1020.);
        let list_width = (total * 0.193).clamp(194., 302.);
        let polar_width = (total * 0.224).clamp(198., 341.);
        let controls = (total * 0.23).clamp(243., 336.);
        let field_width = total - list_width - polar_width - controls - 82.;
        let state = &mut self.lamps;
        let item = self.scene.get(id).filter(|e| e.light.is_some());
        let stats = &r.stats;
        let mut add = false;
        ScrollArea::both().id_salt("Lamp bench").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                ui.vertical(|ui| {
                    (add, selection) = lamp_list(ui, &self.scene, id, stats, list_width, height);
                });
                ui.separator();
                let Some(entity) = item else {
                    quiet(ui, "Select a lamp to inspect its beam or add a spot light.");
                    return;
                };
                let lamp = entity.light.as_ref().unwrap();
                let data = r.resources.profile(&lamp.profile);
                let design = state.design.filter(|(i, _)| *i == id).map(|(_, v)| v);
                let beam = plots::Beam { lamp, data, shape: design };
                ui.vertical(|ui| {
                    ui.set_width(polar_width);
                    beam.polar(ui, polar_width, height - 38.);
                    quiet(
                        ui,
                        if design.is_some() {
                            "Design preview".into()
                        } else if lamp.profile.is_empty() {
                            format!("{:?} light", lamp.kind)
                        } else {
                            inspector::stem(&lamp.profile)
                        },
                    );
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(field_width);
                    beam.plot(
                        ui,
                        &mut state.field,
                        &mut state.plane,
                        &mut state.width,
                        vec2(field_width, height - 57.),
                    );
                    plots::legend(ui, field_width);
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(controls);
                    if let Some(shape) = design {
                        save = state.design(ui, id, lamp, shape);
                    } else {
                        let rig = self.scene.entities.iter().any(|e| e.walker.is_some());
                        state.controls(ui, id, &beam, stats, &mut self.options.view, rig);
                    }
                });
            });
        });
        if let Some(id) = selection {
            self.select(Selection::Object(id));
            self.inspector_open = true;
        }
        if add && let Err(e) = self.create("spot light", r) {
            self.error(e);
        }
        if let Some((shape, peak)) = save {
            let result = shape.save(self.root(), peak).and_then(|key| self.assign_profile(&key, r));
            match result {
                Ok(()) => {
                    if let Ok(files) = project::scan(self.root()) {
                        self.assets = files;
                    }
                    self.log("Saved beam to assets/library".to_owned());
                }
                Err(e) => self.error(e),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aiming_accounts_for_scaled_parent_and_keeps_mount() -> Result<()> {
        let parent = Mat4::from_scale_rotation_translation(
            Vec3::new(2., 0.5, 1.3),
            Quat::from_rotation_y(1.1),
            Vec3::new(7., 2., 1.),
        );
        let origin = Vec3::new(0., 1.5, 0.2);
        let mut entity = Entity::new(1, "Mounted spot", origin);
        let target = Vec3::new(-2., 0.2, 2.1);
        aim(&mut entity, parent, target)?;
        let world = parent * entity.transform.matrix();
        assert_eq!(entity.transform.position, origin);
        let direction = world.transform_vector3(Vec3::NEG_Z).normalize();
        assert!(direction.dot((target - world.transform_point3(Vec3::ZERO)).normalize()) > 0.99999);
        Ok(())
    }
}
