//! Telescoping stands on a height field. Each jack has a fixed top hinge,
//! a sliding lower rod and a swivel plate. No mesh or material is stretched.
use crate::{assets::Model, scene::*, terrain::Field};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::f32::consts::TAU;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Jack {
    pub sleeve: String,
    pub slide: String,
    pub shoe: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mount {
    pub jacks: Vec<Jack>,
    /// Radius and travel in model metres, then scaled with the object.
    pub radius: f32,
    pub retract: f32,
    pub extend: f32,
    pub tilt: f32,
    /// Soil yield in world metres. A rigid floor uses zero.
    pub settlement: f32,
}
impl Default for Mount {
    fn default() -> Self {
        Self { jacks: Vec::new(), radius: 0.108, retract: 0.235, extend: 0.192, tilt: 38., settlement: 0.008 }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Contact {
    pub node: usize,
    pub center: Vec3,
    pub normal: Vec3,
    pub radius: f32,
    pub stroke: f32,
    pub tilt: f32,
    pub shortfall: f32,
    pub inside: bool,
    pub mark: Option<Imprint>,
}
#[derive(Clone, Debug)]
pub struct Fit {
    pub globals: Vec<Mat4>,
    pub feet: Vec<Contact>,
}

impl Mount {
    pub fn detect(model: &Model) -> Result<Self> {
        let mut jacks: Vec<_> = model
            .rig
            .names
            .iter()
            .filter_map(|name| {
                let tag = name.strip_prefix("Shoe.")?;
                Some(Jack {
                    sleeve: format!("Sleeve.{tag}"),
                    slide: format!("Slide.{tag}"),
                    shoe: name.clone(),
                })
            })
            .collect();
        jacks.sort_by(|a, b| a.shoe.cmp(&b.shoe));
        ensure!(!jacks.is_empty(), "No Shoe, Slide and Sleeve nodes with matching suffixes");
        let mount = Self { jacks, ..Default::default() };
        mount.bind(model)?;
        Ok(mount)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=32).contains(&self.jacks.len())
                && (0.015..=1.).contains(&self.radius)
                && (0.0..=70.).contains(&self.tilt)
                && (0.0..=6.).contains(&self.retract)
                && (0.0..=6.).contains(&self.extend)
                && (0.0..=0.04).contains(&self.settlement),
            "Invalid support dimensions or limits"
        );
        let mut names = HashSet::new();
        for j in &self.jacks {
            for name in [&j.sleeve, &j.slide, &j.shoe] {
                ensure!(!name.is_empty() && names.insert(name), "Each support needs three distinct nodes");
            }
        }
        Ok(())
    }
    pub fn bind(&self, model: &Model) -> Result<Vec<[usize; 3]>> {
        self.validate()?;
        ensure!(model.rig.skins.is_empty(), "Use rigid parts on an adjustable stand");
        let resolve = |name: &str| -> Result<usize> {
            let mut found = model.rig.names.iter().enumerate().filter(|(_, v)| *v == name);
            let index = found.next().with_context(|| format!("Missing support node {name}"))?.0;
            ensure!(found.next().is_none(), "Ambiguous support node {name}");
            Ok(index)
        };
        let mut keys = HashSet::new();
        let mut result = Vec::new();
        for jack in &self.jacks {
            let indices = [resolve(&jack.sleeve)?, resolve(&jack.slide)?, resolve(&jack.shoe)?];
            let [top, lower, foot] = indices.map(|i| model.rest[i].transform_point3(Vec3::ZERO));
            ensure!(
                top.distance(lower) > 0.001 && lower.distance(foot) < top.distance(foot),
                "Misplaced rod pivots on {}",
                jack.shoe
            );
            keys.extend(indices);
            result.push(indices);
        }
        for &i in &keys {
            let mut parent = model.rig.parents[i];
            while let Some(id) = parent {
                ensure!(!keys.contains(&id), "Moving support groups must be siblings or independent roots");
                parent = model.rig.parents[id];
            }
        }
        Ok(result)
    }
    pub fn fit(&self, model: &Model, root: Mat4, field: &Field) -> Result<Fit> {
        ensure!(root.determinant().abs() > 1e-12, "A stand needs nonzero scale");
        let scale = root.x_axis.truncate().length();
        let radius = self.radius * scale;
        let inv = root.inverse();
        let mut globals = model.rest.clone();
        let mut updates = vec![None; globals.len()];
        let mut feet = Vec::new();
        for [sleeve, slide, shoe] in self.bind(model)? {
            let [a, b, c] = [sleeve, slide, shoe].map(|i| (root * model.rest[i]).transform_point3(Vec3::ZERO));
            let rd = b - a;
            let inside = field.contains(c.xz());
            let normal0 = (root * model.rest[shoe]).transform_vector3(Vec3::Y).normalize_or(Vec3::Y);
            let mut hit = self.seat(field, c, radius, normal0);
            hit.node = shoe;
            let swivel = Quat::from_rotation_arc(normal0, hit.normal);
            // The lower pivot sits above the sole, so tilting a plate moves
            // the pivot sideways too. Solve the rod along that new line.
            let requested = hit.center + swivel * (b - c) - a;
            let nominal = rd.length();
            let length = requested.length();
            let axis = requested.normalize_or(rd / nominal);
            let stroke =
                (length - nominal).clamp((-self.retract * scale).max(-nominal * 0.97), self.extend * scale);
            let correction = axis * (nominal + stroke) - requested;
            let turn = Quat::from_rotation_arc(rd / nominal, axis);
            let delta = |p: Vec3, q: Vec3, rotation: Quat| {
                inv * Mat4::from_rotation_translation(rotation, q - rotation * p) * root
            };
            hit.center += correction;
            hit.stroke = stroke;
            hit.shortfall = length - nominal - stroke;
            if !inside || hit.shortfall.abs() > 0.00001 {
                hit.mark = None
            }
            updates[sleeve] = Some(delta(a, a, turn));
            updates[slide] = Some(delta(b, a + axis * (nominal + stroke), turn));
            updates[shoe] = Some(delta(c, hit.center, swivel));
            feet.push(hit);
        }
        for &i in &model.rig.order {
            if updates[i].is_none() {
                updates[i] = model.rig.parents[i].and_then(|p| updates[p]);
            }
            if let Some(change) = updates[i] {
                globals[i] = change * model.rest[i];
            }
        }
        Ok(Fit { globals, feet })
    }

    fn seat(&self, field: &Field, rest: Vec3, r: f32, up: Vec3) -> Contact {
        let p = rest.xz();
        let inside = field.contains(p);
        let mut hit = Contact {
            node: 0,
            center: rest,
            normal: up,
            radius: r,
            stroke: 0.,
            shortfall: 0.,
            tilt: 0.,
            inside,
            mark: None,
        };
        if !inside {
            return hit;
        }
        // Symmetric least squares over two circles. Isolated clods do not
        // tip the plate as far as a single sampled triangle would.
        let deform = field.spec.detail.geometry && self.settlement > 0.;
        let h = |p| if deform { field.crust(p) } else { field.height(p) };
        let h0 = h(p);
        let mut numerator = Vec2::ZERO;
        let mut denom = 0.;
        for scale in [0.53, 0.94] {
            for i in 0..12 {
                let d = Vec2::from_angle(i as f32 * TAU / 12.) * (r * scale);
                numerator += d * (h(p + d) - h0);
                denom += 0.5 * d.length_squared();
            }
        }
        let grad = numerator / denom.max(1e-12);
        let ideal = Vec3::new(-grad.x, 1., -grad.y).normalize();
        let angle = up.angle_between(ideal);
        let swing = Quat::IDENTITY
            .slerp(Quat::from_rotation_arc(up, ideal), (self.tilt.to_radians() / angle.max(1e-6)).min(1.));
        let n = (swing * up).normalize();
        hit.normal = n;
        hit.tilt = n.angle_between(up).to_degrees();
        let align = Quat::from_rotation_arc(Vec3::Y, n);
        let mut high = h0;
        let mut sum = h0;
        for k in [0.55, 1.] {
            for i in 0..16 {
                let d = Vec2::from_angle((i as f32 + 0.5) * TAU / 16.) * (r * k);
                let d = align * Vec3::new(d.x, 0., d.y);
                let sample = h(p + d.xz()) - d.y;
                sum += sample;
                high = high.max(sample);
            }
        }
        let mut height = high;
        if deform && (0.015..=0.71).contains(&r) && n.y > 0.15 {
            let sink = self.settlement * (1. + 0.68 * field.sample(p).wetness);
            height = (high - sink).max(sum / 33. - sink * 0.35);
            let bearing = Vec3::new(-n.x / n.y, height, -n.z / n.y);
            hit.mark = Some(Imprint {
                center: p,
                kind: Print::Impact,
                length: r * 2.17,
                pressure: 1.,
                bearing: Some(bearing),
                ..Default::default()
            });
        }
        hit.center.y = height;
        hit
    }
}
