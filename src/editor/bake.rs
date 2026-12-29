//! Non-blocking HDR probe baking. Worker snapshots are independent of play
//! and authoring. Only the main thread may install a completed light field.
use super::{theme::*, *};
use crate::render::volume::{self, Progress};
use eg::{DragValue, Ui};
use egui_phosphor::regular as ic;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) struct BakeJob {
    path: PathBuf,
    progress: Progress,
    total: usize,
    result: Receiver<Result<(String, String)>>,
}

impl Drop for BakeJob {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

impl Editor {
    pub fn start_bake(&mut self) -> Result<()> {
        ensure!(self.bake.is_none(), "Lighting is already baking");
        self.scene.validate()?;
        let world = self.scene.clone();
        let total = world.illumination.grid.count() + world.illumination.reflections.len();
        let root = self.root().to_owned();
        let (send, result) = mpsc::channel();
        let progress = Progress::default();
        let work = progress.clone();
        std::thread::Builder::new().name("Dreamlight HDR bake".into()).spawn(move || {
            let answer = (|| {
                let v = volume::bake(&world, &root, &work)?;
                let key = v.save(&root)?;
                Ok((key, v.signature))
            })();
            let _ = send.send(answer);
        })?;
        self.bake = Some(BakeJob { path: self.path.clone(), progress, total, result });
        self.log(format!("Baking {total} light probes"));
        Ok(())
    }
    pub fn bake_progress(&self) -> Option<(usize, usize)> {
        self.bake.as_ref().map(|j| (j.progress.current(), j.total))
    }
    pub fn cancel_bake(&mut self) {
        if let Some(job) = &self.bake {
            job.progress.stop();
        }
    }
    pub(super) fn poll_bake(&mut self) {
        let Some(job) = &self.bake else { return };
        let answer = match job.result.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Lighting worker stopped")),
        };
        let same_path = self.path == job.path;
        let cancelled = job.progress.cancel.load(std::sync::atomic::Ordering::Relaxed);
        self.bake = None;
        if cancelled {
            self.log("Lighting bake cancelled");
            return;
        }
        match answer {
            Ok((key, signature)) if same_path && signature == volume::signature(&self.scene) => {
                self.scene.illumination.file = key;
                self.scene.illumination.enabled = true;
                if let Ok(assets) = project::scan(self.root()) {
                    self.assets = assets;
                }
                self.log("Lighting ready. Save to keep this bake.");
            }
            Ok(_) => self.log("Scene changed during bake. The previous lighting is still active."),
            Err(e) => self.error(e),
        }
    }
    pub(super) fn lighting_panel(&mut self, ui: &mut Ui, r: &Renderer) {
        heading(ui, "Indirect lighting");
        let progress = self.bake_progress();
        let mut start = false;
        let mut cancel = false;
        let signature = volume::signature(&self.scene);
        let light = &mut self.scene.illumination;
        let cache = r.probes(&light.file);
        let fresh = cache.is_some_and(|c| signature == c.signature);
        let current = if light.file.is_empty() {
            "Ambient sky only"
        } else if cache.is_none() {
            "Lighting cache inactive"
        } else if fresh {
            "Bake up to date"
        } else {
            "Static scene changed"
        };
        section(ui, ic::LIGHTBULB, "Light field", true, |ui| {
            if let Some((done, n)) = progress {
                ui.add(
                    eg::ProgressBar::new(done as f32 / n as f32)
                        .text(format!("{done} / {n} probes"))
                        .animate(true),
                );
                cancel = ui.button("Cancel bake").clicked();
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            } else {
                ui.horizontal(|ui| {
                    start = primary(ui, if light.file.is_empty() { "Bake light" } else { "Rebake" }, MINT)
                        .clicked();
                    ui.label(eg::RichText::new(current).size(12.).color(if fresh { MINT } else { SUB }))
                        .on_hover_text(&light.file);
                });
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut light.enabled, "Enabled");
                if !light.file.is_empty()
                    && ui.button("Detach").on_hover_text("Keep the cache on disk").clicked()
                {
                    light.file.clear();
                }
            });
            slider(ui, "Bounce", &mut light.bounce, 0.0..=4.);
            slider(ui, "Sky occlusion", &mut light.sky_occlusion, 0.0..=1.);
            value(ui, "Bias (m)", &mut light.bias, 0.0..=2., 0.01);
            row(ui, "Inspect", |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                for (mode, label) in
                    [(ViewMode::Lit, "Lit"), (ViewMode::Indirect, "Bounce"), (ViewMode::SkyVisibility, "Sky")]
                {
                    ui.selectable_value(&mut self.options.view, mode, label);
                }
            });
            ui.checkbox(&mut self.show_probes, "Show probes in viewport");
        });
        section(ui, ic::SPHERE, "Local reflections", true, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(light.reflections.len() < MAX_REFLECTIONS, eg::Button::new("Add at camera"))
                    .clicked()
                {
                    light.reflections.push(ReflectionProbe {
                        name: format!("Capture {}", light.reflections.len() + 1),
                        position: self.camera.position,
                        ..Default::default()
                    });
                    self.show_reflections = true;
                }
                if flat(ui, "Mirror view", self.options.view == ViewMode::Reflections).clicked() {
                    self.options.view = if self.options.view == ViewMode::Reflections {
                        ViewMode::Lit
                    } else {
                        ViewMode::Reflections
                    };
                }
            });
            ui.checkbox(&mut self.show_reflections, "Show influence boxes");
            combo(ui, "Face size", &mut light.face_size, &[32, 64, 128, 256, 512]);
            let mut remove = None;
            for (i, c) in light.reflections.iter_mut().enumerate() {
                eg::CollapsingHeader::new(&c.name).id_salt(("local reflection", i)).show(ui, |ui| {
                    super::inspector::text(ui, "Name", &mut c.name);
                    vector(ui, "Center", &mut c.position, 0.05);
                    vector(ui, "Half size", &mut c.half_size, 0.05);
                    c.half_size = c.half_size.clamp(Vec3::splat(0.05), Vec3::splat(5000.));
                    value(ui, "Fade (m)", &mut c.fade, 0.01..=5000., 0.04);
                    slider(ui, "Gain", &mut c.gain, 0.0..=8.);
                    ui.horizontal(|ui| {
                        if ui.button("Move to camera").clicked() {
                            c.position = self.camera.position;
                        }
                        if ui.button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove {
                light.reflections.remove(i);
            }
            quiet(ui, "Bake after adding or moving a capture. Edit the box, edge fade and gain live.");
        });
        let g = &mut light.grid;
        section(ui, ic::CUBE_TRANSPARENT, "Volume", true, |ui| {
            let extent = g.step * (g.counts.as_vec3() - Vec3::ONE);
            quiet(
                ui,
                format!("{} probes  ·  {:.1} × {:.1} × {:.1} m", g.count(), extent.x, extent.y, extent.z),
            );
            vector(ui, "Origin", &mut g.origin, 0.04);
            vector(ui, "Spacing", &mut g.step, 0.025);
            g.step = g.step.max(Vec3::splat(0.05));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                let w = (ui.available_width() * 0.235).clamp(47., 77.);
                ui.add_sized([w, 24.], eg::Label::new(eg::RichText::new("Counts").size(12.).color(SUB)));
                let col = ((ui.available_width() - 6.) / 3.).floor();
                for i in 0..3 {
                    let other = g.counts[(i + 1) % 3] * g.counts[(i + 2) % 3];
                    let max = (32768 / other.max(1)).clamp(2, 256);
                    ui.push_id(i, |ui| {
                        ui.visuals_mut().override_text_color = Some(AXES[i]);
                        ui.add_sized([col, 24.], DragValue::new(&mut g.counts[i]).range(2..=max));
                    });
                }
            });
            ui.checkbox(&mut g.drape, "Follow terrain height");
            ui.horizontal(|ui| {
                if ui.button("Center on camera").clicked() {
                    let p = self.camera.position - extent * 0.5;
                    g.origin = if g.drape { Vec3::new(p.x, g.origin.y, p.z) } else { p };
                }
                if ui.button("Frame grid").clicked() {
                    self.requested = Some(Command::Frame);
                }
            });
            combo(ui, "Face size", &mut g.resolution, &[16, 32, 64, 128]);
            value(ui, "Range (m)", &mut g.range, 1.0..=5000., 0.5);
            value(ui, "HDR clamp", &mut g.clamp, 0.01..=1000., 0.1);
            quiet(ui, "Rebake after edits to geometry, light sources or texture files.");
        });
        if cancel {
            self.cancel_bake();
        }
        if start && let Err(e) = self.start_bake() {
            self.error(e);
        }
    }
}
