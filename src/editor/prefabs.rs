//! Linked instance controls and the on-disk update preview.
use super::{theme::*, *};
use crate::prefab::{self, Report};
use egui::{RichText as Rich, Ui};
use egui_phosphor::regular as ic;

pub(super) struct Review {
    object: Id,
    path: PathBuf,
    asset: String,
    summary: Report,
    incoming: Vec<Entity>,
    applying: bool,
}

fn readable(path: &str) -> String {
    if path.is_empty() {
        return "Removed object".into();
    }
    let text = path.trim_start_matches('/').replace("~1", "/").replace("~0", "~").replace('_', " ");
    let mut trail = text.split('/').map(str::to_string).collect::<Vec<_>>();
    if let Some(channel) = trail.last_mut() {
        let channels = if text.contains("color") || text.contains("tint") {
            ["R", "G", "B", "A"]
        } else {
            ["X", "Y", "Z", "W"]
        };
        if let Ok(i) = channel.parse::<usize>()
            && i < 4
        {
            *channel = channels[i].into();
        }
    }
    let mut s = trail.join(" › ");
    if let Some(c) = s.get_mut(..1) {
        c.make_ascii_uppercase();
    }
    s
}

fn description(r: &Report) -> String {
    format!(
        "{} instances   ·   {} changed   ·   {} added   ·   {} removed",
        r.instances, r.updated, r.added, r.removed
    )
}

impl Editor {
    pub fn show_prefabs(&mut self) {
        self.filter.clear();
        self.kind = Kind::Prefabs;
        self.open_drawer(Drawer::Assets);
        self.select(self.selection);
    }
    pub(super) fn save_prefab(&mut self, p: &Path, id: Id) -> Result<()> {
        let root = self.root().canonicalize()?;
        let target = p
            .parent()
            .context("Choose a folder")?
            .canonicalize()?
            .join(p.file_name().context("Choose a name")?);
        if target.starts_with(&root) {
            let key = project::relative(&root, &target)?;
            ensure!(
                !self.scene.prefabs.iter().any(|s| s.asset == key),
                "Use Apply to source in the prefab inspector to update this asset"
            );
            if !target.exists() && !prefab::linked(&self.scene, id) {
                return prefab::save_linked(&mut self.scene, &root, &key, id);
            }
        }
        project::save_prefab(&self.scene, id, p)
    }

    pub(super) fn prefab_panel(&mut self, ui: &mut Ui, id: Id) {
        let Ok(details) = prefab::inspect(&self.scene, id) else {
            return;
        };
        let count = details.overrides.len();
        let asset = Path::new(&details.asset).file_stem().unwrap_or_default().to_string_lossy();
        let mut select = None;
        let mut action = None;
        let locked = self.scene.get(details.root).is_some_and(|e| e.locked);
        ui.push_id(("prefab", details.root), |ui| {
            section(ui, ic::PACKAGE, "Linked prefab", true, |ui| {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 106.).max(40.);
                    let name = eg::Label::new(Rich::new(asset.as_ref()).strong().color(SKY))
                        .truncate()
                        .sense(eg::Sense::click());
                    if ui
                        .add_sized([width, 22.], name)
                        .on_hover_text(format!("Find {} in Assets", details.asset))
                        .clicked()
                    {
                        self.show_prefabs();
                        self.filter = asset.to_string();
                        self.bake_preview = Some(details.asset.clone());
                    }
                    right(ui, |ui| {
                        let n = details.instances;
                        ui.menu_button(
                            format!("{n} {}", if n == 1 { "instance" } else { "instances" }),
                            |ui| {
                                if let Some(s) = self.scene.prefabs.iter().find(|s| s.asset == details.asset) {
                                    eg::ScrollArea::vertical().max_height(285.).show(ui, |ui| {
                                        for member in s.roots() {
                                            if let Some(e) = self.scene.get(member)
                                                && flat(
                                                    ui,
                                                    format!("{}   #{}", e.name, member),
                                                    member == details.root,
                                                )
                                                .clicked()
                                            {
                                                select = Some(member);
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                            },
                        );
                    });
                });
                if details.root != id && flat(ui, format!("{}   Select root", ic::ARROW_UP), false).clicked() {
                    select = Some(details.root);
                }
                ui.add_enabled_ui(!locked, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .button("Update")
                            .on_hover_text("Review source changes for all linked objects")
                            .clicked()
                        {
                            action = Some(Command::ReviewPrefab(false));
                        }
                        if ui
                            .button("Apply…")
                            .on_hover_text("Review this hierarchy before writing it to the source file")
                            .clicked()
                        {
                            action = Some(Command::ReviewPrefab(true));
                        }
                        ui.menu_button("More", |ui| {
                            if ui.add_enabled(count > 0, eg::Button::new("Revert all overrides")).clicked() {
                                action = Some(Command::RevertPrefab);
                                ui.close();
                            }
                            if ui
                                .button("Unlink instance")
                                .on_hover_text("Keep every object and stop following the source")
                                .clicked()
                            {
                                action = Some(Command::UnlinkPrefab);
                                ui.close();
                            }
                        });
                    });
                });
                let changes = match count {
                    0 => "No local overrides".to_string(),
                    1 => "1 local override".to_string(),
                    n => format!("{n} local overrides"),
                };
                quiet(ui, changes);
                if count > 0 {
                    eg::ScrollArea::vertical()
                        .id_salt("linked changes")
                        .max_height(160.)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for change in &details.overrides {
                                let key = change.property.as_str();
                                let tag = readable(key);
                                let label = if change.id == id {
                                    tag
                                } else if let Some(e) = self.scene.get(change.id) {
                                    format!("{} · {tag}", e.name)
                                } else {
                                    format!("{tag} #{}", change.id)
                                };
                                ui.horizontal(|ui| {
                                    if !key.is_empty() {
                                        ui.add_enabled_ui(!locked, |ui| {
                                            if icon(ui, ic::ARROW_COUNTER_CLOCKWISE, "Revert this field", false)
                                                .clicked()
                                            {
                                                action = Some(Command::ResetOverride(change.id, key.into()));
                                            }
                                        });
                                    }
                                    let item = ui.add(
                                        eg::Label::new(Rich::new(label).color(WARM))
                                            .truncate()
                                            .sense(eg::Sense::click()),
                                    );
                                    if item.clicked() && self.scene.get(change.id).is_some() {
                                        select = Some(change.id);
                                    }
                                    item.on_hover_ui(|ui| {
                                        ui.set_max_width(310.);
                                        for (title, value) in
                                            [("Prefab", &change.original), ("Instance", &change.local)]
                                        {
                                            let s = value
                                                .as_ref()
                                                .map_or_else(|| "absent".into(), |v| v.to_string());
                                            ui.label(Rich::new(title).color(SUB));
                                            ui.label(s.chars().take(185).collect::<String>());
                                        }
                                        if key.is_empty() {
                                            ui.label("Revert all overrides to bring this object back.");
                                        }
                                    });
                                });
                            }
                        });
                }
            });
        });
        if let Some(target) = select {
            self.select(Selection::Object(target));
        }
        if let Some(cmd) = action {
            self.request(cmd);
        }
    }

    pub(super) fn review_prefab(&mut self, id: Id, applying: bool) -> Result<()> {
        let asset = prefab::inspect(&self.scene, id)?.asset;
        let summary = if applying {
            prefab::preview_publish(&self.scene, self.root(), id)?
        } else if !prefab::changed(&self.scene, self.root(), id)? {
            self.log("Prefab is up to date");
            return Ok(());
        } else {
            prefab::refresh(&mut self.scene.clone(), self.root(), id)?
        };
        let incoming = prefab::read(self.root(), &asset)?;
        self.prefab_review =
            Some(Review { object: id, path: self.path.clone(), asset, summary, applying, incoming });
        Ok(())
    }

    pub(super) fn prefab_dialog(&mut self, ui: &mut Ui) {
        let Some(p) = &self.prefab_review else {
            return;
        };
        let mut accept = false;
        let mut close = false;
        let result=eg::Modal::new(eg::Id::unique("review prefab")).show(ui.ctx(),|ui|{
            ui.set_width(427.);
            heading(ui,if p.applying{"Apply to prefab source?"}else{"Update linked objects?"});
            ui.label(Rich::new(&p.asset).color(SKY));
            ui.add_space(7.);
            ui.label(description(&p.summary));
            if !p.summary.detached.is_empty(){
                ui.label(format!("{} removed objects will stay in the scene because they have edits or references.",p.summary.detached.len()));
            }
            if !p.summary.conflicts.is_empty(){
                ui.label(Rich::new("Local values take priority on these fields").color(WARM));
                eg::ScrollArea::vertical().max_height(156.).show(ui,|ui|{
                    for c in &p.summary.conflicts{
                        let name=self.scene.get(c.id).map_or("Object", |e|e.name.as_str());
                        ui.label(format!("{name}  #{}   ·   {}",c.id,readable(&c.property)));
                    }
                });
            }
            ui.add_space(7.);
            if p.applying{
                quiet(ui,"This writes the selected hierarchy and its children to the project file. Root placement stays local. Undo restores the scene only.");
            }else{
                quiet(ui,"All instances of this source in the open scene will update. Local overrides and root placement stay in place.");
            }
            ui.add_space(10.);
            ui.horizontal(|ui|{
                accept=primary(ui,if p.applying{"Apply to source"}else{"Update instances"},MINT).clicked();
                close=flat(ui,"Cancel",false).clicked();
            });
        });
        if accept {
            self.request(Command::ConfirmPrefab);
        } else if close || result.should_close() {
            self.prefab_review = None;
        }
    }

    pub(super) fn confirm_prefab(&mut self) -> Result<()> {
        let p = self.prefab_review.take().context("Review the prefab first")?;
        let info = prefab::inspect(&self.scene, p.object)?;
        ensure!(p.path == self.path && p.asset == info.asset, "The instance changed. Review it again.");
        let root = root_of(&self.path);
        ensure!(
            prefab::read(root, &p.asset)? == p.incoming,
            "The prefab changed during review. Review it again."
        );
        let result = if p.applying {
            prefab::publish(&mut self.scene, root, p.object)?
        } else {
            prefab::refresh(&mut self.scene, root, p.object)?
        };
        if self.scene.get(p.object).is_none() {
            self.select(Selection::Object(info.root));
        }
        self.previews.remove(&p.asset);
        self.preview_failures.remove(&p.asset);
        self.log(description(&result));
        Ok(())
    }
}
