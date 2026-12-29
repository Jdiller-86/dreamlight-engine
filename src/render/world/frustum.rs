//! Conservative clip volumes for the camera and directional light.
//! A caster can be off screen while its shadow lands in the image.
use super::*;

// Upper bounds on the movement the shadow cache permits between redraws.
pub(in crate::render) const TURN: f32 = 0.043;
pub(in crate::render) const MOTION: [f32; 3] = [0.035, 0.025, 0.035];

// Test four planes per vector. Zero-filled lanes always accept a box.
#[derive(Clone, Copy, Default)]
struct Planes {
    x: Vec4,
    y: Vec4,
    z: Vec4,
    w: Vec4,
}
impl Planes {
    #[inline]
    fn distances(self, p: Vec3, h: Vec3) -> (Vec4, Vec4) {
        let s = self.x * p.x + self.y * p.y + self.z * p.z + self.w;
        let r = self.x.abs() * h.x + self.y.abs() * h.y + self.z.abs() * h.z;
        (s, r)
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Frustum {
    // Six clip planes and up to nine support planes for the swept volume.
    groups: [Planes; 4],
    count: usize,
}
impl Frustum {
    pub(super) fn new(m: Mat4) -> Self {
        let [x, y, z, w] = m.transpose().to_cols_array_2d().map(Vec4::from);
        let mut f = Self::default();
        for v in [w + x, w - x, w + y, w - y, z, w - z] {
            f.push(v);
        }
        f
    }
    pub(super) fn push(&mut self, plane: Vec4) {
        let i = self.count % 4;
        let pack = &mut self.groups[self.count / 4];
        pack.x[i] = plane.x;
        pack.y[i] = plane.y;
        pack.z[i] = plane.z;
        pack.w[i] = plane.w;
        self.count += 1;
    }
    fn limit(&mut self, cam: &Camera, sun: Vec3, aspect: f32, distance: f32, guard: f32) {
        let f = cam.forward();
        let h = (0.5 * cam.fov.clamp(5., 145.).to_radians()).tan();
        let x = f * (aspect * h);
        let y = f * h;
        let r = cam.right();
        let u = cam.up();
        // Each inequality is n.(p - eye) + d >= 0. The far plane truncates
        // the receiver pyramid only. The caster can be much further away.
        let hull = [
            (x - r).extend(0.),
            (x + r).extend(0.),
            (y - u).extend(0.),
            (y + u).extend(0.),
            (-f).extend(distance),
        ];
        let mut push = |p: Vec4| {
            let n = p.truncate();
            if n.length_squared() < 1.0e-9 {
                return;
            }
            self.push(n.extend(p.w - n.dot(cam.position) + guard * n.length()));
        };
        // Extrude every receiver toward the sun. A plane that faces the
        // light already contains this extrusion. At a silhouette, combine
        // opposing planes with positive weights to eliminate the ray length.
        for a in hull {
            let v = a.truncate().dot(sun);
            if v < 0. {
                continue;
            }
            push(a);
            for b in hull {
                let w = b.truncate().dot(sun);
                if w < 0. && v > 0. {
                    push(b * v - a * w);
                }
            }
        }
    }
    #[inline]
    pub(super) fn contains(&self, center: Vec3, half: Vec3) -> bool {
        self.groups[..self.count.div_ceil(4)].iter().all(|g| {
            let (s, r) = g.distances(center, half);
            s.cmpge(-r).all()
        })
    }
    #[inline]
    fn covers(&self, center: Vec3, half: Vec3) -> Option<bool> {
        let mut inside = true;
        for g in &self.groups[..self.count.div_ceil(4)] {
            let (s, r) = g.distances(center, half);
            if s.cmplt(-r).any() {
                return None;
            }
            inside &= s.cmpge(r).all();
        }
        Some(inside)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Passes {
    pub any: u16,
    pub full: u16,
}
impl Passes {
    pub const ALL: Self = Self { any: u16::MAX, full: 0 };
}
impl DrawList {
    pub(in crate::render) fn shadow_windows(
        &mut self,
        side: u32,
        matrices: [Mat4; 3],
        patches: [Option<crate::render::shadow_window::Window>; 3],
    ) {
        self.patches = patches;
        for i in 0..3 {
            if self.update[i] {
                if let Some(window) = patches[i] {
                    self.frusta[i + 1] = Frustum::new(window.crop(side) * matrices[i]);
                    self.stats.shadow_pixels += window.pixels() as u64;
                    self.stats.shadow_patches += 1;
                } else {
                    self.stats.shadow_pixels += (side * side) as u64;
                }
            }
        }
    }
    pub(in crate::render) fn limit_shadows(&mut self, cam: &Camera, env: &Environment, splits: [f32; 3]) {
        let [w, h] = self.stats.size.map(|x| x as f32);
        let sun = env.to_sun();
        for i in 0..3 {
            if !self.update[i] || self.patches[i].is_some() {
                continue;
            }
            // The water and view-space light paths can read the outer map
            // beyond the last transition. Use the full camera range on water.
            let distance = if i == 2 {
                if env.water { cam.far.max(splits[i]) } else { splits[i].max(70.) }
            } else {
                splits[i]
            };
            // Account for cache reuse, sub-pixel projection jitter and the
            // full PCSS search disc, normal bias and bilinear footprint.
            let jitter = 1.5 * (0.5 * cam.fov.clamp(5., 145.).to_radians()).tan() / h;
            let guard = (TURN + jitter) * distance + MOTION[i] * splits[i] + 21. * self.shadow_texel[i] + 0.013;
            self.frusta[i + 1].limit(cam, sun, w / h, distance, guard);
        }
    }
    pub(super) fn passes(&self, center: Vec3, half: Vec3, shadows: bool) -> Passes {
        let mut hit = Passes { any: 0, full: 0 };
        for (i, frustum) in self.frusta[..self.views()].iter().enumerate() {
            if i > 0 && (!shadows || self.active_passes & (1 << i) == 0) {
                continue;
            }
            if let Some(inside) = frustum.covers(center, half) {
                if i >= 4 {
                    let face = &self.local[i - 4];
                    if ((center - face.origin).abs() - half).max(Vec3::ZERO).length_squared()
                        > face.range * face.range
                    {
                        continue;
                    }
                }
                hit.any |= 1u16 << i;
                hit.full |= u16::from(inside) << i;
            }
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;
    #[test]
    fn grouped_planes_match_scalar_classification() {
        let mut rng = crate::terrain::Rng(75231);
        let mut planes = vec![];
        let mut f = Frustum::default();
        for _ in 0..15 {
            let p = rng.sphere().extend(rng.range(-3., 6.));
            f.push(p);
            planes.push(p);
            for _ in 0..200 {
                let center = rng.sphere() * rng.range(0., 7.);
                let half = rng.sphere().abs() * rng.range(0., 4.);
                let mut expected = Some(true);
                for p in &planes {
                    let d = p.truncate().dot(center) + p.w;
                    let r = p.truncate().abs().dot(half);
                    if d < -r {
                        expected = None;
                        break;
                    }
                    if d < r {
                        expected = Some(false);
                    }
                }
                assert_eq!(expected, f.covers(center, half));
                assert_eq!(expected.is_some(), f.contains(center, half));
            }
        }
    }
    #[test]
    fn visible_receivers_keep_occluders_for_all_sun_directions() {
        let mut r = crate::terrain::Rng(9043);
        for _ in 0..64 {
            let cam = Camera {
                position: Vec3::new(8., 3., -14.),
                yaw: r.range(0., 360.),
                roll: r.range(-180., 180.),
                pitch: r.range(-88., 88.),
                fov: r.range(15., 138.),
                ..Default::default()
            };
            let env = Environment {
                sun_altitude: r.range(0., 90.),
                sun_azimuth: r.range(0., 360.),
                ..Default::default()
            };
            let sun = env.to_sun();
            let aspect = r.range(0.6, 2.8);
            // Test the swept planes separately from the orthographic bounds.
            let mut volume = Frustum::default();
            let guard = 1.42;
            volume.limit(&cam, sun, aspect, 70., guard);
            for y in 0..=6 {
                for x in 0..=6 {
                    let dir = cam.ray(Vec2::new(x as f32, y as f32) / 6., aspect);
                    for d in [0.02, 27., 70.] {
                        let receiver = cam.position + dir * d;
                        for t in [0., 3., 162.] {
                            let p = receiver + sun * t + Vec3::Z * (guard - 0.001);
                            assert!(volume.contains(p, Vec3::splat(0.0001)), "{cam:?} at {p:?}");
                            assert!(volume.covers(p + Vec3::X, Vec3::ONE).is_some());
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn off_camera_trees_are_kept_only_on_the_lit_side() {
        let cam = Camera { position: Vec3::ZERO, pitch: 0., ..Default::default() };
        let mut v = Frustum::default();
        v.limit(&cam, Vec3::X, 1., 10., 0.1);
        assert!(v.contains(Vec3::new(25., 0., -4.), Vec3::ONE));
        assert!(!v.contains(Vec3::new(-25., 0., -4.), Vec3::ONE));
        assert!(!v.contains(Vec3::new(0., 0., 12.), Vec3::ONE));
        assert!(!v.contains(Vec3::new(0., 0., -12.), Vec3::ONE));
    }
}
