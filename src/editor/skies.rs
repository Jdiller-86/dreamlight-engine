//! Capture a lighting state without duplicating or replacing scene geometry.
use super::{
    inspector::{file, stem, text},
    theme::*,
    *,
};
use crate::lighting::Setup;
use egui::Ui;
use egui_phosphor::regular as ic;

pub(super) struct Library {
    key: String,
    name: String,
    film: bool,
    lamps: bool,
    probes: bool,
}
impl Default for Library {
    fn default() -> Self {
        Self { key: String::new(), name: String::new(), film: true, lamps: false, probes: false }
    }
}
impl Editor {
    pub(super) fn relight(&mut self, key: &str) -> Result<()> {
        self.scene.relight(root_of(&self.path), key)?;
        self.skies.key = key.into();
        self.bake_preview = None;
        self.select(Selection::World);
        self.inspector_open = true;
        self.log(format!("Applied {} lighting", stem(key)));
        Ok(())
    }
    fn save_lighting(&mut self) -> Result<()> {
        let state = &self.skies;
        let setup = Setup::capture(&self.scene, state.film, state.probes, state.lamps);
        let key = setup.save(self.root(), &state.name)?;
        if !self.assets.contains(&key) {
            self.assets.push(key.clone());
            self.assets.sort();
        }
        self.skies.key = key.clone();
        self.skies.name.clear();
        self.log(format!("Saved {key}"));
        Ok(())
    }
    pub(super) fn setups(&mut self, ui: &mut Ui) {
        let mut save = false;
        let mut apply = false;
        let state = &mut self.skies;
        section(ui, ic::CLOUD_SUN, "Lighting setups", false, |ui| {
            file(
                ui,
                "Setup",
                &mut state.key,
                self.assets.iter().filter(|p| project::ext(p) == "dlenv").map(String::as_str),
                "Choose lighting",
            );
            ui.add_enabled_ui(!state.key.is_empty(), |ui| {
                if ui
                    .button("Apply to scene")
                    .on_hover_text(
                        "Replace the current environment and any saved overrides. Undo restores the original.",
                    )
                    .clicked()
                {
                    apply = true;
                }
            });
            ui.separator();
            text(ui, "Save as", &mut state.name);
            ui.checkbox(&mut state.film, "Film and exposure")
                .on_hover_text("Include the scene’s post effects, lens settings and color grade.");
            ui.checkbox(&mut state.lamps,"Local light settings").on_hover_text("Capture lamp settings and active switches. Destinations need matching lamp names and IDs. Positions and rotations stay editable.");
            ui.checkbox(&mut state.probes, "Baked light and reflections")
                .on_hover_text("Include the probe layout and bake. Use on scenes with matching geometry.");
            if !state.probes {
                quiet(ui, "Applying clears the old bake and keeps the probe layout.");
            }
            ui.add_enabled_ui(!state.name.trim().is_empty(), |ui| {
                save = primary(ui, "Save lighting setup", MINT).clicked();
            });
        });
        if save {
            if let Err(e) = self.save_lighting() {
                self.error(e);
            }
        } else if apply {
            self.request(Command::Asset(self.skies.key.clone()));
        }
    }
}
