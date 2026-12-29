//! Edit the real recipe, then preview fracture or a single isolated impact.
//! Temporary bodies, cut meshes and test lights never enter undo history.
use super::{theme::*, *};
use crate::{
    fracture::{self, Assembly, stage::Stage},
    physics::STEP,
    runtime::Input,
};
use egui::{Align2, Response, RichText as Rich, ScrollArea, Ui, Vec2 as V};
use egui_phosphor::regular as ic;
use std::time::Instant;

struct Ready {
    object: Entity,
    assembly: Assembly,
    stage: Stage,
    separated: Scene,
    gap: f32,
    ms: f32,
}
pub(super) struct Bench {
    ready: Option<Ready>,
    error: Option<(Entity, String)>,
    running: Option<Box<Game>>,
    intact: bool,
    paused: bool,
    hit: bool,
    step: bool,
    speed: f32,
    gap: f32,
    yaw: f32,
    tilt: f32,
    distance: f32,
    camera: Camera,
}
impl Default for Bench {
    fn default() -> Self {
        Self {
            ready: None,
            error: None,
            running: None,
            paused: false,
            hit: false,
            step: false,
            speed: 0.32,
            intact: false,
            gap: 0.43,
            yaw: 26.,
            tilt: 22.,
            distance: 3.35,
            camera: Default::default(),
        }
    }
}
impl Bench {
    pub(super) fn world(&self) -> Option<(&Scene, &Camera, f32)> {
        let ready = self.ready.as_ref()?;
        if let Some(sim) = &self.running {
            return Some((&sim.scene, &self.camera, sim.time));
        }
        Some((if self.intact { &ready.stage.world } else { &ready.separated }, &self.camera, 0.))
    }
    pub(super) fn close(&mut self, r: &mut Renderer) {
        if self.ready.take().is_some() {
            r.effects.clear();
            r.invalidate_shadows();
        }
        self.running = None;
        self.error = None;
        self.step = false;
        self.hit = false;
    }
    fn prepare(&mut self, item: &Entity, sky: &str, r: &mut Renderer) -> Result<()> {
        let settings = item.breakable.as_ref().context("Add a Breakable component to cut this object")?;
        let mesh = item.mesh.as_ref().context("A breakable needs a rigid mesh")?;
        let model = r.resources.model(&mesh.source).context("Load the selected mesh first")?;
        let start = Instant::now();
        let assembly = fracture::cut(model, mesh.part, settings)?;
        let ms = start.elapsed().as_secs_f32() * 1000.;
        let stage = Stage::new(item, assembly.bounds, sky);
        let separated = stage.separate(&assembly, self.gap)?;
        self.ready = Some(Ready { object: item.clone(), assembly, stage, separated, gap: self.gap, ms });
        self.error = None;
        self.running = None;
        r.effects.clear();
        Ok(())
    }
    fn advance(&mut self, r: &mut Renderer, root: &Path, dt: f32, aspect: f32) -> Result<()> {
        let Some(ready) = &mut self.ready else { return Ok(()) };
        if self.gap != ready.gap {
            ready.separated = ready.stage.separate(&ready.assembly, self.gap)?;
            ready.gap = self.gap;
        }
        self.camera = ready.stage.camera(self.yaw, self.tilt, self.distance, aspect);
        if std::mem::take(&mut self.hit) {
            let mut sim = ready.stage.impact(root, Some(&r.resources), &self.camera, 0.)?;
            r.effects.clear();
            for v in sim.bursts.drain(..) {
                r.effects.burst(&v.emitter, v.position, v.count);
            }
            self.running = Some(Box::new(sim));
            self.intact = false;
            self.paused = false;
        }
        if let Some(sim) = &mut self.running {
            if std::mem::take(&mut self.step) {
                sim.advance(STEP, Input::default());
                self.paused = true;
            } else if !self.paused {
                sim.advance(dt.min(0.075) * self.speed, Input::default());
                self.paused = sim.time >= 30.;
            }
        }
        Ok(())
    }
    pub(super) fn tools(&mut self, ui: &mut Ui, r: &mut Renderer) {
        ui.horizontal_centered(|ui| {
            if flat(ui, "Intact", self.intact && self.running.is_none()).clicked() {
                self.running = None;
                self.intact = true;
                r.effects.clear();
            }
            if flat(ui, "Separate", !self.intact && self.running.is_none()).clicked() {
                self.running = None;
                self.intact = false;
                r.effects.clear();
            }
            if primary(ui, format!("{}  Impact", ic::LIGHTNING), WARM)
                .on_hover_text("Apply a hit along the viewing direction and simulate the pieces")
                .clicked()
            {
                self.hit = true;
            }
            if let Some(sim) = &self.running {
                if icon(ui, if self.paused { ic::PLAY } else { ic::PAUSE }, "Pause or run", self.paused)
                    .clicked()
                {
                    self.paused = !self.paused;
                }
                if icon(ui, ic::SKIP_FORWARD, "Advance one physics tick", false).clicked() {
                    self.step = true;
                }
                quiet(ui, format!("{:.2} s", sim.time));
            }
            if ui.available_width() > 170. {
                right(ui, |ui| {
                    if flat(ui, "Reset view", false).clicked() {
                        self.tilt = 22.;
                        self.yaw = 26.;
                        self.distance = 3.35;
                    }
                });
            }
        });
    }
    pub(super) fn orbit(&mut self, ui: &Ui, response: &Response) {
        if response.dragged() {
            let delta = ui.input(|i| i.pointer.delta());
            self.yaw -= delta.x * 0.46;
            self.tilt = (self.tilt + delta.y * 0.37).clamp(0.2, 88.);
        }
        if response.hovered() {
            self.distance =
                (self.distance * (-0.0025 * ui.input(|i| i.smooth_scroll_delta.y)).exp()).clamp(0.55, 23.);
        }
        let painter = ui.painter_at(response.rect);
        let at = response.rect.left_bottom() + V::new(13., -11.);
        let text = if let Some(sim) = &self.running {
            format!("{} bodies    ·    {} ticks", sim.scene.entities.len().saturating_sub(3), sim.ticks)
        } else {
            "Drag to orbit    ·    Scroll to zoom".into()
        };
        let font = eg::FontId::proportional(12.);
        let galley = painter.layout_no_wrap(text, font, eg::Color32::WHITE);
        let rect = Align2::LEFT_BOTTOM.anchor_size(at, galley.size() + V::new(18., 12.));
        painter.rect_filled(rect, 5., eg::Color32::from_black_alpha(158));
        painter.galley(rect.min + V::new(9., 6.), galley, TEXT);
    }
}
impl Editor {
    pub(super) fn fracture_active(&self) -> bool {
        self.drawer == Drawer::Fracture && self.drawer_open && self.game.is_none() && self.bench.ready.is_some()
    }
    pub(super) fn tick_fracture(&mut self, ui: &Ui, r: &mut Renderer, dt: f32) {
        if self.drawer != Drawer::Fracture || !self.drawer_open || self.game.is_some() {
            self.bench.close(r);
            return;
        }
        let Some(e) = self.scene.get(self.selection.id()).filter(|e| {
            e.mesh.is_some()
                && e.scatter.is_none()
                && e.breakable
                    .as_ref()
                    .is_some_and(|b| b.fragments > 0 && b.fracture.pattern == BreakPattern::Cells)
        }) else {
            self.bench.close(r);
            return;
        };
        // Let the main world synchronize a newly selected source before
        // attempting another preview. The test scene only draws its subject.
        if r.resources.model(&e.mesh.as_ref().unwrap().source).is_none() {
            self.bench.close(r);
            return;
        }
        if self
            .bench
            .ready
            .as_ref()
            .is_none_or(|b| b.object != *e || b.stage.world.environment.sky != self.scene.environment.sky)
            && self.bench.error.as_ref().is_none_or(|(from, _)| from != e)
            && (!ui.input(|i| i.pointer.primary_down()) || self.bench.ready.is_none())
            && let Err(err) = self.bench.prepare(e, &self.scene.environment.sky, r)
        {
            self.bench.close(r);
            self.bench.error = Some((e.clone(), format!("{err:#}")));
        }
        let aspect =
            if self.viewport.is_positive() { self.viewport.aspect_ratio().clamp(0.25, 6.) } else { 1.6 };
        if let Err(err) = self.bench.advance(r, root_of(&self.path), dt, aspect) {
            self.error(err);
        }
    }
    pub(super) fn fracture_drawer(&mut self, ui: &mut Ui) {
        let mut id = self.selection.id();
        let names: Vec<_> = self
            .scene
            .entities
            .iter()
            .filter(|e| e.mesh.is_some() && e.scatter.is_none() && e.breakable.is_some())
            .map(|e| (e.id, format!("{}   #{}", e.name, e.id)))
            .collect();
        if id == 0
            && let Some((first, _)) = names.first()
        {
            id = *first;
        }
        ui.horizontal_wrapped(|ui|{
            eg::ComboBox::from_id_salt("breakable-picker").width(211.)
                .selected_text(names.iter().find(|e|e.0==id).map_or("Choose breakable",|(_,name)|name.as_str())).show_ui(ui,|ui|{
                    for (key,n) in names{ui.selectable_value(&mut id,key,n);}
                });
            if id!=self.selection.id(){self.select(Selection::Object(id));}
            if let Some(info)=&self.bench.ready{
                let stats=&info.assembly.stats;
                ui.label(Rich::new(format!("{} pieces",stats.pieces)).strong().color(MINT));
                quiet(ui,format!("{} outer    +    {} inner triangles     ·     {:.2} m² cut     ·     {:.1} ms",stats.exterior_triangles,stats.interior_triangles,stats.cut_area,info.ms));
                if stats.open_sections!=0{ui.colored_label(WARM,format!("{} open sections",stats.open_sections)).on_hover_text("This source has open edges or overlapping cross sections. Inspect each cut before shipping.");}
            }
        });
        if let Some((_, error)) = &self.bench.error {
            ui.colored_label(ALERT, error);
        }
        let Some(e) = self.scene.get_mut(id).filter(|e| e.mesh.is_some() && e.scatter.is_none()) else {
            quiet(ui, "Choose a rigid mesh in the hierarchy to create a breakable object.");
            return;
        };
        if e.breakable.is_none() {
            if ui.add_enabled(!e.locked, eg::Button::new("Add breakable")).clicked() {
                e.breakable = Some(Default::default());
            }
            quiet(ui, "Add a rigid body in the Inspector to receive impacts in a game.");
            return;
        }
        let b = e.breakable.as_mut().unwrap();
        let columns = if ui.available_width() > 1030. {
            4
        } else if ui.available_width() > 730. {
            3
        } else {
            2
        };
        let bench = &mut self.bench;
        ScrollArea::vertical().id_salt("break-settings").show(ui, |ui| {
            ui.columns(columns, |cols| {
                cols[0].add_enabled_ui(!e.locked, |ui| {
                    combo(ui, "Pattern", &mut b.fracture.pattern, BreakPattern::ALL);
                    inspector::uint(ui, "Pieces", &mut b.fragments, 96);
                    inspector::uint(ui, "Seed", &mut b.fracture.seed, u32::MAX);
                    vector(ui, "Stretch", &mut b.fracture.stretch, 0.03);
                    b.fracture.stretch = b.fracture.stretch.clamp(Vec3::splat(0.1), Vec3::splat(10.));
                });
                cols[1].add_enabled_ui(!e.locked, |ui| {
                    let c = &mut b.fracture;
                    let previous = c.core;
                    combo(ui, "Cut finish", &mut c.core, Core::ALL);
                    if c.core != previous {
                        (c.tint, c.roughness, c.metal) = match c.core {
                            Core::Stone => (Vec3::new(0.30, 0.20, 0.12), 0.84, 0.),
                            Core::Wood => (Vec3::new(0.49, 0.28, 0.118), 0.72, 0.),
                            Core::Alloy => (Vec3::new(0.235, 0.246, 0.253), 0.41, 0.83),
                            Core::Foam => (Vec3::new(0.058, 0.064, 0.069), 0.98, 0.),
                        };
                    }
                    rgb(ui, "Core color", &mut c.tint);
                    slider(ui, "Roughness", &mut c.roughness, 0.0..=1.);
                    slider(ui, "Metallic", &mut c.metal, 0.0..=1.);
                });
                let dynamics = if columns == 4 { 2 } else { 0 };
                cols[dynamics].add_enabled_ui(!e.locked, |ui| {
                    value(ui, "Health", &mut b.health, 0.1..=100000., 1.);
                    value(ui, "Impulse", &mut b.impulse, 0.0..=500., 0.05);
                    value(ui, "Lifetime (s)", &mut b.lifetime, 0.05..=600., 0.05);
                    value(ui, "Blast (m)", &mut b.blast_radius, 0.0..=300., 0.05);
                });
                let ui = &mut cols[columns - 1];
                if b.fracture.pattern == BreakPattern::Chips || b.fragments == 0 {
                    quiet(ui, "Choose Cells and at least one piece for the isolated preview.");
                    return;
                }
                let gap = bench.gap;
                slider(ui, "Separation", &mut bench.gap, 0.0..=1.4);
                if bench.gap != gap {
                    bench.intact = false;
                    bench.running = None;
                }
                slider(ui, "Play speed", &mut bench.speed, 0.05..=1.0);
                if e.body.is_none() {
                    ui.colored_label(WARM, "Add a body for gameplay hits.");
                }
                quiet(ui, "The simulation stays on the test stand. Save the scene to keep this recipe.");
            });
        });
    }
}
