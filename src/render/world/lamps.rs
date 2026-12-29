//! A shared perspective shadow atlas. A spot occupies one tile and a
//! point requires a complete set of six. All faces see the same animated
//! and displaced geometry as the camera and the directional light.
use super::*;
use glam::camera::rh::{proj::directx, view};

pub(in crate::render) const MAX_FACES: usize = 12;
pub(in crate::render) const VIEWS: usize = MAX_FACES + 4;
const BORDER: f32 = 4.;

#[derive(Clone, Copy)]
pub(in crate::render) struct Face {
    pub vp: Mat4,
    pub tile: [u32; 3],
    pub origin: Vec3,
    pub pitch: f32,
    pub range: f32,
}

fn cube(side: usize) -> (Vec3, Vec3) {
    // Matches the largest-axis selection in common.wgsl.
    let forward = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z][side];
    (forward, if forward.y == 0. { Vec3::Y } else { Vec3::Z })
}

impl Resources {
    pub(super) fn lamps(&self, scene: &Scene, poses: &HashMap<Id, Pose>, list: &mut DrawList, time: f32) {
        let mut requests = Vec::new();
        for e in &scene.entities {
            let Some(l) = &e.light else { continue };
            let Some(&pose) = poses.get(&e.id) else { continue };
            if list.solo_light.is_some_and(|id| id != e.id)
                || !pose.active
                || !pose.visible
                || (self.hide_scatter && e.scatter.is_some())
                || !list.frusta[0].contains(pose.position(), Vec3::splat(l.range))
            {
                continue;
            }
            let direction = pose.model.transform_vector3(Vec3::NEG_Z).normalize_or(Vec3::NEG_Z);
            let sideways = pose.model.transform_vector3(Vec3::X);
            let right = (sideways - direction * direction.dot(sideways))
                .normalize_or(direction.any_orthonormal_vector());
            let cone = if l.kind == LightKind::Point { -2. } else { (0.5 * l.angle.to_radians()).cos() };
            let intensity = l.intensity
                * (1.
                    + l.flicker
                        * ((time * 23.4).sin() * 0.5 + (time * 47.).cos() * 0.3 + (time * 81.).sin() * 0.2));
            if l.cast_shadows && l.intensity > 0. && list.lamp_pixels > 0 {
                // Rank by apparent influence, using entity ID for stable ties.
                // Flicker must never move a light into or out of the atlas.
                let influence = list.eye.distance_squared(pose.position()) / l.range.powi(2).max(1e-8);
                requests.push((influence, e.id, list.lights.len(), l.kind, l.angle));
            }
            list.stats.light_usage.push(LightUse {
                id: e.id,
                position: pose.position(),
                range: l.range,
                ..Default::default()
            });
            list.lights.push(Lamp {
                position: pose.position().extend(l.range).into(),
                color: l.color.extend(intensity).into(),
                direction: direction.extend(cone).into(),
                right: right.extend(self.webs.layer(&l.profile)).into(),
                shadow: [-1., 0., 0., 0.],
            });
        }
        list.stats.lights = list.lights.len() as u32;
        if requests.is_empty() {
            list.atlas.discard();
            return;
        }
        requests.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut count = 0;
        requests.retain(|item| {
            let n = if item.3 == LightKind::Point { 6 } else { 1 };
            if count + n > MAX_FACES {
                list.stats.unshadowed_lamps += 1;
                list.stats.light_usage[item.2].over_budget = true;
                return false;
            }
            count += n;
            true
        });
        requests.sort_unstable_by_key(|item| item.1);
        list.atlas.truncate(count);
        let columns = (count as f32).sqrt().ceil().max(2.) as u32;
        let size = list.lamp_pixels / columns;
        let guard = size as f32 / (size as f32 - 2. * BORDER);
        for (_, id, index, kind, angle) in requests {
            let lamp = &mut list.lights[index];
            let origin = Vec3::from_slice(&lamp.position);
            let range = lamp.position[3];
            let point = kind == LightKind::Point;
            list.stats.light_usage[index].side = size;
            list.stats.light_usage[index].faces = if point { 6 } else { 1 };
            let tangent = if point { 1. } else { (angle.clamp(1., 175.).to_radians() * 0.5).tan() };
            let pitch = 2. * guard * tangent / size as f32;
            let near = (range * 0.003).clamp(0.001, 0.04).min(range * 0.125);
            let p = directx::perspective(2. * (guard * tangent).atan(), 1., near, range);
            lamp.shadow = [list.local.len() as f32, pitch, near, 0.];
            for side in 0..if point { 6 } else { 1 } {
                let (forward, up) = if point {
                    cube(side)
                } else {
                    let f = Vec3::from_slice(&lamp.direction);
                    (f, Vec3::from_slice(&lamp.right).cross(f).normalize())
                };
                let vp = p * view::look_to_mat4(origin, forward, up);
                let i = list.local.len();
                let tile = [i as u32 % columns * size, i as u32 / columns * size, size];
                let mut frustum = Frustum::new(vp);
                let mut slopes = [0.; 8];
                if !point {
                    // Keep room for the receiver's normal offset, the 4-tap
                    // shadow kernel and the full footprint of bilinear PCF.
                    let padding = pitch * 7. * (1. + tangent * tangent);
                    let right = forward.cross(up);
                    slopes = self.webs.bounds(lamp.right[3], tangent);
                    for (axis, slope) in photometry::AXES.into_iter().zip(slopes) {
                        let bound = slope + padding;
                        if bound < tangent * guard * (axis.x.abs() + axis.y.abs()) {
                            let n = forward * bound - right * axis.x - up * axis.y;
                            frustum.push(n.extend(-n.dot(origin)));
                        }
                    }
                }
                list.frusta[i + 4] = frustum;
                let projection = atlas::Projection { id, matrix: vp, tile, slopes, range };
                if list.atlas.refresh(i, projection, origin, &frustum, list.eye, list.zoom) {
                    list.active_passes |= 1 << (i + 4);
                    list.stats.shadow_pixels += u64::from(size).pow(2);
                } else {
                    list.stats.light_usage[index].reused += 1;
                    list.stats.reused_faces += 1;
                }
                list.local.push(Face { vp, tile, origin, pitch, range });
                list.stats.local_faces += 1;
            }
        }
    }
}

impl DrawList {
    pub(super) fn views(&self) -> usize {
        4 + self.local.len()
    }
    pub(super) fn visible_in(&self, pass: usize, center: Vec3, half: Vec3) -> bool {
        if pass >= 4 {
            let face = &self.local[pass - 4];
            let delta = (center - face.origin).abs() - half;
            if delta.max(Vec3::ZERO).length_squared() > face.range * face.range {
                return false;
            }
        }
        self.frusta[pass].contains(center, half)
    }
}
