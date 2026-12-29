//! Soil contact in world space. The analytic sole, paw and scuff profiles are
//! evaluated only in the texels that a new or edited impression can touch.
//! Page gutters use the same world samples on both sides of every boundary.
use super::{Field, noise, smooth};
use crate::scene::{Imprint, Print, SoilResponse};
use glam::{IVec2, UVec2, Vec2};

pub const RESOLUTION: usize = 256;
pub const BORDER: usize = 3;
pub const EXTENT: usize = RESOLUTION + 2 * BORDER;
pub const METRES: f32 = 1. / RESOLUTION as f32;
const MAX_SINK: f32 = 0.044;

#[derive(Clone, PartialEq)]
pub struct Stamp {
    pub mark: Imprint,
    pub depth: f32,
}
impl Stamp {
    pub fn on(mark: &Imprint, field: &Field, soil: &SoilResponse) -> Option<Self> {
        if !field.contains(mark.center) {
            return None;
        }
        let s = field.sample(mark.center);
        let depth = soil.depth(s.weights, s.wetness) * mark.pressure;
        if depth < 0.0001 {
            return None;
        }
        Some(Self { mark: mark.clone(), depth: depth.min(0.041) })
    }
    pub fn radius(&self) -> f32 {
        Self::extent(&self.mark)
    }
    pub(crate) fn extent(mark: &Imprint) -> f32 {
        mark.length * 0.66 + (BORDER + 1) as f32 * METRES
    }
}

fn oval(p: Vec2, x: f32, y: f32, w: f32, h: f32) -> f32 {
    (1. - ((p - Vec2::new(x, y)) / Vec2::new(w, h)).length()) * w.min(h)
}
fn tread(t: f32) -> f32 {
    (t + 0.5).rem_euclid(1.) - 0.5
}

// Positive inside the silhouette. Coordinates are in shoe lengths and
// +Y points toward the toe. Mirror the arch and toe box for the other foot.
fn boot(mut p: Vec2, right: bool) -> (f32, f32) {
    if right {
        p.x = -p.x;
    }
    let toe = oval(p, 0.014, 0.211, 0.179, 0.284);
    let heel = oval(p, -0.009, -0.326, 0.143, 0.168);
    let bridge = oval(p, -0.047, -0.074, 0.107, 0.313);
    let edge = toe.max(heel).max(bridge);
    let q = p.x.abs();
    let side = smooth(0.092, 0.119, q);
    let arch = smooth(-0.19, -0.11, p.y) * (1. - smooth(-0.11, -0.02, p.y));
    // Broken chevrons on the forefoot, short transverse bars on the heel
    // and independently phased perimeter lugs separated by drainage slots.
    let line = if p.y < -0.12 { p.y + 0.161 * q } else { p.y - 0.515 * q };
    let strip = tread(line * 12.7).abs();
    let bar = 1. - smooth(0.18, 0.38, strip);
    let lugs = 1. - smooth(0.22, 0.41, tread((p.y + p.x.signum() * 0.017) * 10.4).abs());
    let split = (1. - smooth(0.005, 0.019, (q - 0.087).abs())) * 0.63;
    let crown = (0.27 + 0.73 * (bar + (lugs - bar) * side)) * (1. - split);
    let load = 0.83 + 0.17 * smooth(0.05, 0.29, p.y.abs());
    (edge, (0.22 + 0.78 * crown) * load * (1. - 0.81 * arch))
}

pub fn profile(kind: Print, p: Vec2) -> (f32, f32) {
    match kind {
        Print::Left | Print::Right => boot(p, kind == Print::Right),
        Print::Hoof => {
            let x = p.x.abs() + p.y * 0.077;
            let toe = oval(Vec2::new(x, p.y), 0.184, 0.079, 0.163, 0.398);
            let spur = oval(Vec2::new(p.x.abs(), p.y), 0.255, -0.351, 0.064, 0.078);
            (toe.max(spur), 0.57 + 0.43 * smooth(-0.18, 0.37, p.y))
        }
        Print::Paw => {
            let x = p.x.abs();
            let a = oval(p, 0., -0.165, 0.256, 0.21);
            let b = oval(Vec2::new(x, p.y), 0.149, -0.303, 0.173, 0.121);
            let c = oval(Vec2::new(x, p.y), 0.11, 0.259, 0.096, 0.166);
            // Position of the outer toe pad in normalized paw coordinates.
            #[allow(clippy::approx_constant)]
            let d = oval(Vec2::new(x, p.y), 0.318, 0.111, 0.093, 0.144);
            (a.max(b).max(c).max(d), 0.81 + 0.18 * smooth(-0.3, 0.26, p.y))
        }
        Print::Scuff => {
            let dist = oval(p, 0., 0., 0.234, 0.48);
            let groove = tread((p.x + p.y * p.y * 0.157) * 14.).abs();
            (dist, (0.78 - 0.37 * p.y - 0.84 * groove) * smooth(-0.02, 0.23, dist))
        }
        Print::Pad => {
            // Six radial treads around a recessed central plug.
            let q = p.abs();
            let a = Vec2::new(q.dot(Vec2::new(0.5, 0.8660254)), q.dot(Vec2::new(-0.8660254, 0.5)).abs());
            let w = if q.x > a.x { q } else { a };
            let block = (Vec2::new(0.145, 0.118) - (w - Vec2::new(0.333, 0.)).abs()).min_element();
            let hub = 0.215 - p.length();
            let lug = block.max(hub);
            let cut = smooth(0.005, 0.028, (w.x - 0.346).abs());
            (lug, if hub > block { 0.54 } else { 0.65 + 0.35 * cut })
        }
        Print::Impact => {
            let d = 0.463 - p.length();
            (d, smooth(-0.03, 0.33, d))
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Area {
    pub lo: UVec2,
    pub hi: UVec2,
}
impl Area {
    pub const FULL: Self = Self { lo: UVec2::ZERO, hi: UVec2::splat(EXTENT as u32) };
    pub fn size(self) -> UVec2 {
        self.hi - self.lo
    }
    fn grow(self) -> Self {
        Self { lo: self.lo.saturating_sub(UVec2::ONE), hi: (self.hi + 1).min(Self::FULL.hi) }
    }
    /// The common prefix and suffix can still contribute to the final
    /// pressure. Only the changed strokes can increase the region of influence.
    pub fn changes(key: IVec2, old: &[Stamp], new: &[Stamp]) -> Option<Self> {
        let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let (a, b) = (&old[prefix..], &new[prefix..]);
        let suffix = a.iter().rev().zip(b.iter().rev()).take_while(|(a, b)| a == b).count();
        let mut lo = Self::FULL.hi;
        let mut hi = UVec2::ZERO;
        for mark in a[..a.len() - suffix].iter().chain(&b[..b.len() - suffix]) {
            let r = mark.bounds(key);
            lo = lo.min(r.lo);
            hi = hi.max(r.hi);
        }
        lo.cmplt(hi).all().then(|| Self { lo, hi }.grow())
    }
}
fn origin(key: IVec2) -> Vec2 {
    key.as_vec2() - Vec2::splat((BORDER as f32 - 0.5) * METRES)
}
impl Stamp {
    fn bounds(&self, key: IVec2) -> Area {
        let local = self.mark.center - origin(key);
        let span = self.radius();
        let limit = Vec2::splat(EXTENT as f32);
        Area {
            lo: ((local - span) / METRES).floor().clamp(Vec2::ZERO, limit).as_uvec2(),
            hi: ((local + span) / METRES).ceil().clamp(Vec2::ZERO, limit).as_uvec2(),
        }
    }
}
// A separate, optional two-channel layer captures rigid pad support. Premultiply
// the signed distance by coverage so the neutral clear texels never pull a
// bilinear sample toward the undeformed triangle at the edge of the footprint.
pub(crate) fn bearing_patch(key: IVec2, marks: &[Stamp], area: Area, terrain: &Field) -> Vec<[u8; 2]> {
    let origin = origin(key);
    let size = area.size();
    let mut pixels = vec![[128, 0]; size.element_product() as usize];
    for stamp in marks {
        let m = &stamp.mark;
        let Some(bed) = m.bearing else { continue };
        let rect = stamp.bounds(key);
        let lo = rect.lo.max(area.lo);
        let hi = rect.hi.min(area.hi);
        let gradient = Vec2::new(bed.x, bed.z);
        let shear = gradient / (1. + (1. + gradient.length_squared()).sqrt());
        let right = Vec2::from_angle(m.yaw.to_radians());
        let forward = Vec2::new(right.y, -right.x);
        for y in lo.y..hi.y {
            for x in lo.x..hi.x {
                let p = origin + Vec2::new(x as f32, y as f32) * METRES;
                let d = p - m.center;
                let dy = gradient.dot(d);
                // Inverse of rotating the flat pad onto the supporting slope.
                let q = (d + shear * dy) / m.length;
                if q.length_squared() > 0.395 {
                    continue;
                }
                let (edge, _) = profile(m.kind, Vec2::new(q.dot(right), q.dot(forward)));
                let cover = smooth(-0.126, -0.047, edge);
                if cover <= 0. {
                    continue;
                }
                let recess =
                    if m.kind == Print::Pad { 0.0018 * (1. - smooth(0.18, 0.27, q.length())) } else { 0. };
                let clearance = recess + 0.009 * (1. - smooth(-0.083, -0.031, edge));
                let delta = (bed.y + dy + clearance - 0.00118 - terrain.height(p)).clamp(-0.088, 0.088);
                let out = &mut pixels[((y - area.lo.y) * size.x + (x - area.lo.x)) as usize];
                let old = (out[0] as f32 - 128.) / 127.;
                let alpha = out[1] as f32 / 255.;
                let h = old * (1. - cover) + delta / 0.088 * cover;
                *out = [(128. + 127. * h).round() as u8, (255. * (alpha * (1. - cover) + cover)).round() as u8];
            }
        }
    }
    pixels
}

pub fn raster(key: IVec2, marks: &[Stamp]) -> Vec<[u8; 4]> {
    patch(key, marks, Area::FULL)
}
/// Grow the scratch field by a second texel for the central differences.
/// Sampling in page coordinates keeps every byte equal to a full rebuild.
pub(crate) fn patch(key: IVec2, marks: &[Stamp], area: Area) -> Vec<[u8; 4]> {
    let origin = origin(key);
    let work = area.grow();
    let stride = work.size().x as usize;
    let cell = |x: usize, y: usize| (y - work.lo.y as usize) * stride + (x - work.lo.x as usize);
    let mut field = vec![Vec2::ZERO; stride * work.size().y as usize];
    for stamp in marks {
        let m = &stamp.mark;
        let rect = stamp.bounds(key);
        let lo = rect.lo.max(work.lo);
        let hi = rect.hi.min(work.hi);
        let a = m.yaw.to_radians();
        let fwd = Vec2::new(a.sin(), -a.cos());
        let right = Vec2::new(-fwd.y, fwd.x);
        let width = (METRES / m.length).max(0.015);
        let edge_width = if m.kind == Print::Impact { 0.132 } else { 0.05 };
        for y in lo.y as usize..hi.y as usize {
            for x in lo.x as usize..hi.x as usize {
                let world = origin + Vec2::new(x as f32, y as f32) * METRES;
                let q = (world - m.center) / m.length;
                if q.length_squared() > 0.41 {
                    continue;
                }
                let local = Vec2::new(q.dot(right), q.dot(fwd));
                let grit = noise(world * 77.3, 947) - 0.5;
                let fine = noise(world * 216.5, 127) - 0.5;
                let (edge, pressure) = profile(m.kind, local + Vec2::new(grit * 0.012, fine * 0.013));
                let d = edge + grit * 0.034 + fine * 0.018;
                if d < -edge_width - width {
                    continue;
                }
                let boot = matches!(m.kind, Print::Left | Print::Right);
                let core = smooth(-width * 1.44, width * 1.92 + if boot { 0.038 } else { 0.006 }, d);
                let weight = (pressure * (1. + grit * 0.37 + fine * 0.18)).clamp(0., 1.);
                let rim = (1. - core)
                    * smooth(-edge_width - width, -width * 0.61, d)
                    * (0.12 + grit * 0.132 + fine * 0.11);
                let at = &mut field[cell(x, y)];
                // The shoe can sink well into mud, but the depth difference
                // between a tread block and its groove stops at the lug height.
                let sink = if boot {
                    let sole = 0.746 + 0.083 * grit + 0.053 * fine;
                    let lug = (weight - 0.54) * (stamp.depth * 0.91).min(0.0041);
                    core * (stamp.depth * sole + lug).max(0.)
                } else {
                    core * weight * stamp.depth
                };
                // Repeated pressure compacts loose material toward a limit.
                // A new rim may not raise a previously compressed patch.
                if sink > 0. {
                    let strong = at.x.min(-sink);
                    let weak = at.x.min(0.).max(-sink);
                    at.x = (strong + 0.24 * weak).max(-MAX_SINK);
                } else if at.x >= 0. {
                    at.x = at.x.max(stamp.depth * rim);
                }
                let k = core * (0.36 + weight * 0.64) * (1. - (-stamp.depth * 112.).exp());
                at.y += (1. - at.y) * k;
            }
        }
    }
    let mut pixels = vec![[128, 128, 128, 0]; area.size().element_product() as usize];
    let encode = |x: f32| (128. + 127. * x.clamp(-1., 1.)).round() as u8;
    for y in (area.lo.y as usize).max(1)..(area.hi.y as usize).min(EXTENT - 1) {
        for x in (area.lo.x as usize).max(1)..(area.hi.x as usize).min(EXTENT - 1) {
            let i = cell(x, y);
            let h = field[i];
            let slope = Vec2::new(field[i + 1].x - field[i - 1].x, field[i + stride].x - field[i - stride].x)
                / (2. * METRES);
            pixels[(y - area.lo.y as usize) * area.size().x as usize + x - area.lo.x as usize] = [
                encode(h.x / MAX_SINK),
                encode(slope.x / 3.),
                encode(slope.y / 3.),
                (h.y * 255.).round() as u8,
            ];
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn track_across_negative_coordinates_has_identical_gutters() {
        let stamp = Stamp {
            mark: Imprint { center: Vec2::new(0., 0.42), yaw: 53., ..Default::default() },
            depth: 0.024,
        };
        let a = raster(IVec2::NEG_X, std::slice::from_ref(&stamp));
        let b = raster(IVec2::ZERO, &[stamp]);
        let mut contact = 0;
        for y in BORDER..EXTENT - BORDER {
            for x in 1..BORDER * 2 - 1 {
                let n = y * EXTENT + x;
                assert_eq!(a[n + RESOLUTION], b[n]);
                contact += usize::from(b[n][0] < 127);
            }
        }
        assert!(contact > 80);
    }
    #[test]
    fn tracks_have_tread_and_rims_and_do_not_sink_indefinitely() {
        for &kind in Print::ALL {
            let s =
                Stamp { mark: Imprint { kind, center: Vec2::splat(0.5), ..Default::default() }, depth: 0.024 };
            let p = raster(IVec2::ZERO, std::slice::from_ref(&s));
            let many = raster(IVec2::ZERO, &vec![s; 40]);
            let low = |p: &[[u8; 4]]| p.iter().map(|v| v[0]).min().unwrap();
            assert!(low(&p) < 116 && low(&many) <= low(&p) && low(&many) > 0, "{kind:?}");
            assert!(p.iter().any(|c| c[0] > 128), "{kind:?}");
            assert!(p.iter().any(|c| c[3] > 42));
        }
    }
    #[test]
    fn incremental_crop_matches_full_rebuild_after_insert_edit_reorder_and_erase() {
        for key in [IVec2::NEG_X, IVec2::ZERO] {
            let mut old = Vec::<Stamp>::new();
            let mut original = raster(key, &old);
            let mut path = Vec::<Stamp>::new();
            for (i, &kind) in Print::ALL.iter().enumerate() {
                path.push(Stamp {
                    mark: Imprint {
                        kind,
                        center: Vec2::new(i as f32 * 0.022 - 0.08, 0.33 + i as f32 * 0.067),
                        yaw: i as f32 * 21. - 70.,
                        length: 0.172,
                        ..Default::default()
                    },
                    depth: 0.007 + 0.005 * i as f32,
                });
            }
            let mut cases: Vec<_> = (1..=path.len()).map(|n| path[..n].to_vec()).collect();
            path.swap(0, 3);
            cases.push(path.clone());
            path[2].mark.center = Vec2::new(-0.033, 0.);
            cases.push(path.clone());
            path[2].mark.center = Vec2::new(0.12, 1.);
            cases.push(path.clone());
            path.remove(1);
            cases.push(path.clone());
            cases.push(path);
            cases.push(vec![]);
            for new in cases {
                if let Some(region) = Area::changes(key, &old, &new) {
                    let bytes = patch(key, &new, region);
                    let width = region.size().x as usize;
                    for (row, src) in bytes.chunks_exact(width).enumerate() {
                        let start = (region.lo.y as usize + row) * EXTENT + region.lo.x as usize;
                        original[start..start + width].copy_from_slice(src);
                    }
                }
                let whole = raster(key, &new);
                assert!(
                    original == whole,
                    "first mismatch {:?}",
                    original.iter().zip(whole).position(|(a, b)| *a != b)
                );
                old = new;
            }
        }
    }
    #[test]
    fn mirror_preserves_the_arch() {
        for x in -20..20 {
            for y in -48..48 {
                let p = Vec2::new(x as f32, y as f32) * 0.01;
                assert_eq!(boot(p, false), boot(Vec2::new(-p.x, p.y), true));
            }
        }
    }
}
