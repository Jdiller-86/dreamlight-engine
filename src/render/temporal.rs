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
        // Low uses FXAA, but the much smaller air grid can still reproject
        // its lighting. Share the camera cut rules without jittering the image.
        let taa = active(scene, options);
        let air = data.air[0] > 0. && scene.post.temporal && options.view == ViewMode::Lit;
        if !taa && !air {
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
        let [w, h, iw, ih] = data.resolution;
        let prev = self.camera.as_ref().unwrap_or(cam);
        data.prev_vp = prev.view_projection(w / h).to_cols_array_2d();
        data.temporal[3] = self.ticks.min(15) as f32;
        let index = self.ticks % 2;
        if !taa || self.ticks == 0 {
            self.time = options.time;
        }
        if taa {
            let n = self.ticks % 16 + 1;
            let jitter = Vec2::new((radical_inverse(n, 2) - 0.5) * iw, (radical_inverse(n, 3) - 0.5) * ih);
            let projection = Mat4::from_translation(Vec3::new(jitter.x * 2., -jitter.y * 2., 0.))
                * Mat4::from_cols_array_2d(&data.vp);
            data.vp = projection.to_cols_array_2d();
            data.inv_vp = projection.inverse().to_cols_array_2d();
            data.prev_eye = prev.position.extend(self.time).into();
            data.temporal[..3].copy_from_slice(&[jitter.x, jitter.y, n as f32]);
        }
        self.ticks = self.ticks.wrapping_add(1);
        self.camera = Some(cam.clone());
        taa.then_some(index as usize)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn low_reprojects_only_the_air_grid_and_drops_it_on_a_camera_cut() {
        use bytemuck::Zeroable;
        let mut scene = Scene::default();
        scene.post.temporal = true;
        let opts = Options { quality: Quality::Low, ..Default::default() };
        let mut history = History::default();
        let mut cam = scene.camera.clone();
        let mut sample = |scene: &Scene, cam: &Camera| {
            let mut data = Uniform::zeroed();
            data.resolution = [800., 500., 1. / 800., 1. / 500.];
            data.air[0] = 60.;
            data.temporal[3] = -1.;
            let vp = cam.view_projection(1.6).to_cols_array_2d();
            data.vp = vp;
            assert_eq!(history.sample(scene, cam, &opts, &mut data), None);
            assert_eq!(data.vp, vp);
            assert_eq!(&data.temporal[..3], &[0.; 3]);
            data
        };
        let start = sample(&scene, &cam);
        assert_eq!(start.temporal[3], 0.);
        cam.yaw += 3.;
        let pan = sample(&scene, &cam);
        assert_eq!(pan.temporal[3], 1.);
        assert_eq!(pan.prev_vp, start.vp);
        cam.yaw += 90.;
        let cut = sample(&scene, &cam);
        assert_eq!(cut.temporal[3], 0.);
        assert_eq!(cut.prev_vp, cut.vp);
        scene.post.temporal = false;
        assert_eq!(sample(&scene, &cam).temporal[3], -1.);
        scene.post.temporal = true;
        assert_eq!(sample(&scene, &cam).temporal[3], 0.);
    }

    #[test]
    fn samples_cover_pixel_without_drift() {
        for b in [2, 3] {
            let s: Vec<_> = (1..=16).map(|i| radical_inverse(i, b)).collect();
            assert!(s.iter().all(|v| *v >= 0. && *v < 1.));
            assert!((s.iter().sum::<f32>() / 16. - 0.5).abs() < 0.05);
        }
    }
}
