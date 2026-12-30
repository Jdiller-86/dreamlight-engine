//! Mature evergreens keep the same branch hierarchy across distances.
//! Each shoot owns its randomness, so edits to foliage do not re-roll a tree.
use super::{
    spray,
    sweep::{Knot, Shoot, sweep},
    *,
};
use crate::terrain::hash;

struct Crown<'a> {
    species: &'a Species,
    wood: Geometry,
    foliage: &'a mut Geometry,
    scale: f32,
}

impl Crown<'_> {
    fn bough(&mut self, start: Vec3, heading: f32, length: f32, level: f32, seed: u32) {
        let spec = self.species;
        let mut r = Rng(seed);
        let outward = Vec3::new(heading.cos(), 0., heading.sin());
        let side = outward.cross(Vec3::Y);
        let drop = spec.droop * r.range(0.39, 1.47) - r.range(-0.11, 0.31);
        let rise = r.range(0.14, 0.64);
        let mut age = Rng(hash(seed ^ 0xb2fa701c));
        let shoulder = age.range(0.18, 0.53);
        // Old boughs sag under their distal load. Upturned leaders and the
        // youngest growth reach for the light in the openings above them.
        let spire =
            if spec.form == TreeForm::Redwood && age.unit() < 0.115 { age.range(0.8, 1.51) } else { 0. };
        let load = (1. - level) * spec.droop * age.range(0.38, 1.14);
        let lift = spire + level * 0.48;
        let bend = r.range(-0.36, 0.36);
        let radius = (length * r.range(0.015, 0.031)).clamp(0.004, 0.17);
        let sections = ((length / self.scale * 2.67).round() as usize).clamp(4, 18);
        let bark = Vec3::new(0.75, 0.68, 0.61) * r.range(0.81, 1.14);
        let tone = Vec3::new(0.81, 0.93, 0.59) * r.range(0.74, 1.11);
        let mut knots = Vec::with_capacity(sections + 1);
        let mut p = start;
        let mut guide = (outward - drop * Vec3::Y).normalize_or(outward);
        for i in 0..=sections {
            let t = i as f32 / sections as f32;
            if i > 0 {
                let kick = lift * smooth(shoulder, 0.88, t);
                let sag = load * (t * PI).sin();
                let dir = (outward + side * (2. * bend * t) + Vec3::Y * (rise * 2. * t - drop + kick - sag))
                    .normalize_or(outward);
                guide = (guide.lerp(dir, 0.74) + r.sphere() * (0.165 * spec.crookedness)).normalize_or(dir);
                p += guide * (length / sections as f32) * r.range(0.83, 1.21);
            }
            let w = radius * (1.037 - t).powf(1.06) * if i == 0 { 1.55 } else { 1. };
            knots.push(Knot::new(p, w, t * t * 0.46));
        }
        for i in 1..=sections {
            let t = i as f32 / sections as f32;
            let tangent = (knots[i].p - knots[i - 1].p).normalize_or(outward);
            for sign in 0..2 {
                let mut q = Rng(hash(seed ^ 0x774a5813 ^ (i as u32 * 2 + sign)));
                if t < 0.12 || q.unit() > spec.ramification * 1.12 || (i == sections && sign == 1) {
                    continue;
                }
                let span = (length * (1. - t) * q.range(0.18, 0.38) + self.scale * 0.3).min(self.scale * 1.52);
                let horizontal = if sign == 0 { 1. } else { -1. };
                let dir = (tangent * q.range(0.27, 0.92)
                    + horizontal * side * q.range(0.54, 1.14)
                    + Vec3::Y * q.range(-0.67, 0.36))
                .normalize_or(side);
                knots[i].joint = true;
                let base = knots[i];
                let end = base.p + (dir - Vec3::Y * load * 0.51) * span * 0.87;
                let reach = self.scale * spec.spray_size;
                let root = Knot { radius: (base.radius * 0.46).max(0.003 * self.scale), ..base };
                let tip = Knot::new(end, (root.radius * 0.13).max(0.001), root.flexibility * 0.47 + 0.58);
                let spread = tangent * q.range(-0.46, 0.52) + Vec3::Y * q.range(-0.97, 0.77);
                let length = (span * 0.75 + self.scale * 0.31) * spec.spray_size;
                // Curve the longer shoots, retaining the elbow at all distances
                // so a suspended spray never loses its support as the LOD changes.
                let pendant = span > self.scale * 0.89;
                let elbow = Knot {
                    p: root.p.lerp(tip.p, 0.48) + (tangent * 0.042 + Vec3::Y * (0.043 + load * 0.19)) * span,
                    radius: root.radius * 0.57,
                    flexibility: root.flexibility * 0.6 + tip.flexibility * 0.4,
                    joint: true,
                };
                let carrier = [root, elbow, tip];
                let short = [root, tip];
                sweep(
                    &mut self.wood,
                    if pendant { &carrier } else { &short },
                    Shoot::Carrier,
                    bark,
                    q.circle(),
                    false,
                );
                if q.unit() >= spec.density * 1.08 {
                    continue;
                }
                let mut leaves = Rng(q.0 ^ 0x27fbef26);
                let width = length * leaves.range(0.83, 1.27);
                let tint = tone * leaves.range(0.78, 1.07);
                let mid = if pendant { elbow } else { base };
                let hang = if pendant { load + 0.24 } else { load * 0.29 };
                let stalk = dir - Vec3::Y * hang - tangent * 0.17;
                spray(self.foliage, &mut leaves, mid, stalk, width * 1.18, tint);
                if q.unit() < spec.density {
                    let axis = dir + spread * 0.84 - Vec3::Y * (hang * 0.41);
                    let len = width.min(reach * 1.06) * leaves.range(0.7, 1.12);
                    spray(self.foliage, &mut leaves, tip, axis, len, tint);
                    if q.unit() < spec.density * 0.83 {
                        let arc = dir * 0.57 - spread + tangent * 0.25 + Vec3::Y * (level * 0.31);
                        spray(self.foliage, &mut leaves, tip, arc, len * 0.91, tint);
                    }
                }
            }
            if t > 0.51 {
                let mut end = Rng(hash(seed ^ 0x219c39e9 ^ i as u32));
                if end.unit() < spec.density {
                    knots[i].joint = true;
                    let len = self.scale * spec.spray_size * end.range(0.57, 1.02);
                    let dir = tangent + Vec3::Y * end.range(-0.3, 0.61);
                    spray(self.foliage, &mut end, knots[i], dir, len, tone);
                }
            }
        }
        sweep(&mut self.wood, &knots, Shoot::Limb, bark, r.circle(), false);
    }
}

pub(super) fn grow(
    spec: &Species,
    seed: u32,
    h: f32,
    at: &impl Fn(f32) -> Vec3,
    shape: &impl Fn(f32) -> f32,
    foliage: &mut Geometry,
) -> Geometry {
    let mut r = Rng(seed ^ 0x1600bd2f);
    let first = spec.crown.clamp(0., 0.995);
    let width = spec.width * r.range(0.91, 1.22);
    let scale = (width * 0.177).clamp(0.25, 1.26);
    let phases = [r.range(-PI, PI), r.range(-PI, PI)];
    let mut tree = Crown { species: spec, wood: Default::default(), foliage, scale };
    for i in 0..spec.branches {
        let q = (i as f32 + r.unit()) / spec.branches as f32;
        let tier = (q * 27.73 + phases[1]).cos();
        let y = h * (first + q * (1. - first));
        let a = i as f32 * 2.39996 + r.range(-0.39, 0.39);
        let start = point(at(y), a, shape(y) * 0.68, 0.);
        let habit = if spec.form == TreeForm::Redwood {
            (1. - q.powf(1.56)).sqrt() * (0.68 + 0.25 * (q * PI).sin())
        } else {
            (1. - q).powf(0.77)
        };
        let len = width * habit * r.range(0.58, 1.26) * (1. + tier * 0.23 + (a * 2. + phases[0]).cos() * 0.16);
        if len > scale * 0.31 {
            tree.bough(start, a, len, q, hash(seed ^ i ^ 0x5af22e13));
        }
    }
    if spec.density > 0. && spec.branches > 0 {
        for i in 0..12 {
            let a = i as f32 * 2.39996;
            let y = h - scale * r.range(0.21, 0.62);
            let dir = Vec3::new(a.sin(), r.range(0.71, 1.6), a.cos());
            let top = Knot::new(at(y.max(0.)), 0., 0.);
            let len = scale * r.range(0.81, 1.13) * spec.spray_size;
            spray(tree.foliage, &mut r, top, dir, len, Vec3::new(0.94, 1.07, 0.67));
        }
    }
    tree.wood.build_tangents();
    tree.wood
}
