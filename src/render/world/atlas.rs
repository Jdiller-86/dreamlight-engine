//! Persistent local shadow tiles. Selection is still by importance. Once the
//! winners are known, order them by object ID so walking between two unchanged
//! fixtures doesn't swap the depth rectangles they own.
use super::*;
use crate::render::shadow_window;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Projection {
    pub id: Id,
    pub matrix: Mat4,
    pub tile: [u32; 3],
    pub slopes: [f32; 8],
    pub range: f32,
}

struct Rendered {
    projection: Projection,
    eye: Vec3,
    zoom: f32,
    time: f32,
}

#[derive(Default)]
pub(in crate::render) struct Atlas {
    slots: [Option<Rendered>; MAX_FACES],
    changes: Vec<Bounds>,
    time: f32,
    advancing: bool,
    wind: f32,
}

impl Atlas {
    pub(in crate::render) fn begin(&mut self, time: f32, wind: f32) {
        self.changes.clear();
        self.advancing = self.time != time;
        self.time = time;
        self.wind = wind;
    }
    pub(in crate::render) fn discard(&mut self) {
        self.slots = Default::default();
    }
    pub(in crate::render) fn invalidate(&mut self, bounds: Bounds, margin: f32) {
        if !bounds.min.is_finite() || !bounds.max.is_finite() {
            self.discard();
            return;
        }
        let mut region = Bounds::default();
        shadow_window::include(&mut region, bounds, margin);
        self.changes.push(region);
    }
    pub(super) fn truncate(&mut self, count: usize) {
        // Clearing the entire attachment, changing the tile pitch, or
        // evicting a light can leave any unused slots without valid pixels.
        self.slots[count..].fill_with(|| None);
    }
    pub(super) fn refresh(
        &mut self,
        index: usize,
        projection: Projection,
        origin: Vec3,
        frustum: &Frustum,
        eye: Vec3,
        zoom: f32,
    ) -> bool {
        let slot = &mut self.slots[index];
        if let Some(last) = slot
            && projection == last.projection
            && last.zoom == zoom
            && last.eye.distance_squared(eye) < (0.33 / zoom).powi(2)
        {
            // Only wind is allowed to lag, for a few frames. A time scrub
            // or the first paused frame always resolves to the exact pose.
            let elapsed = self.time - last.time;
            let current = self.wind == 0.
                || elapsed == 0.
                || (self.advancing && elapsed >= 0. && elapsed < (0.046 / self.wind).clamp(0.025, 0.095));
            let affected = |b: &Bounds| {
                let d = (origin - b.center()).abs() - b.half();
                d.max(Vec3::ZERO).length_squared() <= projection.range * projection.range
                    && frustum.contains(b.center(), b.half())
            };
            if current && !self.changes.iter().any(affected) {
                return false;
            }
        }
        *slot = Some(Rendered { projection, eye, zoom, time: self.time });
        true
    }
}
