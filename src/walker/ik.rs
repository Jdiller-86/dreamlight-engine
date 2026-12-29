//! Analytic two-link IK. Compute changes in model space, then propagate
//! them only through the corresponding subtrees. This handles both
//! rigid hierarchies and bones referenced by a glTF skin.
use super::*;
use crate::{animation::Rig, assets::Model};
use anyhow::Context;
use glam::Mat3;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chain {
    pub root: usize,
    pub middle: usize,
    pub tip: usize,
}
impl Chain {
    pub fn new(rig: &Rig, tip: usize) -> Option<Self> {
        let middle = rig.parents.get(tip).copied().flatten()?;
        let root = rig.parents.get(middle).copied().flatten()?;
        Some(Self { root, middle, tip })
    }
    pub fn bind(model: &Model, name: &str) -> Result<Self> {
        let mut matches = model.rig.names.iter().enumerate().filter(|(_, key)| key.as_str() == name);
        let (tip, _) = matches.next().with_context(|| format!("No joint named {name}"))?;
        ensure!(matches.next().is_none(), "Joint name {name} is ambiguous");
        let chain = Self::new(&model.rig, tip).with_context(|| format!("{name} needs two parent joints"))?;
        let [a, b, c] = chain.points(&model.rest);
        ensure!(a.distance(b) > 1e-5 && b.distance(c) > 1e-5, "Zero length link above {name}");
        Ok(chain)
    }
    pub fn points(&self, nodes: &[Mat4]) -> [Vec3; 3] {
        [self.root, self.middle, self.tip].map(|i| nodes[i].w_axis.truncate())
    }
    pub fn fit(&self, model: &Model, phase: f32) -> Leg {
        let [a, b, c] = self.points(&model.rest);
        let axis = (c - a).try_normalize().unwrap_or(Vec3::NEG_Y);
        let pole = reject(b - a, axis).try_normalize().unwrap_or_else(|| perpendicular(axis, Vec3::NEG_Z));
        Leg {
            tip: model.rig.names[self.tip].clone(),
            plant: c,
            pole,
            phase,
            radius: (b.distance(c) * 0.15).clamp(0.02, 0.25),
        }
    }
}

fn reject(v: Vec3, axis: Vec3) -> Vec3 {
    v - axis * axis.dot(v)
}
fn perpendicular(axis: Vec3, hint: Vec3) -> Vec3 {
    reject(hint, axis).try_normalize().unwrap_or_else(|| axis.any_orthonormal_vector())
}

#[derive(Clone, Copy, Debug)]
pub struct Bend {
    pub middle: Vec3,
    pub end: Vec3,
    pub remaining: f32,
}

/// Keep link lengths intact, even for targets inside the folded radius
/// or beyond full extension. Report unmet reach instead of stretching.
pub fn two_bone(start: Vec3, lengths: Vec2, target: Vec3, pole: Vec3) -> Bend {
    let ray = target - start;
    let distance = ray.length();
    let axis = ray.try_normalize().unwrap_or(Vec3::NEG_Y);
    let (a, b) = (lengths.x.max(1e-6), lengths.y.max(1e-6));
    let d = distance.clamp((a - b).abs().max(1e-6), a + b);
    let along = (a * a + d * d - b * b) / (2. * d);
    let height = (a * a - along * along).max(0.).sqrt();
    let middle = start + axis * along + perpendicular(axis, pole) * height;
    let end = start + axis * d;
    Bend { middle, end, remaining: (distance - d).abs() }
}

fn basis(along: Vec3, normal: Vec3) -> Mat3 {
    let u = along.try_normalize().unwrap_or(Vec3::Y);
    let n = perpendicular(u, normal);
    Mat3::from_cols(u, n.cross(u), n)
}

#[derive(Clone, Debug)]
pub struct LegPose {
    pub chain: Chain,
    pub hip: Vec3,
    pub knee: Vec3,
    pub ankle: Vec3,
    pub error: f32,
}

#[derive(Debug)]
pub struct Solution {
    pub globals: Vec<Mat4>,
    pub legs: Vec<LegPose>,
}
impl Walker {
    /// Suggest independent tips whose parents form usable pairs of links.
    pub fn candidates(model: &Model) -> Vec<Chain> {
        let mut chains: Vec<_> =
            model.rig.names.iter().filter_map(|name| Chain::bind(model, name).ok()).collect();
        chains.sort_by_key(|c| &model.rig.names[c.tip]);
        chains
    }
    pub fn bind(&self, model: &Model) -> Result<Vec<Chain>> {
        ensure!(!model.variants, "Choose a complete model for walking");
        let mut used = HashSet::new();
        let mut result = Vec::with_capacity(self.legs.len());
        for leg in &self.legs {
            let c = Chain::bind(model, &leg.tip)?;
            ensure!(
                [c.root, c.middle, c.tip].iter().all(|&i| used.insert(i)),
                "Overlapping leg chains at {}",
                leg.tip
            );
            result.push(c);
        }
        for c in &result {
            let mut parent = model.rig.parents[c.root];
            while let Some(i) = parent {
                ensure!(!used.contains(&i), "Nested chains above {}", model.rig.names[c.tip]);
                parent = model.rig.parents[i];
            }
        }
        Ok(result)
    }

    pub fn solve(
        &self,
        model: &Model,
        animation: Option<&Animation>,
        clip_time: f32,
        frame: &Frame,
    ) -> Result<Solution> {
        let chains = self.bind(model)?;
        ensure!(frame.feet.len() == chains.len(), "The pose and rig have different foot counts");
        let inv = frame.model.inverse();
        let (_, body, _) = frame.model.to_scale_rotation_translation();
        let mut nodes = animation
            .filter(|_| !model.rig.clips.is_empty())
            .map_or_else(|| model.rest.clone(), |a| model.rig.evaluate(a, clip_time));
        let mut deltas = vec![None; nodes.len()];
        let mut legs = Vec::with_capacity(self.legs.len());
        for ((leg, foot), chain) in self.legs.iter().zip(&frame.feet).zip(chains) {
            let [a, b, c] = chain.points(&nodes);
            let target = inv.transform_point3(foot.ankle);
            let bend = two_bone(a, Vec2::new(a.distance(b), b.distance(c)), target, leg.pole);
            let joint = bend.middle;
            let end = bend.end;
            let normal = |p: Vec3, q: Vec3| {
                p.cross(q)
                    .try_normalize()
                    .unwrap_or_else(|| leg.pole.cross(q).try_normalize().unwrap_or(Vec3::X))
            };
            let before = normal(b - a, c - a);
            let after = normal(joint - a, end - a);
            let rotate = |x: Vec3, y: Vec3| Mat4::from_mat3(basis(y, after) * basis(x, before).transpose());
            let adjust = |from: Vec3, to: Vec3, turn: Mat4| {
                Mat4::from_translation(to) * turn * Mat4::from_translation(-from)
            };
            deltas[chain.root] = Some(adjust(a, a, rotate(b - a, joint - a)));
            deltas[chain.middle] = Some(adjust(b, joint, rotate(c - b, end - joint)));
            // Reference the sole to the authored neutral rotation, even
            // when a playing clip also rotates the ankle joint.
            let (_, rest, _) = model.rest[chain.tip].to_scale_rotation_translation();
            let (_, now, _) = nodes[chain.tip].to_scale_rotation_translation();
            let orient = (body.inverse() * foot.rotation * rest * now.inverse()).normalize();
            deltas[chain.tip] = Some(adjust(c, end, Mat4::from_quat(orient)));
            let point = |p| frame.model.transform_point3(p);
            let ankle = point(end);
            legs.push(LegPose {
                chain,
                hip: point(a),
                knee: point(joint),
                ankle,
                error: ankle.distance(foot.ankle),
            });
        }
        for &i in &model.rig.order {
            if deltas[i].is_none() {
                deltas[i] = model.rig.parents[i].and_then(|p| deltas[p]);
            }
            if let Some(delta) = deltas[i] {
                nodes[i] = delta * nodes[i];
            }
        }
        Ok(Solution { globals: nodes, legs })
    }
}
