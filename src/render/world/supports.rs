//! Keep a placed stand's solved joints and ground contact planes until an edit.
use super::*;
use crate::supports::{Fit, Mount};
use anyhow::Context;

pub(super) struct Mounted {
    settings: Mount,
    key: String,
    pose: Mat4,
    pub fit: Fit,
}
impl Resources {
    pub fn stand(&self, id: Id) -> Option<&Fit> {
        self.mounts.get(&id).map(|m| &m.fit)
    }
    pub(super) fn fit_stands(&mut self, scene: &Scene, poses: &HashMap<Id, Pose>) -> Result<()> {
        let Some(field) = self.field.as_deref() else {
            self.mounts.clear();
            return Ok(());
        };
        let mut keep = 0;
        for e in &scene.entities {
            let (Some(setup), Some(mesh)) = (&e.mount, &e.mesh) else { continue };
            let pose = poses.get(&e.id).context("Missing stand transform")?.model;
            keep += 1;
            if self
                .mounts
                .get(&e.id)
                .is_some_and(|m| m.settings == *setup && m.pose == pose && m.key == mesh.source)
            {
                continue;
            }
            let m = self.model(&mesh.source).context("Missing stand model")?;
            let fit = setup.fit(m, pose, field).with_context(|| format!("Fitting supports on {}", e.name))?;
            self.mounts.insert(e.id, Mounted { settings: setup.clone(), key: mesh.source.clone(), pose, fit });
            self.shadows_dirty = true;
        }
        if self.mounts.len() != keep {
            self.mounts.retain(|id, _| scene.get(*id).is_some_and(|e| e.mount.is_some() && e.mesh.is_some()));
            self.shadows_dirty = true;
        }
        Ok(())
    }
    pub(in crate::render) fn seat_stands(
        &self,
        scene: &Scene,
        poses: &HashMap<Id, Pose>,
        marks: &mut Vec<Imprint>,
    ) {
        if self.mounts.is_empty() {
            return;
        }
        // Scene order also fixes pressure compositing order for overlapping plates.
        for e in &scene.entities {
            if e.mount.is_some()
                && poses.get(&e.id).is_some_and(|p| p.active && p.visible)
                && let Some(fit) = self.stand(e.id)
            {
                marks.extend(fit.feet.iter().filter_map(|s| s.mark.clone()));
            }
        }
    }
}
