//! Stable sampling, previous transforms, and the rules for camera cuts.
use super::frame::{Options, Uniform};
use crate::scene::{Camera, Id, LocalExposure, Pose, Quality, Scene, ViewMode};
use glam::{Mat4, Vec2, Vec3};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct History {
    pub poses: HashMap<Id, Pose>,
    pub walkers: HashMap<Id, Vec<Mat4>>,
    pub time: f32,
    camera: Option<Camera>,
    meter: LocalExposure,
    pub plants: super::plants::Field,
    ticks: u32,
}
fn radical_inverse(mut i: u32, base: u32) -> f32 {
    let mut scale = 1.;
    let mut value = 0.;
    while i > 0 {
        scale /= base as f32;
        value += (i % base) as f32 * scale;
        i /= base;
    }
    value
}
pub(super) fn active(scene: &Scene, options: &Options) -> bool {
    scene.post.temporal && options.quality != Quality::Low && options.view == ViewMode::Lit
}
impl History {
    pub fn reset(&mut self) {
        self.ticks = 0;
        self.camera = None;
        self.poses.clear();
        self.walkers.clear();
    }
    pub fn sample(
        &mut self,
        scene: &Scene,
        cam: &Camera,
        options: &Options,
        data: &mut Uniform,
    ) -> Option<usize> {
        if !active(scene, options) {
            self.reset();
            return None;
        }
        if self.meter != scene.post.local_exposure {
            self.reset();
            self.meter = scene.post.local_exposure.clone();
        }
        if self.camera.as_ref().is_some_and(|prev| {
            prev.position.distance_squared(cam.position) > 6.25
                || prev.forward().dot(cam.forward()) < 0.90
                || prev.right().dot(cam.right()) < 0.90
                || (prev.fov - cam.fov).abs() > 9.
                || (options.time - self.time).abs() > 0.3
        }) {
            self.reset();
        }
        let n = self.ticks % 16 + 1;
        let [w, h, iw, ih] = data.resolution;
        let jitter = Vec2::new((radical_inverse(n, 2) - 0.5) * iw, (radical_inverse(n, 3) - 0.5) * ih);
        let projection = Mat4::from_translation(Vec3::new(jitter.x * 2., -jitter.y * 2., 0.))
            * Mat4::from_cols_array_2d(&data.vp);
        let prev = self.camera.as_ref().unwrap_or(cam);
        if self.ticks == 0 {
            self.time = options.time;
        }
        data.vp = projection.to_cols_array_2d();
        data.inv_vp = projection.inverse().to_cols_array_2d();
        data.prev_vp = prev.view_projection(w / h).to_cols_array_2d();
        data.prev_eye = prev.position.extend(self.time).into();
        data.temporal = [jitter.x, jitter.y, n as f32, self.ticks.min(15) as f32];
        let index = (self.ticks % 2) as usize;
        self.ticks = self.ticks.wrapping_add(1);
        self.camera = Some(cam.clone());
        Some(index)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn samples_cover_pixel_without_drift() {
        for b in [2, 3] {
            let s: Vec<_> = (1..=16).map(|i| radical_inverse(i, b)).collect();
            assert!(s.iter().all(|v| *v >= 0. && *v < 1.));
            assert!((s.iter().sum::<f32>() / 16. - 0.5).abs() < 0.05);
        }
    }
}
