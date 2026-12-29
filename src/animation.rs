//! glTF pose evaluation and editable camera / transform sequences.
use crate::scene::*;
use glam::{Mat4, Quat, Vec3, Vec4};

#[derive(Clone, Copy, Debug)]
pub struct Local {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}
impl Default for Local {
    fn default() -> Self {
        Self { translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE }
    }
}
impl Local {
    pub fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
    fn blend(self, b: Self, t: f32) -> Self {
        Self {
            translation: self.translation.lerp(b.translation, t),
            rotation: self.rotation.slerp(b.rotation, t),
            scale: self.scale.lerp(b.scale, t),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Property {
    Translation,
    Rotation,
    Scale,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Interpolation {
    Step,
    Linear,
    Cubic,
}
#[derive(Clone, Debug)]
pub struct Channel {
    pub node: usize,
    pub property: Property,
    pub interpolation: Interpolation,
    pub times: Vec<f32>,
    pub values: Vec<Vec4>,
}
fn quat(v: Vec4) -> Quat {
    if v.length_squared() < 0.0000001 {
        return Quat::IDENTITY;
    }
    Quat::from_xyzw(v.x, v.y, v.z, v.w).normalize()
}
impl Channel {
    pub fn sample(&self, time: f32) -> Vec4 {
        let j = self.times.partition_point(|&x| x <= time).min(self.times.len() - 1);
        let i = j.saturating_sub(1);
        let dt = (self.times[j] - self.times[i]).max(1e-7);
        let u = ((time - self.times[i]) / dt).clamp(0., 1.);
        let vals = &self.values;
        match self.interpolation {
            Interpolation::Step => {
                if time >= self.times[j] {
                    vals[j]
                } else {
                    vals[i]
                }
            }
            Interpolation::Linear if self.property == Property::Rotation => {
                Vec4::from_array(quat(vals[i]).slerp(quat(vals[j]), u).to_array())
            }
            Interpolation::Linear => vals[i].lerp(vals[j], u),
            Interpolation::Cubic => {
                let u2 = u * u;
                let u3 = u2 * u;
                vals[i * 3 + 1] * (2. * u3 - 3. * u2 + 1.)
                    + vals[i * 3 + 2] * (dt * (u3 - 2. * u2 + u))
                    + vals[j * 3 + 1] * (3. * u2 - 2. * u3)
                    + vals[j * 3] * (dt * (u3 - u2))
            }
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub channels: Vec<Channel>,
}
#[derive(Clone, Debug)]
pub struct Skin {
    pub joints: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
}
#[derive(Clone, Debug, Default)]
pub struct Rig {
    pub names: Vec<String>,
    pub base: Vec<Local>,
    pub parents: Vec<Option<usize>>,
    pub order: Vec<usize>,
    pub skins: Vec<Skin>,
    pub clips: Vec<Clip>,
}
impl Rig {
    pub fn globals(&self, local: &[Local]) -> Vec<Mat4> {
        let mut result = vec![Mat4::IDENTITY; local.len()];
        for &i in &self.order {
            let parent = self.parents[i].map(|p| result[p]).unwrap_or(Mat4::IDENTITY);
            result[i] = parent * local[i].matrix();
        }
        result
    }
    fn pose(&self, index: usize, t: f32, looping: bool) -> Vec<Local> {
        let mut p = self.base.clone();
        let Some(clip) = self.clips.get(index) else { return p };
        let t = if looping { t.rem_euclid(clip.duration.max(0.0001)) } else { t.clamp(0., clip.duration) };
        for channel in &clip.channels {
            let v = channel.sample(t);
            let node = &mut p[channel.node];
            match channel.property {
                Property::Translation => node.translation = v.truncate(),
                Property::Scale => node.scale = v.truncate(),
                Property::Rotation => node.rotation = quat(v),
            }
        }
        p
    }
    pub fn evaluate(&self, animation: &Animation, time: f32) -> Vec<Mat4> {
        let t = if animation.playing { time * animation.speed + animation.offset } else { animation.offset };
        let mut pose = self.pose(animation.clip, t, animation.looping);
        if animation.blend > 0. && animation.clip != animation.blend_clip {
            let b = self.pose(animation.blend_clip, t, animation.looping);
            for (a, b) in pose.iter_mut().zip(b) {
                *a = a.blend(b, animation.blend.clamp(0., 1.));
            }
        }
        self.globals(&pose)
    }
    pub fn palette(&self, skin: usize, node: usize, globals: &[Mat4]) -> Vec<Mat4> {
        let offset = globals[node].inverse();
        let s = &self.skins[skin];
        s.joints.iter().zip(&s.inverse_bind).map(|(&joint, &bind)| offset * globals[joint] * bind).collect()
    }
}

impl Track {
    pub fn insert(&mut self, key: Keyframe) {
        self.keys.retain(|k| (k.time - key.time).abs() > 0.001);
        self.keys.push(key);
        self.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
    }
    pub fn sample(&self, t: f32) -> Option<Keyframe> {
        let first = self.keys.first()?;
        if t <= first.time {
            return Some(first.clone());
        }
        let b = self.keys.partition_point(|k| k.time <= t);
        if b == self.keys.len() {
            return self.keys.last().cloned();
        }
        let (a, d) = (b - 1, (b + 1).min(self.keys.len() - 1));
        let (k0, k1, k2, k3) = (&self.keys[a.saturating_sub(1)], &self.keys[a], &self.keys[b], &self.keys[d]);
        let dt = (k2.time - k1.time).max(1e-5);
        let u = ((t - k1.time) / dt).clamp(0., 1.);
        let u2 = u * u;
        let u3 = u2 * u;
        // A repeated position is an intentional hold. Flatten both adjoining
        // tangents so vehicles do not drift backwards while they are docked.
        let p = k1.transform.position;
        let q = k2.transform.position;
        let m1 = if k0.transform.position == p && a > 0 {
            Vec3::ZERO
        } else {
            (q - k0.transform.position) * dt / (k2.time - k0.time).max(1e-5)
        };
        let m2 = if k3.transform.position == q && d > b {
            Vec3::ZERO
        } else {
            (k3.transform.position - p) * dt / (k3.time - k1.time).max(1e-5)
        };
        let position = if p == q {
            p
        } else {
            p * (2. * u3 - 3. * u2 + 1.) + m1 * (u3 - 2. * u2 + u) + q * (3. * u2 - 2. * u3) + m2 * (u3 - u2)
        };
        let mut transform =
            Transform { position, scale: k1.transform.scale.lerp(k2.transform.scale, u), ..Default::default() };
        if self.target == 0 {
            let wrap = |a: f32, b: f32| a + ((b - a + 180.).rem_euclid(360.) - 180.) * u;
            transform.rotation = Vec3::new(
                wrap(k1.transform.rotation.x, k2.transform.rotation.x),
                wrap(k1.transform.rotation.y, k2.transform.rotation.y),
                wrap(k1.transform.rotation.z, k2.transform.rotation.z),
            );
        } else {
            transform.set_quat(k1.transform.quat().slerp(k2.transform.quat(), u));
        }
        let lens = match (&k1.lens, &k2.lens) {
            (Some(x), Some(y)) => {
                let z = u * u * (3. - 2. * u);
                // Focus moves in diopters, which follows the lens extension.
                let focus = 1. / ((1. - z) / x.focus.max(0.05) + z / y.focus.max(0.05));
                Some(Lens { focus, aperture: x.aperture + (y.aperture - x.aperture) * z })
            }
            _ => k1.lens.clone(),
        };
        Some(Keyframe { time: t, transform, lens, fov: k1.fov + (k2.fov - k1.fov) * u })
    }
}
impl CameraTarget {
    pub fn world_point(&self, entities: &[Entity]) -> Option<Vec3> {
        let mut p = self.point;
        let mut id = self.object;
        for _ in 0..=64 {
            let object = entities.iter().find(|e| e.id == id)?;
            p = object.transform.matrix().transform_point3(p);
            if object.parent == 0 {
                return p.is_finite().then_some(p);
            }
            id = object.parent;
        }
        None
    }

    fn track(&self, cam: &mut Camera, entities: &[Entity]) {
        let Some(point) = self.world_point(entities) else { return };
        let delta = point - cam.position;
        if delta.length_squared() < 0.0025 {
            return;
        }
        if self.aim > 0. {
            let mut target = cam.clone();
            target.aim(point);
            let shortest = (target.yaw - cam.yaw + 180.).rem_euclid(360.) - 180.;
            cam.yaw += shortest * self.aim;
            cam.pitch += (target.pitch - cam.pitch) * self.aim;
        }
        let depth = delta.dot(cam.forward());
        if self.focus && depth > 0.05 {
            let lens = cam.lens.get_or_insert(Lens { focus: depth, aperture: self.aperture });
            lens.focus = (depth + self.bias).clamp(0.05, 10000.);
        }
    }
}
impl Sequence {
    /// Rebuild from the original marks on every seek. This is deliberately
    /// independent of the previous frame, the playback direction and FPS.
    pub fn seek_contacts(&self, time: f32, authored: usize, marks: &mut Vec<Imprint>) {
        marks.truncate(authored);
        let end = self.contacts.partition_point(|c| c.time <= time);
        let room = 32768usize.saturating_sub(marks.len());
        marks.extend(self.contacts[..end].iter().flat_map(|c| &c.marks).take(room).cloned());
    }
    /// Restore persistent marks and just the recent impulses, irrespective
    /// of how the playhead reached this time.
    pub fn seek_surface(&self, time: f32, authored: usize, marks: &mut Vec<Imprint>, touches: &mut Vec<Touch>) {
        self.seek_contacts(time, authored, marks);
        let start = self.contacts.partition_point(|c| c.time <= time - Touch::SECONDS);
        let end = self.contacts.partition_point(|c| c.time <= time);
        touches.clear();
        touches.extend(
            self.contacts[start..end]
                .iter()
                .rev()
                .flat_map(|c| c.marks.iter().rev().map(|m| Touch::new(m, c.time)))
                .take(32),
        );
        touches.reverse();
    }
    pub fn contacts_between(&self, from: f32, to: f32) -> &[ContactEvent] {
        let a = self.contacts.partition_point(|c| c.time < from);
        let b = self.contacts.partition_point(|c| c.time < to);
        &self.contacts[a..b.max(a)]
    }
    pub fn apply(&self, time: f32, cam: &mut Camera, entities: &mut [Entity]) {
        let mut camera_key = false;
        for track in &self.tracks {
            let Some(k) = track.sample(time) else { continue };
            if track.target == 0 {
                camera_key = true;
                cam.position = k.transform.position;
                cam.yaw = k.transform.rotation.y;
                cam.pitch = k.transform.rotation.x.clamp(-89.8, 89.8);
                cam.roll = k.transform.rotation.z;
                cam.fov = k.fov;
                cam.lens = k.lens;
            } else if let Some(e) = entities.iter_mut().find(|e| e.id == track.target) {
                e.transform = k.transform;
            }
        }
        // Re-evaluate from the sampled key each time. Scrubbing backward and
        // rendering isolated frames therefore produce identical aim and focus.
        if camera_key && let Some(subject) = &self.subject {
            subject.track(cam, entities);
        }
    }
}
impl Keyframe {
    pub fn camera(time: f32, c: &Camera) -> Self {
        Self {
            time,
            fov: c.fov,
            lens: c.lens.clone(),
            transform: Transform {
                position: c.position,
                rotation: Vec3::new(c.pitch, c.yaw, c.roll),
                scale: Vec3::ONE,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn samples_step_linear_and_cubic() {
        let mut ch = Channel {
            node: 0,
            property: Property::Translation,
            interpolation: Interpolation::Step,
            times: vec![0., 2.],
            values: vec![Vec4::ZERO, Vec4::ONE],
        };
        assert_eq!(ch.sample(1.9), Vec4::ZERO);
        assert_eq!(ch.sample(2.), Vec4::ONE);
        ch.interpolation = Interpolation::Linear;
        assert_eq!(ch.sample(1.), Vec4::splat(0.5));
        ch.interpolation = Interpolation::Cubic;
        ch.values = vec![Vec4::ZERO, Vec4::ZERO, Vec4::ZERO, Vec4::ZERO, Vec4::ONE, Vec4::ZERO];
        assert_eq!(ch.sample(1.), Vec4::splat(0.5));
    }
    #[test]
    fn camera_uses_short_path_across_north() {
        let mut track = Track::default();
        let mut camera = Camera { yaw: 350., ..Default::default() };
        track.insert(Keyframe::camera(0., &camera));
        camera.yaw = 10.;
        track.insert(Keyframe::camera(2., &camera));
        assert!((track.sample(1.).unwrap().transform.rotation.y - 360.).abs() < 0.001);
    }
}
