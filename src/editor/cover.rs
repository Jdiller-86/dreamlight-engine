//! Bake source geometry off the UI thread. Only a current capture can
//! change the document. Installing the result is one undoable operation.
use super::{
    biomes::choose,
    inspector::{file, pair},
    theme::*,
    *,
};
use crate::canopy;
use egui::{RichText as Rich, Ui};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) struct Job {
    root: PathBuf,
    layer: Id,
    result: Receiver<Result<canopy::Capture>>,
}

impl Editor {
    pub fn project_canopy(&mut self, id: Id) -> Result<()> {
        ensure!(self.canopy_job.is_none(), "A canopy projection is still running");
        canopy::signature(&self.scene, id)?;
        let scene = self.scene.clone();
        let root = self.root().to_owned();
        let (send, result) = mpsc::channel();
        std::thread::Builder::new().name("Dreamlight canopy".into()).spawn(move || {
            let _ = send.send(canopy::capture(&scene, id, &root));
        })?;
        self.canopy_job = Some(Job { root: self.path.clone(), layer: id, result });
        self.log(format!("Measuring canopy for layer {id}"));
        Ok(())
    }
    pub fn projecting_canopy(&self) -> bool {
        self.canopy_job.is_some()
    }
    pub(super) fn poll_canopy(&mut self) {
        let Some(job) = &self.canopy_job else {
            return;
        };
        let next = match job.result.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("The canopy worker stopped")),
        };
        let same = job.root == self.path;
        self.canopy_job = None;
        if !same {
            return;
        }
        let root = self.root().to_owned();
        let result = next.and_then(|v| {
            v.apply(&mut self.scene, &root)?;
            Ok(v)
        });
        match result {
            Ok(v) => {
                if let Ok(items) = project::scan(&root) {
                    self.assets = items;
                }
                self.log(format!(
                    "Projected {:.1} m² from {} instances into layer {}. Save to keep this map.",
                    v.deposited_m2, v.instances, v.layer
                ));
            }
            Err(e) => self.error(e),
        }
    }
}

pub(super) fn controls(
    ui: &mut Ui,
    b: &mut Biome,
    entities: &[Entity],
    assets: &[String],
    busy: Option<&Job>,
    current: bool,
) -> bool {
    let mut requested = false;
    let c = &mut b.cover;
    if b.domain == Domain::Canopy {
        let p = &mut c.projection;
        let options: Vec<_> = entities.iter().map(|e| (e.id, format!("{}   #{}", e.name, e.id))).collect();
        choose(ui, "From", &mut p.source, &options, "Choose a group or mesh");
        combo(ui, "Measure", &mut p.model, Fall::ALL);
        combo(ui, "Include", &mut p.parts, Intercept::ALL);
        if p.parts == Intercept::Material {
            row(ui, "Slot", |ui| {
                ui.text_edit_singleline(&mut p.material);
            });
        }
        value(ui, "Above (m)", &mut p.above, 0.0..=2000., 0.05);
        pair(ui, "Drift X, Z", &mut p.drift, -8., 8.);
        value(ui, "Spread", &mut p.spread, 0.0..=4., 0.002);
        eg::CollapsingHeader::new("Projection guide").show_unindented(ui,|ui|{
            quiet(ui,"Litter uses leaf area. Shade projects area along the drift direction. Leaves includes cutouts and translucent foliage. Use Material to match one slot.");
            quiet(ui,"Drift gives horizontal travel per metre of fall. Spread gives the sideways scatter per metre. Only earlier terrain layers affect the projection.");
            quiet(ui,"Project again after replacing models or textures on disk.");
        });
        if let Some(job) = busy {
            ui.horizontal(|ui| {
                ui.spinner();
                quiet(ui, format!("Projecting layer {}", job.layer));
            });
        } else {
            let status = if c.image.is_empty() {
                "No projection"
            } else if current {
                "Source current"
            } else {
                "Source changed"
            };
            ui.horizontal(|ui| {
                if ui.add_enabled_ui(p.source != 0, |ui| primary(ui, "Project", MINT).clicked()).inner {
                    requested = true;
                }
                let color = if current { MINT } else { WARM };
                ui.label(Rich::new(status).color(color).size(12.)).on_hover_text(&c.image);
            });
        }
        value(ui, "Density", &mut c.response, 0.001..=200., 0.01);
    } else {
        file(
            ui,
            "Mask",
            &mut c.image,
            assets
                .iter()
                .filter(|f| matches!(project::ext(f).as_str(), "png" | "jpg" | "jpeg" | "tga" | "webp"))
                .map(String::as_str),
            "Select a grayscale image",
        );
        quiet(
            ui,
            "White selects the ground. The image spans the terrain from negative X and Z to positive X and Z.",
        );
    }
    pair(ui, "Low, high", &mut c.levels, 0., 1.);
    c.levels.y = c.levels.y.max(c.levels.x);
    ui.checkbox(&mut b.outside, "Invert coverage");
    requested
}
