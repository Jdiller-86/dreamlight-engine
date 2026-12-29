//! A shared density inspector and the biome stack in the tools drawer.
use super::{
    inspector::{pair, stem, uint},
    theme::*,
    *,
};
use egui::{self as eg, RichText as Rich, ScrollArea, Sense, Ui, vec2};
use egui_phosphor::regular as ic;

#[derive(Default)]
pub(super) struct LayerTools {
    pub selected: Id,
    pub overlay: bool,
    pub hide: bool,
    pub path: bool,
    pub tab: u8,
    reveal: bool,
    map: Option<(eg::TextureHandle, Id, u64, bool)>,
}
pub(super) fn choose(ui: &mut Ui, label: &str, id: &mut Id, items: &[(Id, String)], none: &str) {
    let name = items.iter().find(|(k, _)| k == id).map_or(none, |(_, s)| s.as_str());
    row(ui, label, |ui| {
        eg::ComboBox::from_id_salt("mask").width(ui.available_width()).selected_text(name).truncate().show_ui(
            ui,
            |ui| {
                ui.selectable_value(id, 0, none);
                for (k, n) in items {
                    ui.push_id(*k, |ui| ui.selectable_value(id, *k, n));
                }
            },
        );
    });
}
fn mat(ui: &mut Ui, label: &str, slot: &mut Option<u32>, names: &[String], empty: &str) {
    let name = slot.and_then(|v| names.get(v as usize)).map_or(empty, String::as_str);
    row(ui, label, |ui| {
        eg::ComboBox::from_id_salt("terrain_map")
            .width(ui.available_width())
            .selected_text(name)
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(slot, None, empty);
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(slot, Some(i as u32), n);
                }
            });
    });
}
fn span(ui: &mut Ui, label: &str, v: &mut Vec2, lo: f32, hi: f32) {
    pair(ui, label, v, lo, hi);
    v.y = v.y.max(v.x);
}
fn next(t: &Terrain) -> Id {
    (1..).find(|id| !t.biomes.iter().any(|b| b.id == *id)).unwrap()
}
fn add(t: &mut Terrain, domain: Domain) -> Id {
    let id = next(t);
    let mut b = Biome {
        id,
        domain,
        seed: crate::terrain::hash(id),
        name: match domain {
            Domain::Runoff => format!("Runoff {id}"),
            Domain::Scour => format!("Scour {id}"),
            Domain::Deposits => format!("Deposits {id}"),
            Domain::Terrain => format!("Habitat {id}"),
            Domain::Painted => format!("Paint {id}"),
            Domain::Corridor => format!("Path {id}"),
            Domain::Trail => format!("Verge {id}"),
            Domain::Anchors => format!("Footprint {id}"),
            Domain::Canopy => format!("Canopy {id}"),
            Domain::Image => format!("Image mask {id}"),
            Domain::WaterDepth => format!("Standing water {id}"),
        },
        ..Default::default()
    };
    if domain == Domain::Terrain {
        b.noise = 1.;
    }
    if domain == Domain::Runoff {
        b.wetness = 0.36;
        b.height = -0.046;
        b.tint = Vec3::new(0.83, 0.78, 0.72);
    }
    if domain == Domain::Corridor {
        b.band.y = 0.83;
        b.feather = 0.48;
        b.material = Some(1);
        b.clear = 1.;
        b.height = -0.054;
    }
    t.biomes.push(b);
    id
}

impl Editor {
    pub fn show_biomes(&mut self, id: Id) {
        if id != 0 {
            self.layers.selected = id;
            self.layers.reveal = true;
        }
        self.select(Selection::Biomes);
        self.inspector_open = true;
        self.open_drawer(Drawer::Biomes);
    }
    pub fn preview_erosion(&mut self, id: Id, solo: bool) -> Result<()> {
        ensure!(
            self.scene
                .terrain
                .as_ref()
                .is_some_and(|t| t.biomes.iter().any(|b| b.id == id && b.relief == Relief::Erode)),
            "Expected an erosion layer"
        );
        self.show_biomes(id);
        self.layers.overlay = false;
        self.layers.tab = 1;
        self.layers.hide = solo;
        self.options.view = ViewMode::Sediment;
        Ok(())
    }
    pub fn preview_pool(&mut self, id: Id, solo: bool) -> Result<()> {
        ensure!(
            self.scene
                .terrain
                .as_ref()
                .is_some_and(|t| t.biomes.iter().any(|b| b.id == id && b.relief == Relief::Pool)),
            "Expected a pool layer"
        );
        self.show_biomes(id);
        self.layers.overlay = false;
        self.layers.tab = 1;
        self.layers.hide = solo;
        self.options.view = ViewMode::WaterDepth;
        Ok(())
    }
    pub fn preview_biome(&mut self, id: Id, solo: bool) {
        self.show_biomes(id);
        self.layers.overlay = true;
        self.layers.hide = solo;
    }
    fn current_biome(&mut self) -> Option<usize> {
        let t = self.scene.terrain.as_ref()?;
        let index = t.biomes.iter().position(|b| b.id == self.layers.selected).unwrap_or(0);
        self.layers.selected = t.biomes.get(index)?.id;
        Some(index)
    }
    pub(super) fn biome_panel(&mut self, ui: &mut Ui, r: &Renderer) {
        ui.horizontal(|ui| {
            ui.label(Rich::new(ic::LEAF).color(MINT).size(20.));
            heading(ui, "Biomes");
            right(ui, |ui| {
                if icon(
                    ui,
                    ic::STACK,
                    "Open the layer stack",
                    self.drawer_open && self.drawer == Drawer::Biomes,
                )
                .clicked()
                {
                    self.open_drawer(Drawer::Biomes);
                }
            });
        });
        if self.scene.terrain.is_none() {
            if primary(ui, "Create terrain", MINT).clicked() {
                self.scene.terrain = Some(Terrain::default());
            }
            return;
        }
        let Some(index) = self.current_biome() else {
            quiet(ui, "Link terrain materials, relief and vegetation with a shared mask.");
            for (name, d) in [
                ("Paint a region", Domain::Painted),
                ("Generate a habitat", Domain::Terrain),
                ("Draw a path", Domain::Corridor),
                ("Use object footprints", Domain::Anchors),
                ("Project a canopy", Domain::Canopy),
                ("Load an image mask", Domain::Image),
            ] {
                if ui.button(name).clicked() {
                    self.layers.selected = add(self.scene.terrain.as_mut().unwrap(), d);
                    self.layers.path = d == Domain::Corridor;
                    self.layers.overlay = true;
                }
            }
            return;
        };
        let mut project = None;
        let active = &self.scene.terrain.as_ref().unwrap().biomes[index];
        let current = self.layers.tab == 0
            && active.domain == Domain::Canopy
            && !active.cover.image.is_empty()
            && crate::canopy::signature(&self.scene, active.id).is_ok_and(|s| s == active.cover.signature);
        let t = self.scene.terrain.as_mut().unwrap();
        let names: Vec<_> = t.layers.iter().enumerate().map(|(i, k)| format!("{i}   {}", stem(k))).collect();
        let masks: Vec<_> = t.biomes[..index].iter().map(|b| (b.id, b.name.clone())).collect();
        let b = &mut t.biomes[index];
        ui.add_sized(
            [ui.available_width(), 26.],
            eg::TextEdit::singleline(&mut b.name).font(eg::FontId::proportional(15.)),
        );
        ui.horizontal(|ui| {
            ui.checkbox(&mut b.enabled, "Enabled");
            ui.checkbox(&mut self.layers.overlay, "Mask")
                .on_hover_text("Show density on terrain, from navy to gold");
            ui.checkbox(&mut self.layers.hide, "Bare ground").on_hover_text("Hide all scatter in this view");
        });
        slider(ui, "Opacity", &mut b.opacity, 0.0..=1.);
        ui.horizontal(|ui| {
            for (tab, name) in [(0, "Rules"), (1, "Surface"), (2, "Paint")] {
                if flat(ui, name, self.layers.tab == tab).clicked() {
                    self.layers.tab = tab;
                    self.layers.path = false;
                }
            }
        });
        let mut report = None;
        match self.layers.tab {
            0 => {
                section(ui, ic::SHAPES, "Source", true, |ui| {
                    let old = b.domain;
                    combo(ui, "Region", &mut b.domain, Domain::ALL);
                    if old != b.domain && matches!(b.domain, Domain::Canopy | Domain::Image) {
                        b.cover.image.clear();
                        b.cover.signature.clear();
                    }
                    if matches!(b.domain, Domain::Canopy | Domain::Image)
                        && cover::controls(
                            ui,
                            b,
                            &self.scene.entities,
                            &self.assets,
                            self.canopy_job.as_ref(),
                            current,
                        )
                    {
                        project = Some(b.id);
                    }
                    if b.domain == Domain::Anchors {
                        let choices: Vec<_> = self
                            .scene
                            .entities
                            .iter()
                            .filter(|e| e.scatter.is_none())
                            .map(|e| (e.id, e.name.clone()))
                            .collect();
                        choose(ui, "Entity", &mut b.anchor, &choices, "Select a group or object");
                        combo(ui, "Footprint", &mut b.footprint.shape, AnchorShape::ALL);
                        if b.footprint.shape == AnchorShape::Contact {
                            value(ui, "Reach (m)", &mut b.footprint.tolerance, 0.0..=1000., 0.004);
                        }
                        quiet(
                            ui,
                            match b.footprint.shape {
                                AnchorShape::Pivot => "Distance from each origin, scaled with the object.",
                                AnchorShape::Outline => {
                                    "Distance from the projected shape of each static mesh."
                                }
                                AnchorShape::Contact => {
                                    "Only solid faces within reach above or below the ground count. Changes follow the object."
                                }
                            },
                        );
                    }
                    if b.domain == Domain::Corridor {
                        ui.horizontal(|ui| {
                            if flat(ui, "Draw path", self.layers.path).clicked() {
                                self.tool = Tool::Sculpt;
                                self.layers.path = !self.layers.path;
                            }
                            quiet(ui, format!("{} knots", b.points.len()));
                            if icon(ui, ic::BACKSPACE, "Remove last point", false).clicked() {
                                b.points.pop();
                            }
                        });
                        if self.layers.path {
                            quiet(ui, "Click terrain to add points. Ctrl + click removes the closest.");
                        }
                    } else {
                        self.layers.path = false;
                    }
                    if b.domain == Domain::Runoff {
                        span(ui, "Catchment", &mut b.drainage.flow, 0., 65000.);
                        value(ui, "Travel (m)", &mut b.drainage.travel, 0.01..=5000., 0.05);
                        ui.checkbox(&mut b.outside, "Select dry ground");
                        quiet(
                            ui,
                            "Catchment is upstream area per metre of contour. Longer travel lets water collect farther downhill.",
                        );
                    }
                    if b.domain == Domain::WaterDepth {
                        let mut mm = b.rainfall.depth * 1000.;
                        let before = mm;
                        span(ui, "Depth (mm)", &mut mm, 0., 50000.);
                        if mm != before {
                            b.rainfall.depth = mm * 0.001;
                        }
                        ui.checkbox(&mut b.outside, "Select dry ground");
                        quiet(ui, "Reads the settled water from earlier Pool operations.");
                    }
                    if matches!(b.domain, Domain::Scour | Domain::Deposits) {
                        let mut mm = b.sediment * 1000.;
                        let before = mm;
                        span(ui, "Depth (mm)", &mut mm, 0., 10000.);
                        if mm != before {
                            b.sediment = mm * 0.001;
                        }
                        ui.checkbox(&mut b.outside, "Invert");
                        quiet(
                            ui,
                            "The first depth starts the mask. The second gives full coverage. Reads all earlier erosion layers.",
                        );
                    }
                    if matches!(b.domain, Domain::Trail | Domain::Anchors | Domain::Corridor) {
                        span(ui, "Distance (m)", &mut b.band, 0., 65000.);
                        value(ui, "Feather", &mut b.feather, 0.0..=2000., 0.02);
                        value(ui, "Edge warp", &mut b.warp, 0.0..=100., 0.01);
                        ui.checkbox(&mut b.outside, "Outside band");
                    }
                    choose(ui, "Input", &mut b.input, &masks, "Independent");
                    if b.input != 0 {
                        combo(ui, "Combine", &mut b.combine, Combine::ALL);
                    }
                });
                if b.domain != Domain::Painted {
                    section(ui, ic::WAVES, "Patch variation", true, |ui| {
                        uint(ui, "Seed", &mut b.seed, u32::MAX);
                        slider(ui, "Noise", &mut b.noise, 0.0..=1.);
                        value(ui, "Scale (m)", &mut b.wavelength, 0.01..=9000., 0.025);
                        slider(ui, "Threshold", &mut b.threshold, 0.0..=1.);
                        slider(ui, "Softness", &mut b.contrast, 0.001..=0.5);
                    });
                    section(ui, ic::MOUNTAINS, "Terrain filters", true, |ui| {
                        mat(ui, "Material", &mut b.material_filter, &names, "Any surface");
                        span(ui, "Elevation", &mut b.elevation, -50000., 50000.);
                        value(ui, "Falloff (m)", &mut b.falloff, 0.0..=5000., 0.05);
                        span(ui, "Slope (°)", &mut b.slope, 0., 90.);
                        value(ui, "Feather (°)", &mut b.transition, 0.0..=90., 0.25);
                        slider(ui, "Curvature", &mut b.curvature, -1.0..=1.);
                        if b.curvature != 0. {
                            value(ui, "Sample (m)", &mut b.span, 0.01..=200., 0.04);
                            quiet(ui, "Positive values fill hollows. Negative values find ridges.");
                        }
                    });
                }
            }
            1 => {
                section(ui, ic::STACK, "Surface response", true, |ui| {
                    mat(ui, "Material", &mut b.material, &names, "Keep existing");
                    if b.material.is_some() {
                        slider(ui, "Coverage", &mut b.coverage, 0.0..=1.);
                    }
                    rgb(ui, "Multiply tint", &mut b.tint);
                    slider(ui, "Wetness", &mut b.wetness, -1.0..=1.);
                    slider(ui, "Clear scatter", &mut b.clear, 0.0..=1.);
                });
                section(ui, ic::MOUNTAINS, "Sculpt", true, |ui| {
                    combo(ui, "Operation", &mut b.relief, Relief::ALL);
                    if b.relief == Relief::Erode {
                        let e = &mut b.erosion;
                        row(ui, "Cycles", |ui| {
                            ui.add_sized(
                                [ui.available_width(), 24.],
                                eg::DragValue::new(&mut e.cycles).range(1..=64),
                            );
                        });
                        value(ui, "Rain (mm)", &mut e.rain_mm, 0.0..=150., 0.1);
                        value(ui, "Max cut (m)", &mut e.depth, 0.0..=10., 0.001);
                        value(ui, "Max fill (m)", &mut e.fill, 0.0..=10., 0.001);
                        slider(ui, "Soil load", &mut e.carry, 0.0..=4.);
                        slider(ui, "Infiltration", &mut e.infiltration, 0.0..=1.);
                        quiet(
                            ui,
                            "Rain falls each cycle. Water carries soil downhill and leaves it where the current slows.",
                        );
                        if let Some(stats) =
                            r.resources.field.as_ref().and_then(|f| f.mask(b.id)).and_then(|m| m.transport)
                        {
                            quiet(
                                ui,
                                format!(
                                    "{:.3} m³ removed   ·   {:.3} m³ settled",
                                    stats.removed_m3, stats.deposited_m3
                                ),
                            );
                            quiet(
                                ui,
                                format!(
                                    "Deepest cut {:.1} mm   ·   Fill {:.1} mm",
                                    stats.cut_m * 1000.,
                                    stats.fill_m * 1000.
                                ),
                            );
                        }
                        let preview = self.options.view == ViewMode::Sediment;
                        if flat(ui, "Preview sediment", preview).clicked() {
                            self.options.view = if preview { ViewMode::Lit } else { ViewMode::Sediment };
                            self.layers.overlay = false;
                        }
                        if self.options.view == ViewMode::Sediment {
                            quiet(ui, "Amber shows exposed ground. Blue shows deposits.");
                        }
                    } else if b.relief == Relief::Pool {
                        value(ui, "Rain (mm)", &mut b.rainfall.rain_mm, 0.0..=5000., 0.1);
                        quiet(
                            ui,
                            "Rain falls inside the mask and follows the slope. Water can cross outside the mask and drain off the map.",
                        );
                        if let Some(q) =
                            r.resources.field.as_ref().and_then(|f| f.mask(b.id)).and_then(|m| m.water)
                        {
                            quiet(ui, format!("{} pools   ·   {:.1} mm deepest", q.pools, q.depth_m * 1000.));
                            quiet(
                                ui,
                                format!("{:.3} m³ held   ·   {:.3} m³ drained", q.stored_m3, q.drained_m3),
                            );
                            quiet(
                                ui,
                                format!("{:.3} m³ rain   ·   {:.3} m³ absorbed", q.rain_m3, q.absorbed_m3),
                            );
                            if q.previous_m3 > 0. {
                                quiet(ui, format!("{:.3} m³ from earlier layers", q.previous_m3));
                            }
                        }
                        let preview = self.options.view == ViewMode::WaterDepth;
                        if flat(ui, "Preview water depth", preview).clicked() {
                            self.options.view = if preview { ViewMode::Lit } else { ViewMode::WaterDepth };
                            self.layers.overlay = false;
                        }
                        if self.options.view == ViewMode::WaterDepth {
                            quiet(
                                ui,
                                "Cyan at the banks, deep blue in the middle. Shows the final water surface.",
                            );
                        }
                    } else if b.relief == Relief::Terrace {
                        value(ui, "Origin (m)", &mut b.height, -5000.0..=5000., 0.005);
                        value(ui, "Step (m)", &mut b.terrace.interval, 0.005..=100., 0.005);
                        slider(ui, "Riser width", &mut b.terrace.riser, 0.01..=1.);
                        slider(ui, "Irregularity", &mut b.terrace.warp, 0.0..=2.);
                        quiet(
                            ui,
                            "Origin shifts the steps up or down. Riser width controls how quickly the ground changes height.",
                        );
                    } else {
                        value(ui, "Height (m)", &mut b.height, -5000.0..=5000., 0.005);
                    }
                });
                if b.relief == Relief::Pool {
                    section(ui, ic::STACK, "Absorption by material", false, |ui| {
                        for (i, v) in b.rainfall.absorption.iter_mut().enumerate() {
                            slider(ui, &format!("Layer {}", i + 1), v, 0.0..=1.);
                            quiet(ui, &names[i]);
                        }
                        quiet(ui, "One absorbs all new rain. Zero lets it run downhill.");
                    });
                }
                if b.relief == Relief::Erode {
                    section(ui, ic::STACK, "Resistance by material", false, |ui| {
                        for (i, v) in b.erosion.hardness.iter_mut().enumerate() {
                            slider(ui, &format!("Layer {}", i + 1), v, 0.0..=1.);
                            quiet(ui, &names[i]);
                        }
                        quiet(ui, "Zero is loose sediment. One protects the layer from being cut.");
                    });
                }
            }
            _ => {
                section(ui, ic::PAINT_BRUSH, "Density brush", true, |ui| {
                    self.layers.path = false;
                    if self.tool != Tool::Sculpt && primary(ui, "Activate brush", WARM).clicked() {
                        self.tool = Tool::Sculpt;
                    }
                    value(ui, "Radius", &mut self.brush.radius, 0.05..=2000., 0.05);
                    slider(ui, "Strength", &mut self.brush.amount, 0.01..=1.);
                    slider(ui, "Hardness", &mut self.brush.hardness, 0.0..=1.);
                    quiet(ui, "Drag to add density. Hold Ctrl to remove it.");
                    ui.horizontal(|ui| {
                        if ui.button("Remove last").clicked() {
                            b.paint.pop();
                        }
                        if ui.button("Reset paint").clicked() {
                            b.paint.clear();
                        }
                    });
                    quiet(ui, format!("{} local overrides", b.paint.len()));
                });
            }
        }
        line(ui);
        if b.relief == Relief::Pool
            && let Some(f) = &r.resources.field
            && let Some(water) = &f.water
            && ui
                .button("Export 16-bit depth…")
                .on_hover_text("Linear PNG with white at 100 mm. Exports all settled water.")
                .clicked()
            && let Some(path) = rfd::FileDialog::new().set_file_name("Depth.png").save_file()
        {
            report = Some(match water.save(&path.with_extension("png"), f.stride, 100.) {
                Ok(()) => "Saved water depth".into(),
                Err(e) => format!("{e:#}"),
            });
        }
        if ui.button("Export 16-bit mask…").clicked()
            && let Some(f) = &r.resources.field
            && let Some(m) = f.mask(b.id)
            && let Some(p) = rfd::FileDialog::new().set_file_name("Coverage.png").save_file()
        {
            report = Some(match m.save(&p.with_extension("png"), f.stride) {
                Ok(()) => "Saved coverage".into(),
                Err(e) => format!("{e:#}"),
            });
        }
        if let Some(msg) = report {
            self.log(msg);
        }
        if let Some(id) = project
            && let Err(error) = self.project_canopy(id)
        {
            self.error(error);
        }
    }
    pub(super) fn biome_drawer(&mut self, ui: &mut Ui, r: &Renderer) {
        let w = ui.available_width();
        let h = ui.available_height().max(52.);
        let current = self.current_biome();
        let Some(t) = self.scene.terrain.as_mut() else {
            if primary(ui, "Create terrain", MINT).clicked() {
                self.scene.terrain = Some(Terrain::default());
            }
            return;
        };
        let mut open = None;
        let mut select = None;
        let mut add_source = None;
        let mut message: Option<String> = None;
        let map_size = (h - 29.).min(w * 0.22).clamp(38., 290.);
        let space = ui.spacing().item_spacing.x;
        let column = ((w - map_size - 4. * space - 6.) * 0.5).max(120.);
        ui.horizontal_top(|ui| {
            let layout = eg::Layout::top_down(eg::Align::Min);
            ui.allocate_ui_with_layout(vec2(column, h), layout, |ui| {
                ui.horizontal(|ui| {
                    heading(ui, "Layers");
                    quiet(ui, t.biomes.len().to_string());
                    right(ui, |ui| {
                        ui.menu_button(format!("{}  Add", ic::PLUS), |ui| {
                            if ui.button("Collect rainwater").clicked() {
                                let id = add(t, Domain::Terrain);
                                let b = t.biomes.last_mut().unwrap();
                                b.name = format!("Rainwater {id}");
                                b.relief = Relief::Pool;
                                b.noise = 0.;
                                self.layers.path = false;
                                self.layers.overlay = false;
                                self.layers.tab = 1;
                                self.options.view = ViewMode::WaterDepth;
                                open = Some(id);
                                ui.close();
                            }
                            if ui.button("Paint rainfall").clicked() {
                                let id = add(t, Domain::Painted);
                                let b = t.biomes.last_mut().unwrap();
                                b.name = format!("Erosion {id}");
                                b.relief = Relief::Erode;
                                self.layers.path = false;
                                self.layers.overlay = true;
                                self.layers.tab = 2;
                                open = Some(id);
                                ui.close();
                            }
                            for (name, d) in [
                                ("Generated habitat", Domain::Terrain),
                                ("Painted mask", Domain::Painted),
                                ("Spline path", Domain::Corridor),
                                ("Runoff channels", Domain::Runoff),
                                ("Standing water", Domain::WaterDepth),
                                ("Exposed ground", Domain::Scour),
                                ("Sediment deposits", Domain::Deposits),
                                ("Trail margin", Domain::Trail),
                                ("Object footprint", Domain::Anchors),
                                ("Canopy projection", Domain::Canopy),
                                ("Image mask", Domain::Image),
                            ] {
                                if ui.button(name).clicked() {
                                    let id = add(t, d);
                                    self.layers.path = d == Domain::Corridor;
                                    self.layers.overlay = true;
                                    self.layers.tab = if d == Domain::Painted { 2 } else { 0 };
                                    open = Some(id);
                                    ui.close();
                                }
                            }
                        });
                        if let Some(i) = current {
                            let linked = t.biomes.iter().any(|b| b.input == t.biomes[i].id)
                                || self.scene.entities.iter().any(|e| {
                                    e.scatter.as_ref().is_some_and(|s| {
                                        s.biome == t.biomes[i].id || s.keep_in.contains(&t.biomes[i].id)
                                    })
                                });
                            if icon(ui, ic::TRASH, "Remove unlinked layer", false).clicked() {
                                if linked {
                                    message = Some(
                                        "Detach the layer’s populations, clearing exceptions and inputs first"
                                            .into(),
                                    );
                                } else {
                                    t.biomes.remove(i);
                                    self.layers.map = None;
                                }
                            } else if icon(ui, ic::COPY, "Duplicate layer", false).clicked() {
                                let mut copy = t.biomes[i].clone();
                                copy.id = next(t);
                                copy.name.push_str(" copy");
                                open = Some(copy.id);
                                t.biomes.insert(i + 1, copy);
                            } else {
                                let down = icon(ui, ic::ARROW_DOWN, "Move layer down", false).clicked();
                                let up = icon(ui, ic::ARROW_UP, "Move layer up", false).clicked();
                                if (down && i + 1 < t.biomes.len()) || (up && i > 0) {
                                    let to = if down { i + 1 } else { i - 1 };
                                    t.biomes.swap(i, to);
                                    if let Err(e) = crate::ecology::validate(t) {
                                        message = Some(e.to_string());
                                        t.biomes.swap(i, to);
                                    }
                                }
                            }
                        }
                    });
                });
                ScrollArea::vertical().id_salt("mask_stack").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    for b in &mut t.biomes {
                        ui.push_id(b.id, |ui| {
                            ui.horizontal(|ui| {
                                let selected = self.layers.selected == b.id;
                                if icon(
                                    ui,
                                    if b.enabled { ic::EYE } else { ic::EYE_SLASH },
                                    "Enable or mute layer",
                                    false,
                                )
                                .clicked()
                                {
                                    b.enabled = !b.enabled;
                                }
                                let tint = if selected {
                                    WARM
                                } else if b.enabled {
                                    TEXT
                                } else {
                                    SUB
                                };
                                let label = if b.input == 0 {
                                    b.name.clone()
                                } else {
                                    format!("{}  {}", ic::ARROW_BEND_DOWN_RIGHT, b.name)
                                };
                                let pct = r
                                    .resources
                                    .field
                                    .as_ref()
                                    .and_then(|f| f.mask(b.id))
                                    .map_or_else(String::new, |m| format!("{:.1}%", 100. * m.mean));
                                let button = eg::Button::new(Rich::new(label).color(tint))
                                    .selected(selected)
                                    .frame_when_inactive(selected)
                                    .truncate()
                                    .right_text(Rich::new(pct).color(SUB).size(11.));
                                let reply = ui.add_sized([ui.available_width() - 3., 25.], button);
                                if self.layers.reveal && selected {
                                    reply.scroll_to_me(Some(eg::Align::Center));
                                    self.layers.reveal = false;
                                }
                                if reply.clicked() {
                                    self.layers.path = false;
                                    open = Some(b.id);
                                }
                            })
                        });
                    }
                    if t.biomes.is_empty() {
                        quiet(ui, "Add a layer to drive placement and terrain.");
                    }
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(vec2(column, h), layout, |ui| {
                let layers = &self.layers;
                let mut sum = 0usize;
                let pop: Vec<_> = self
                    .scene
                    .entities
                    .iter()
                    .filter_map(|e| {
                        if e.scatter.as_ref()?.biome != layers.selected || layers.selected == 0 {
                            return None;
                        }
                        let n = r.resources.placements(e.id).map_or(0, <[crate::terrain::Placement]>::len);
                        sum += n;
                        Some((e, n))
                    })
                    .collect();
                ui.horizontal(|ui| {
                    heading(ui, "Populations");
                    if column > 250. {
                        quiet(ui, format!("{sum} instances"));
                    }
                    right(ui, |ui| {
                        ui.add_enabled_ui(current.is_some(), |ui| {
                            ui.menu_button(format!("{}  Mesh", ic::PLUS), |ui| {
                                ScrollArea::vertical().max_height(330.).show(ui, |ui| {
                                    for k in self
                                        .assets
                                        .iter()
                                        .filter(|s| project::is_model(s))
                                        .map(String::as_str)
                                        .chain(BUILTINS.iter().copied())
                                    {
                                        if ui.button(stem(k)).on_hover_text(k).clicked() {
                                            add_source = Some(k.to_owned());
                                            ui.close();
                                        }
                                    }
                                });
                            });
                        });
                    });
                });
                ScrollArea::vertical().id_salt("populations").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    if pop.is_empty() {
                        quiet(ui, "Add a mesh to populate this mask, or assign it in a Scatter component.");
                    }
                    for (e, n) in pop {
                        ui.push_id(e.id, |ui| {
                            let button = eg::Button::new(format!("{}   {}", ic::TREE_EVERGREEN, e.name))
                                .frame_when_inactive(false)
                                .truncate()
                                .right_text(Rich::new(n.to_string()).color(MINT));
                            if ui
                                .add_sized([ui.available_width() - 4., 25.], button)
                                .on_hover_text("Edit population")
                                .clicked()
                            {
                                select = Some(e.id);
                            }
                        });
                    }
                });
            });
            ui.separator();
            ui.allocate_ui_with_layout(vec2(map_size, h), layout, |ui| {
                let Some(f) = &r.resources.field else { return };
                let Some(mask) = f.mask(self.layers.selected) else { return };
                let pool = mask.water.is_some();
                let water = f.water.as_ref().filter(|_| pool && self.options.view == ViewMode::WaterDepth);
                let depth = water.is_some();
                ui.horizontal(|ui| {
                    quiet(ui, if depth { "Depth" } else { "Coverage" });
                    right(ui, |ui| {
                        if pool {
                            if icon(ui, ic::WAVES, "Preview water depth", depth).clicked() {
                                self.options.view = if depth { ViewMode::Lit } else { ViewMode::WaterDepth };
                                self.layers.overlay = false;
                                open = Some(mask.id);
                            }
                        } else if icon(ui, ic::EYE, "Overlay on terrain", self.layers.overlay).clicked() {
                            self.layers.overlay = !self.layers.overlay;
                            if self.layers.overlay {
                                self.options.view = ViewMode::Lit;
                            }
                            open = Some(mask.id);
                        }
                    });
                });
                let revision = r.resources.terrain_revision;
                let n = f.stride.min(256);
                if self
                    .layers
                    .map
                    .as_ref()
                    .is_none_or(|(_, id, rev, wet)| *id != mask.id || *rev != revision || *wet != depth)
                {
                    let mut pixels = Vec::with_capacity(n * n);
                    for z in 0..n {
                        for x in 0..n {
                            if let Some(water) = water {
                                let (_, _, d) = water.tile(f.stride, n, x, z);
                                let color = if d > 0. {
                                    eg::Color32::from_rgb(67, 236, 224).lerp_to_gamma(
                                        eg::Color32::from_rgb(47, 94, 199),
                                        (d / 0.1).sqrt().min(1.),
                                    )
                                } else {
                                    eg::Color32::from_rgb(24, 30, 36)
                                };
                                pixels.push(color);
                                continue;
                            }
                            let index = z * (f.stride - 1) / (n - 1) * f.stride + x * (f.stride - 1) / (n - 1);
                            let a = mask.data[index];
                            let c = if a < 0.5 {
                                eg::Color32::from_rgb(22, 37, 54)
                                    .lerp_to_gamma(eg::Color32::from_rgb(54, 159, 172), 2. * a)
                            } else {
                                eg::Color32::from_rgb(54, 159, 172)
                                    .lerp_to_gamma(eg::Color32::from_rgb(255, 217, 86), 2. * a - 1.)
                            };
                            pixels.push(c);
                        }
                    }
                    let img = eg::ColorImage::new([n, n], pixels);
                    self.layers.map = Some((
                        ui.ctx().load_texture("Biome coverage", img, eg::TextureOptions::LINEAR),
                        mask.id,
                        revision,
                        depth,
                    ));
                }
                let map = &self.layers.map.as_ref().unwrap().0;
                let response =
                    ui.add(eg::Image::from_texture((map.id(), vec2(map_size, map_size))).sense(Sense::click()));
                let rect = response.rect;
                let p = self.camera.position.xz() / t.size;
                let eye = rect.center() + vec2(p.x, p.y) * map_size;
                let d = self.camera.forward().xz().normalize_or_zero();
                let brush = ui.painter().with_clip_rect(rect);
                brush.circle_filled(eye, 2.6, eg::Color32::WHITE);
                brush.line_segment([eye, eye + vec2(d.x, d.y) * 8.], (2., eg::Color32::WHITE));
                let mut tip = "Click to inspect a location".to_owned();
                if let Some(hit) = response.hover_pos() {
                    let v = (hit - rect.center()) / map_size * t.size;
                    let mut target = Vec3::new(v.x, f.height(Vec2::new(v.x, v.y)), v.y);
                    let mut distance = 16.;
                    if let Some(water) = water {
                        let uv = (hit - rect.min) / map_size;
                        let axis = |q: f32| ((q * n as f32) as usize).min(n - 1);
                        let (i, j, d) = water.tile(f.stride, n, axis(uv.x), axis(uv.y));
                        if d > 0. {
                            target = f.point(i, j) + Vec3::Y * d;
                            distance = (9. * f.step).clamp(1.85, 32.);
                            tip = format!("{:.1} mm at deepest point. Click to frame this water.", d * 1000.);
                        } else {
                            tip = "Dry ground. Click to inspect.".into();
                        }
                    }
                    if response.clicked() {
                        self.camera.pitch = -51.;
                        self.camera.roll = 0.;
                        self.orbit = target;
                        self.camera.position = target - self.camera.forward() * distance;
                    }
                }
                response.on_hover_text(tip);
            });
        });
        if let Some(source) = add_source {
            let radius = (t.size * std::f32::consts::FRAC_1_SQRT_2).min(50000.);
            let id = self.scene.next_id();
            let mut e = Entity::new(id, stem(&source), Vec3::ZERO).with_mesh(&source);
            e.scatter = Some(Scatter {
                biome: self.layers.selected,
                density: 0.16f32.min(50000. / (radius * radius)),
                radius,
                seed: crate::terrain::hash(id),
                ..Default::default()
            });
            self.scene.entities.push(e);
            select = Some(id);
        }
        if let Some(id) = open {
            self.show_biomes(id);
        }
        if let Some(id) = select {
            self.select(Selection::Object(id));
            self.inspector_open = true;
        }
        if let Some(msg) = message {
            self.log(msg);
        }
    }
}
