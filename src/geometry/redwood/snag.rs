//! Secondary shoots on stressed conifers. The leader and each fork have
//! independent seeds. Pruning needles never changes the centreline of a limb.
use super::{
    sweep::{Knot, Shoot, sweep},
    *,
};
use crate::terrain::hash;

struct Canopy<'a> {
    spec: &'a Species,
    wood: Geometry,
    leaf: &'a mut Geometry,
    vitality: f32,
    seed: u32,
    sun: f32,
}
impl Canopy<'_> {
    fn leader(&mut self, start: Vec3, heading: f32, length: f32, radius: f32, live: f32, seed: u32) {
        let mut r = Rng(seed);
        let dir = Vec3::new(heading.cos(), 0., heading.sin());
        let side = dir.cross(Vec3::Y);
        let drop = self.spec.droop * r.range(0.41, 1.6) - r.range(-0.25, 0.54);
        let kick = r.range(0.12, 0.59);
        let turn = r.range(-0.53, 0.53);
        let age = r.unit();
        let broken = length < 0.42 || live == 0. && age < 0.38;
        let live = live * self.spec.density;
        let segments = ((length * 3.7) as usize + 2).min(18);
        let interval = length / segments as f32;
        let mut stem = Vec::with_capacity(segments + 1);
        let mut p = start;
        let mut along = (dir - Vec3::Y * drop).normalize_or(dir);
        let width = radius * r.range(0.83, 1.27);
        let bark = Vec3::new(0.92, 0.85, 0.76).lerp(Vec3::new(0.82, 0.95, 1.12), age) * r.range(0.61, 1.);
        let waviness = self.spec.crookedness;
        for i in 0..=segments {
            let t = i as f32 / segments as f32;
            if i != 0 {
                let target =
                    (dir + side * (turn * t) + Vec3::Y * (-drop + kick * (2.2 * t - 0.33))).normalize_or(dir);
                along = (along.lerp(target, 0.46) + r.sphere() * (waviness * r.range(0.07, 0.38)))
                    .normalize_or(dir);
                p += along * interval * r.range(0.77, 1.22);
            }
            let foot = if i == 0 { 1.57 } else { 1. };
            let fraction = if broken { 0.61 } else { 0.971 };
            let thickness = width * (1. - fraction * t).powf(0.82) * foot;
            stem.push(Knot::new(p, thickness.max(0.0012), t * t * 0.41));
        }
        if length > 0.36 {
            let mut twigs = Rng(seed ^ 0x5ebb4499);
            let mut sign = if twigs.unit() > 0.5 { 1. } else { -1. };
            for i in 1..=segments {
                let t = i as f32 / segments as f32;
                sign = -sign;
                let twig_seed = hash(seed ^ 0x56d4e890 ^ i as u32);
                if t < 0.21 || twigs.unit() > self.spec.ramification || (broken && i == segments) {
                    continue;
                }
                let stem_dir = (stem[i].p - stem[i - 1].p).normalize_or(dir);
                let mut fork = Rng(twig_seed);
                let len = (length * (1. - t) * fork.range(0.24, 0.78) + fork.range(0.13, 0.42)).min(1.71);
                let takeoff = (stem_dir * fork.range(0.21, 0.88)
                    + side * sign * fork.range(0.42, 1.08)
                    + Vec3::Y * fork.range(-1., 0.46))
                .normalize_or(side);
                let weight = live * (0.34 + t * 0.77);
                let bearing = weight > 0.0 && fork.unit() < weight;
                stem[i].joint = true;
                self.lateral(stem[i], takeoff, len, weight, bearing, bark, twig_seed);
            }
        }
        if live > 0.01 && !broken {
            let mut r = Rng(seed ^ 0x961afc9e);
            let end = stem[segments];
            let count = 1 + (live * 2.8) as u32;
            for i in 0..count.min(5) {
                let sign = match i {
                    0 => 0.,
                    1 | 3 => -1.,
                    _ => 1.,
                };
                let vector = along + side * sign * r.range(0.37, 0.89) + Vec3::Y * r.range(-0.75, 0.31);
                let size = r.range(0.15, 0.38) * self.spec.spray_size;
                let color = Vec3::new(0.72, 0.9, 0.5) * r.range(0.65, 1.13);
                spray(self.leaf, &mut r, end, vector, size, color);
            }
        }
        sweep(&mut self.wood, &stem, Shoot::Limb, bark, r.circle(), broken);
    }
    #[allow(clippy::too_many_arguments)]
    fn lateral(
        &mut self,
        origin: Knot,
        axis: Vec3,
        len: f32,
        vigor: f32,
        bearing: bool,
        bark: Vec3,
        seed: u32,
    ) {
        let mut r = Rng(seed ^ 0x163ac134);
        let side = axis.cross(Vec3::Y).normalize_or(Vec3::Z);
        let droop = r.range(-0.38, 0.46) - self.spec.droop * 0.49;
        let turn = r.range(-0.56, 0.56);
        let width = (origin.radius * r.range(0.28, 0.59)).clamp(0.0023, 0.019);
        let steps = (2 + (len * 3.3) as usize).min(7);
        let mut knots = Vec::with_capacity(steps + 1);
        let mut p = origin.p;
        let mut direction = axis;
        for j in 0..=steps {
            let t = j as f32 / steps as f32;
            if j > 0 {
                let guide = (axis + side * turn * t + Vec3::Y * (droop + 0.52 * t)).normalize_or(axis);
                direction = (direction.lerp(guide, 0.48) + r.sphere() * self.spec.crookedness * 0.28)
                    .normalize_or(guide);
                p += direction * len / steps as f32;
            }
            let radius = (width * (1.05 - 0.96 * t)).max(0.00071);
            let flex = origin.flexibility + (0.82 - origin.flexibility) * t;
            knots.push(Knot::new(p, radius, flex));
        }
        let leaf_tint = Vec3::new(0.74, 0.88, 0.53) * r.range(0.65, 1.14);
        for j in 1..=steps {
            let mut t = Rng(hash(seed ^ j as u32 ^ 0x8807a77b));
            let at = j as f32 / steps as f32;
            let sign = if j % 2 == 0 { 1. } else { -1. };
            let tangent = (knots[j].p - knots[j - 1].p).normalize_or(axis);
            let twig = (tangent * t.range(0.21, 0.9)
                + sign * side * t.range(0.33, 1.1)
                + Vec3::Y * t.range(-1.24, 0.47))
            .normalize_or(tangent);
            let extent = (len * (1. - at) * t.range(0.11, 0.45) + t.range(0.054, 0.25)).min(0.51);
            if j != steps && t.unit() < 0.8 * self.spec.ramification {
                let base = knots[j];
                let mid = Knot::new(
                    base.p + twig * extent * 0.59,
                    base.radius * 0.34,
                    base.flexibility * 0.54 + 0.43,
                );
                let tip =
                    Knot::new(base.p + twig * extent + Vec3::Y * extent * t.range(-0.22, 0.23), 0.00056, 0.95);
                sweep(
                    &mut self.wood,
                    &[Knot { radius: base.radius * 0.51, ..base }, mid, tip],
                    Shoot::Twig,
                    bark,
                    t.circle(),
                    false,
                );
            }
            let mut foliage = Rng(hash(seed ^ j as u32 ^ 0x5082ffa3));
            if bearing && (j == steps || foliage.unit() < vigor * 0.96) {
                knots[j].joint = true;
                let scale = self.spec.spray_size * (0.095 + len.min(1.0) * 0.22);
                let count = if j == steps { 3 } else { 1 + usize::from(foliage.unit() < 0.71) };
                for i in 0..count {
                    let tilt = match i {
                        0 => {
                            if j == steps {
                                tangent
                            } else {
                                twig
                            }
                        }
                        1 => tangent * 0.74 - twig * 0.78,
                        _ => twig,
                    };
                    let target = tilt + foliage.sphere() * 0.26 + Vec3::Y * foliage.range(-0.49, 0.23);
                    let size = scale * foliage.range(0.71, 1.23);
                    let tint = leaf_tint * foliage.range(0.71, 1.19);
                    spray(self.leaf, &mut foliage, knots[j], target, size, tint);
                }
            }
        }
        sweep(
            &mut self.wood,
            &knots,
            if bearing { Shoot::Carrier } else { Shoot::Branch },
            bark,
            r.circle(),
            false,
        );
    }
}

pub(super) fn lower_crown(
    spec: &Species,
    seed: u32,
    height: f32,
    at: &impl Fn(f32) -> Vec3,
    shape: &impl Fn(f32) -> f32,
    leaf: &mut Geometry,
) -> Geometry {
    let mut tree = Canopy { spec, seed, leaf, wood: Default::default(), vitality: 0., sun: 0. };
    let mut r = Rng(seed ^ 0x4825a067);
    let start = r.range(0.98, 2.56).min(height * 0.23);
    let bare = spec.crown
        + match seed % 4 {
            0 => -0.17,
            1 => 0.09,
            2 => 0.22,
            _ => -0.09,
        };
    tree.vitality = r.range(0.85, 1.34);
    tree.sun = r.range(-PI, PI);
    let count = spec.branches;
    for i in 0..count {
        let mut b = Rng(hash(tree.seed ^ 0x11dba180 ^ i));
        let t = (i as f32 + b.unit()) / count as f32;
        let y = start + (height - start) * t;
        let group = (t * 6.24 * TAU + tree.sun * 0.73).sin();
        let a = (i as f32 * 2.39996) + b.range(-0.46, 0.46);
        let length =
            (1. - t.powf(2.82)).max(0.01).sqrt() * spec.width * b.range(0.42, 1.14) * (1. + group * 0.23);
        let flare = (0.72 + 0.29 * (a - tree.sun).cos() + 0.16 * group).clamp(0.34, 1.18);
        let vigor = tree.vitality * flare;
        let living = t > bare && b.unit() < (0.88 * vigor).clamp(0.13, 0.91);
        let length = if living { length } else { 0.091 + (length * b.unit().powf(1.35)).min(length) };
        if !living && b.unit() > spec.deadwood {
            continue;
        }
        let width = (length * b.range(0.008, 0.014)).clamp(0.007, 0.037).min(shape(y) * 0.78);
        let pos = point(at(y), a, shape(y) * 0.68, 0.);
        tree.leader(
            pos,
            a,
            length,
            width,
            if living { (vigor * 1.54).min(1.7) } else { 0. },
            hash(seed ^ i ^ 0x6bc0a643),
        );
    }
    tree.wood.build_tangents();
    tree.wood
}
