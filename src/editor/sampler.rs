//! Shift-click connects a rendered detail to the rule that placed it.
//! A hand edit records the omitted candidate in the procedural source.
use super::{theme::*, *};
use crate::render::inspect::Pixel;
use eg::{Color32, RichText, Ui};

impl Editor {
    pub fn sample_surface(&mut self, r: &Renderer, uv: Vec2) -> Result<()> {
        self.pixel = Some(r.inspect(uv)?);
        self.probing = false;
        Ok(())
    }
    pub fn sampled_surface(&self) -> Option<&Pixel> {
        self.pixel.as_ref()
    }
    /// Remove one generated item, or extract it as an ordinary editable object.
    /// Called inside the scene edit transaction, so Undo restores both sides.
    pub fn extract_sample(&mut self, r: &Renderer, keep: bool) -> Result<Option<Id>> {
        let hit = self.pixel.as_ref().context("Sample a generated mesh")?;
        let site = hit.site.context("The sample is not a generated instance")?;
        let layer = self.scene.get(hit.id).context("The sampled layer has been removed")?;
        ensure!(!layer.locked, "Unlock the source layer to edit it");
        let scatter = layer.scatter.as_ref().context("This object no longer has a population")?;
        let point = r
            .resources
            .placements(hit.id)
            .and_then(|p| p.iter().find(|p| p.site == site))
            .context("The population changed. Sample the new result.")?;
        ensure!(
            site.seed == scatter.seed && !scatter.excluded.contains(&site),
            "Resample the changed population"
        );
        let extracted = if keep {
            ensure!(
                self.scene.entities.len() < MAX_ENTITIES && self.scene.next_id() < 16_000_000,
                "No more available scene objects"
            );
            let mut mesh = layer.mesh.clone().context("Missing mesh")?;
            mesh.surface = crate::assets::read_surface(self.root(), &mesh)?;
            mesh.surface.tint *= point.tint;
            mesh.material.clear();
            for slot in mesh.slots.values_mut() {
                slot.surface = crate::assets::read_binding(self.root(), &slot.material, &slot.surface)?;
                slot.surface.tint *= point.tint;
                slot.material.clear();
            }
            mesh.contact = scatter.contact;
            if scatter.variants > 1 {
                mesh.part = point.variant as i32;
            }
            let mut e = Entity::new(self.scene.next_id(), format!("{} · single", layer.name), Vec3::ZERO);
            e.mesh = Some(mesh);
            e.tag = layer.tag.clone();
            e.body = layer.body.clone();
            e.animation = layer.animation.clone();
            let parent = self.scene.poses()[&layer.parent].model;
            let local = Transform::from_matrix(parent.inverse() * point.model);
            // Nonuniform scaling can turn a parent-space transform into a shear.
            // Preserve the appearance by extracting to world space in that case.
            if (parent * local.matrix()).abs_diff_eq(point.model, 0.00005) {
                e.parent = layer.parent;
                e.transform = local;
            } else {
                e.transform = Transform::from_matrix(point.model);
            }
            Some(e)
        } else {
            None
        };
        self.scene.get_mut(hit.id).unwrap().scatter.as_mut().unwrap().excluded.push(site);
        self.pixel = None;
        if let Some(e) = extracted {
            let id = e.id;
            let parent = e.parent;
            self.scene.entities.push(e);
            self.expanded.insert(parent);
            self.select(Selection::Object(id));
            self.inspector_open = true;
            self.tool = Tool::Move;
            self.log("Extracted one editable object");
            Ok(Some(id))
        } else {
            self.log("Removed one generated instance");
            Ok(None)
        }
    }
    pub(super) fn sample_panel(&mut self, ui: &mut Ui) {
        let Some(hit) = &self.pixel else { return };
        let mut open = true;
        let mut select = None;
        let mut slot = None;
        let mut extract = None;
        let mut biome = None;
        let mut focus = None;
        let mut track_subject = None;
        let object = self.scene.get(hit.id);
        let from = object.and_then(|e| e.scatter.as_ref()).map(|s| s.biome);
        let label = object.map_or(if hit.world.is_some() { "Terrain" } else { "Sky" }, |e| e.name.as_str());
        eg::Window::new("Surface sample")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(self.viewport.min + eg::vec2(14., 54.))
            .default_width(272.)
            .show(ui.ctx(), |ui| {
                ui.set_width(272.);
                ui.horizontal(|ui| {
                    let swatch = hit
                        .base
                        .to_array()
                        .map(|v| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1. / 2.4) - 0.055 });
                    let [red, green, blue] = swatch.map(|v| (v * 255.).round() as u8);
                    let (rect, _) = ui.allocate_exact_size(eg::vec2(24., 24.), eg::Sense::hover());
                    ui.painter().rect_filled(rect, 4., Color32::from_rgb(red, green, blue));
                    heading(ui, label);
                });
                let Some(pos) = hit.world else {
                    return;
                };
                let active = self.sequence_preview.as_ref().map_or(&self.camera, |(_, c)| c);
                let distance = (pos - active.position).dot(active.forward());
                quiet(ui, format!("X {:.2}   Y {:.2}   Z {:.2} m", pos.x, pos.y, pos.z));
                if let Some(name) = &hit.slot
                    && ui.link(format!("Edit material  ·  {name}")).clicked()
                {
                    select = Some(Selection::Object(hit.id));
                    slot = Some(name.clone());
                }
                if let Some(i) = hit.instance {
                    quiet(ui, format!("Generated instance {}    ·    Object {}", i + 1, hit.id));
                }
                eg::Grid::new("sample values").num_columns(2).min_col_width(108.).show(ui, |ui| {
                    for (k, v) in [
                        ("Roughness", hit.roughness),
                        ("Metallic", hit.metal),
                        ("Material AO", hit.occlusion),
                        ("Transmission", hit.transmission),
                    ] {
                        quiet(ui, k);
                        ui.label(format!("{v:.3}"));
                        ui.end_row();
                    }
                });
                if let Some(c) = hit.transmission_color {
                    quiet(ui, format!("Light filter    {:.3}   {:.3}   {:.3}", c.x, c.y, c.z));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Select source").clicked() {
                        select = Some(if hit.id == 0 { Selection::Terrain } else { Selection::Object(hit.id) });
                    }
                    if distance > 0.05 && ui.button(format!("Focus at {distance:.2} m")).clicked() {
                        focus = Some(distance);
                    }
                });
                if hit.id != 0
                    && hit.instance.is_none()
                    && let Some((world, cam)) = &self.sequence_preview
                    && self
                        .scene
                        .sequences
                        .get(self.sequencer.index)
                        .is_some_and(|seq| seq.tracks.iter().any(|t| t.target == 0 && !t.keys.is_empty()))
                    && ui.button("Track this point in the shot").clicked()
                    && let Some(pose) = world.poses().get(&hit.id)
                {
                    let point = pose.model.inverse().transform_point3(pos);
                    if point.is_finite() {
                        track_subject = Some(CameraTarget {
                            object: hit.id,
                            point,
                            aperture: cam
                                .lens
                                .as_ref()
                                .map_or(self.scene.post.aperture, |l| l.aperture)
                                .max(0.4),
                            ..Default::default()
                        });
                    }
                }
                if let Some(id) = from {
                    if let Some(name) =
                        self.scene.terrain.as_ref().and_then(|t| t.biomes.iter().find(|b| b.id == id))
                        && ui.button(format!("Edit rule   {}", name.name)).clicked()
                    {
                        biome = Some(id);
                    }
                    if hit.site.is_some() {
                        ui.horizontal(|ui| {
                            if primary(ui, "Make unique", MINT)
                                .on_hover_text("Detach with the same pose, variety, tint and contact")
                                .clicked()
                            {
                                extract = Some(true);
                            }
                            if ui.button("Remove one").clicked() {
                                extract = Some(false);
                            }
                        });
                    }
                }
                if let (Some(soil), Some(t)) = (&hit.ground, &self.scene.terrain) {
                    line(ui);
                    ui.label(
                        RichText::new(if soil.rendered.is_some() {
                            "Rendered layer mix"
                        } else {
                            "Ground beneath"
                        })
                        .strong(),
                    );
                    if let Some(weights) = soil.rendered {
                        quiet(ui, format!("Soil coverage {:.0}%", weights.element_sum() * 100.));
                    }
                    quiet(
                        ui,
                        format!("Height {:.2} m    ·    Moisture {:.0}%", soil.height, soil.wetness * 100.),
                    );
                    if soil.water_depth > 0.00005 {
                        quiet(ui, format!("Standing water   {:.1} mm", soil.water_depth * 1000.));
                    }
                    if soil.sediment.abs() > 0.00005 {
                        let label = if soil.sediment > 0. { "Deposited" } else { "Washed away" };
                        quiet(ui, format!("{label}   {:.1} mm", soil.sediment.abs() * 1000.));
                    }
                    for (i, &weight) in soil.rendered.unwrap_or(soil.layers).to_array().iter().enumerate() {
                        if weight < 0.005 {
                            continue;
                        }
                        let name = super::inspector::stem(&t.layers[i]);
                        ui.horizontal(|ui| {
                            quiet(ui, format!("{:02}", i + 1));
                            ui.add_sized([126., 20.], eg::Label::new(name).truncate().halign(eg::Align::Min));
                            right(ui, |ui| {
                                ui.add_sized([38., 20.], eg::Label::new(format!("{:.0}%", weight * 100.)));
                                let (bar, _) = ui.allocate_exact_size(eg::vec2(71., 5.), eg::Sense::hover());
                                ui.painter().rect_filled(bar, 2., EDGE);
                                let mut fill = bar;
                                fill.max.x = bar.min.x + weight * bar.width();
                                let color = if soil.rendered.is_some() {
                                    super::inspector::LAYER_PALETTE[i]
                                } else {
                                    MINT
                                };
                                ui.painter().rect_filled(fill, 2., color);
                            });
                        });
                    }
                    if !soil.biomes.is_empty() {
                        ui.add_space(5.);
                        eg::ScrollArea::vertical().id_salt("sample_masks").max_height(112.).show(ui, |ui| {
                            for (id, name, value) in &soil.biomes {
                                ui.horizontal(|ui| {
                                    if ui.link(name).clicked() {
                                        biome = Some(*id);
                                    }
                                    right(ui, |ui| {
                                        quiet(ui, format!("{:.0}%", value * 100.));
                                    });
                                });
                            }
                        });
                    }
                }
                quiet(ui, "Shift + click to sample another point.");
            });
        if let Some(subject) = track_subject {
            self.scene.sequences[self.sequencer.index].subject = Some(subject);
            self.log("Tracking this surface across the shot. Use Lens to change the offset or aim.");
            open = false;
        }
        if let Some(d) = focus {
            if let Some((_, cam)) = &self.sequence_preview
                && let Some(seq) = self.scene.sequences.get_mut(self.sequencer.index)
                && let Some(track) = seq.tracks.iter_mut().find(|t| t.target == 0)
            {
                if let Some(subject) = &mut seq.subject {
                    subject.focus = false;
                }
                let mut key = Keyframe::camera(self.sequencer.time, cam);
                key.lens.get_or_insert_with(|| Lens::from_post(&self.scene.post)).focus = d.min(10000.);
                track.insert(key);
                self.log("Added a focus key to the camera track");
            } else {
                self.camera.lens = None;
                self.scene.post.focus = d;
                self.orbit = self.camera.position + self.camera.forward() * d;
            }
        }
        if let Some(selection) = select {
            self.select(selection);
            self.material_slot = slot.unwrap_or_default();
            self.inspector_open = true;
        }
        if let Some(id) = biome {
            self.sequencer.scrub = false;
            self.sequencer.playing = false;
            self.show_biomes(id);
            open = false;
        }
        if let Some(keep) = extract {
            self.request(Command::Extract { keep });
        }
        if !open {
            self.pixel = None;
        }
    }
}
