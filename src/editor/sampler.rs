//! Shift-click connects a rendered detail to the rule that placed it.
//! A hand edit records the omitted candidate in the procedural source.
use super::{theme::*, *};
use crate::render::inspect::Pixel;
use eg::{Color32, RichText, Ui};

// An inverse-transformed direction would tilt the projection on a
// nonuniformly scaled parent. Transform the plane as a covector instead.
fn projector_transform(
    parent: glam::Mat4,
    pos: Vec3,
    normal: Vec3,
    right: Vec3,
    size: Vec3,
) -> Result<Transform> {
    let inverse = parent.inverse();
    ensure!(inverse.is_finite(), "The receiver has a collapsed scale");
    let n = parent.transpose().transform_vector3(normal).try_normalize().context("Choose a solid surface")?;
    let right = inverse.transform_vector3(right);
    let x = (right - n * right.dot(n)).try_normalize().unwrap_or_else(|| n.any_orthonormal_vector());
    let z = x.cross(n);
    let inherited = Vec3::from([x, n, z].map(|axis| parent.transform_vector3(axis).length()));
    let mut t =
        Transform { position: inverse.transform_point3(pos), scale: size / inherited, ..Default::default() };
    t.set_quat(glam::Quat::from_mat3(&glam::Mat3::from_cols(x, n, z)));
    Ok(t)
}

impl Editor {
    pub fn sample_surface(&mut self, r: &Renderer, uv: Vec2) -> Result<()> {
        let hit = r.inspect(uv)?;
        let (world, camera) =
            self.sequence_preview.as_ref().map_or((&self.scene, &self.camera), |(s, c)| (s, c));
        self.sample_frame = world.poses().get(&hit.id).map(|p| (p.model, camera.right()));
        self.pixel = Some(hit);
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
        self.extract_site(r, hit.id, site, keep)
    }
    pub fn extract_decal(&mut self, r: &Renderer, keep: bool) -> Result<Option<Id>> {
        let d = self.pixel.as_ref().and_then(|p| p.decal).context("Choose a mark in Decals view")?;
        self.extract_site(r, d.id, d.site.context("This mark is already an independent object")?, keep)
    }
    fn extract_site(&mut self, r: &Renderer, source: Id, site: Site, keep: bool) -> Result<Option<Id>> {
        let layer = self.scene.get(source).context("The sampled layer has been removed")?;
        ensure!(!layer.locked, "Unlock the source layer to edit it");
        let scatter = layer.scatter.as_ref().context("This object no longer has a population")?;
        let point = r
            .resources
            .placements(source)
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
            let mut e = Entity::new(self.scene.next_id(), format!("{} · single", layer.name), Vec3::ZERO);
            if let Some(mut mesh) = layer.mesh.clone() {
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
                e.mesh = Some(mesh);
            }
            if let Some(mut d) = layer.decal.clone() {
                d.seed ^= site.wear_key();
                d.tint = (d.tint * point.tint).clamp(Vec3::ZERO, Vec3::splat(8.));
                e.decal = Some(d);
            }
            ensure!(e.mesh.is_some() || e.decal.is_some(), "The source layer no longer has a mesh or material");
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
            } else if e.decal.as_ref().is_some_and(|d| d.receiver == Receiver::Parent) {
                e.parent = layer.parent;
                e.transform = projector_transform(
                    parent,
                    point.model.w_axis.truncate(),
                    point.model.y_axis.truncate(),
                    point.model.x_axis.truncate(),
                    Vec3::splat(point.model.x_axis.truncate().length()),
                )?;
            } else {
                e.transform = Transform::from_matrix(point.model);
            }
            Some(e)
        } else {
            None
        };
        self.scene.get_mut(source).unwrap().scatter.as_mut().unwrap().excluded.push(site);
        self.pixel = None;
        if let Some(e) = extracted {
            let id = e.id;
            let parent = e.parent;
            let index = self.scene.entities.iter().position(|a| a.id == source).unwrap();
            self.scene.entities.insert(index + 1, e);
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
    /// Place a projector in the sampled receiver's own space. A normal is
    /// a covector, so the transpose keeps the selected face aligned even
    /// under an unevenly scaled parent. Preserve the three world lengths.
    pub(super) fn project_decal(&mut self) -> Result<()> {
        let hit = self.pixel.as_ref().context("Shift-click a surface first")?;
        let p = hit.world.context("Choose terrain or an object")?;
        let owner = hit.id;
        let poses = self.scene.poses();
        ensure!(poses.contains_key(&owner), "The receiver was removed");
        let (parent, right) = self.sample_frame.context("Sample the surface again")?;
        let id = self.scene.next_id();
        ensure!(id < 16_000_000 && self.scene.entities.len() < MAX_ENTITIES, "No space for another decal");
        let mut e = Entity::new(id, "Surface decal", Vec3::ZERO);
        let src = self.selection.id();
        let mut d = self.scene.get(src).and_then(|e| e.decal.clone());
        let source_size = d.as_ref().map(|d| {
            if self.scene.get(src).is_some_and(|e| e.scatter.is_some()) {
                d.size
            } else {
                let pose = poses[&src];
                d.size
                    * Vec3::from(
                        [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| pose.model.transform_vector3(axis).length()),
                    )
            }
        });
        let size = source_size.unwrap_or(Vec3::new(0.68, 0.24, 0.68));
        e.parent = owner;
        e.transform = projector_transform(parent, p, hit.normal, right, size)?;
        let stamp = d.get_or_insert_with(Decal::default);
        stamp.size = Vec3::ONE;
        stamp.seed = crate::terrain::hash(id);
        stamp.receiver = if owner == 0 { Receiver::Terrain } else { Receiver::Parent };
        e.decal = d;
        self.scene.entities.push(e);
        self.expanded.insert(owner);
        self.pixel = None;
        self.select(Selection::Object(id));
        self.tool = Tool::Move;
        self.show_icons = true;
        self.inspector_open = true;
        self.log("Decal attached to the sampled surface");
        Ok(())
    }
    pub(super) fn sample_panel(&mut self, ui: &mut Ui) {
        let Some(hit) = &self.pixel else { return };
        let mut open = true;
        let mut select = None;
        let mut slot = None;
        let mut extract = None;
        let mut project = false;
        let mut lift = None;
        let mut biome = None;
        let mut focus = None;
        let mut track_subject = None;
        let mut lamp = None;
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
                if let Some(d) = hit.decal
                    && let Some(e) = self.scene.get(d.id)
                {
                    line(ui);
                    if ui.link(format!("Decal  ·  {}   {:.0}%", e.name, 100. * d.opacity)).clicked() {
                        select = Some(Selection::Object(e.id));
                    }
                    if d.site.is_some() {
                        ui.horizontal_wrapped(|ui| {
                            if primary(ui, "Detach mark", MINT).clicked() {
                                lift = Some(true);
                            }
                            if ui.button("Remove mark").clicked() {
                                lift = Some(false);
                            }
                        });
                    }
                    line(ui);
                }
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
                    let source = self.scene.get(self.selection.id()).is_some_and(|e| e.decal.is_some());
                    if ui
                        .button(if source { "Stamp another" } else { "Place decal" })
                        .on_hover_text("Attach to this surface and align the projection to the sampled normal")
                        .clicked()
                    {
                        project = true;
                    }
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
                if let Some(check) = &hit.lights {
                    let label = format!("Lights    {} of {} tested", check.candidates, check.visible);
                    eg::CollapsingHeader::new(label).id_salt("local lamp candidates").show(ui, |ui| {
                        quiet(ui, format!("{} in range before beam and shadows", check.in_range.len()));
                        eg::ScrollArea::vertical().id_salt("nearby lamps").max_height(100.).show_rows(
                            ui,
                            21.,
                            check.in_range.len(),
                            |ui, range| {
                                for &(id, d) in &check.in_range[range] {
                                    if let Some(e) = self.scene.get(id)
                                        && e.light.is_some()
                                        && ui
                                            .push_id(id, |ui| {
                                                ui.add_sized(
                                                    [247., 21.],
                                                    eg::Button::new(format!("{d:.2} m     {}   #{id}", e.name))
                                                        .truncate(),
                                                )
                                            })
                                            .inner
                                            .clicked()
                                    {
                                        lamp = Some(id);
                                    }
                                }
                            },
                        );
                    });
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
        if let Some(id) = lamp {
            self.select(Selection::Object(id));
            self.inspector_open = true;
            self.show_lamps(self.lamps.time);
            open = false;
        }
        if let Some(id) = biome {
            self.sequencer.scrub = false;
            self.sequencer.playing = false;
            self.show_biomes(id);
            open = false;
        }
        if project {
            self.request(Command::ProjectDecal);
        }
        if let Some(keep) = lift {
            self.request(Command::ExtractDecal { keep });
        }
        if let Some(keep) = extract {
            self.request(Command::Extract { keep });
        }
        if !open {
            self.pixel = None;
        }
    }
}
