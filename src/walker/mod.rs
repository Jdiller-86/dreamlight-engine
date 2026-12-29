//! Distance-driven procedural locomotion. One sample is sufficient for a
//! camera cut, an editor seek or a game tick. Roots, lights, collisions,
//! footprints and the rendered skeleton share the same placement.
mod contacts;
mod course;
mod drive;
pub mod footing;
pub(crate) use contacts::resting_prints;
pub use contacts::{Landing, preview_landings};
pub use drive::{Drive, Motor};
mod report;
pub use report::{ContactReport, Report};
mod ik;
use crate::{scene::*, terrain::Field};
use anyhow::{Result, ensure};
pub use course::{Course, Station};
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles, Vec4Swizzles};
pub use ik::{Bend, Chain, LegPose, Solution, two_bone};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Leg {
    /// An end joint. Its parent and grandparent are the two moving links.
    pub tip: String,
    /// Local stance in XZ, sole to joint clearance in Y.
    pub plant: Vec3,
    pub pole: Vec3,
    pub phase: f32,
    pub radius: f32,
}
impl Default for Leg {
    fn default() -> Self {
        Self { tip: String::new(), plant: Vec3::new(0., 0.08, 0.), pole: Vec3::NEG_Z, phase: 0., radius: 0.084 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Walker {
    /// Local XZ offsets. The object itself is the first waypoint.
    pub route: Vec<Vec2>,
    pub closed: bool,
    pub playing: bool,
    pub offset: f32,
    pub speed: f32,
    #[serde(skip_serializing_if = "Drive::standard")]
    pub drive: Drive,
    pub ramp: f32,
    pub stride: f32,
    pub stance: f32,
    pub lift: f32,
    pub height: f32,
    pub pitch: f32,
    pub balance: f32,
    pub bounce: f32,
    pub sway: f32,
    pub print: Print,
    pub pressure: f32,
    /// Yield of the soil under a loaded pad in metres. Zero uses the collision triangles.
    pub settlement: f32,
    pub volume: f32,
    /// An extra layer over the ground material, for hooves, tracks or joints.
    pub clips: Vec<String>,
    pub legs: Vec<Leg>,
    #[serde(skip)]
    pub live: Option<Frame>,
}
impl Default for Walker {
    fn default() -> Self {
        Self {
            route: vec![],
            closed: false,
            playing: true,
            offset: 0.,
            speed: 1.2,
            drive: Drive::default(),
            ramp: 0.52,
            stride: 1.04,
            stance: 0.584,
            lift: 0.17,
            height: 0.,
            pitch: 0.82,
            balance: 0.57,
            bounce: 0.028,
            sway: 0.022,
            print: Print::Pad,
            pressure: 1.2,
            settlement: 0.,
            volume: 0.22,
            clips: vec![],
            legs: vec![],
            live: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Foot {
    pub center: Vec3,
    pub ankle: Vec3,
    pub rotation: Quat,
    pub planted: bool,
    /// Distance of the stance station along the path.
    pub station: f32,
    pub swing: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub time: f32,
    pub distance: f32,
    pub model: Mat4,
    pub feet: Vec<Foot>,
    pub arrived: bool,
}

impl Walker {
    pub fn validate(&self, e: &Entity) -> Result<()> {
        ensure!(
            e.mesh.as_ref().is_some_and(|m| m.part < 0 && m.contact == Contact::Rigid)
                && e.scatter.is_none()
                && e.agent.is_none()
                && e.body.as_ref().is_none_or(|b| b.motion == MotionType::Kinematic),
            "Walking needs a complete rigid model with no scatter or navigation agent and an optional kinematic body on {}",
            e.name
        );
        let s = e.transform.scale;
        ensure!(
            (s.max_element() - s.min_element()) < 0.001 * s.max_element(),
            "Use a uniform scale on walking model {}",
            e.name
        );
        ensure!(
            self.drive.valid()
                && self.route.len() <= 256
                && self.route.iter().all(|p| p.is_finite() && p.abs().max_element() <= 1e5)
                && (-1e5..=1e5).contains(&self.offset)
                && (0.01..=100.).contains(&self.speed)
                && (0.0..=20.).contains(&self.ramp)
                && (0.02..=100.).contains(&self.stride)
                && (0.05..=0.95).contains(&self.stance)
                && (0.0..=20.).contains(&self.lift)
                && (-100.0..=100.).contains(&self.height)
                && (0.0..=1.).contains(&self.pitch)
                && (0.01..=100.).contains(&self.balance)
                && (0.0..=10.).contains(&self.bounce)
                && (-10.0..=10.).contains(&self.sway)
                && (0.0..=4.).contains(&self.pressure)
                && (0.0..=0.04).contains(&self.settlement)
                && (0.0..=4.).contains(&self.volume)
                && self.clips.len() <= 64
                && self.clips.iter().all(|c| !c.trim().is_empty())
                && self.legs.len() <= 64,
            "Invalid gait settings for {}",
            e.name
        );
        let mut used = std::collections::HashSet::new();
        for leg in &self.legs {
            ensure!(
                !leg.tip.trim().is_empty()
                    && used.insert(&leg.tip)
                    && leg.plant.is_finite()
                    && leg.plant.abs().max_element() <= 100.
                    && leg.pole.is_finite()
                    && leg.pole.length_squared() > 1e-6
                    && leg.pole.length_squared() <= 1e6
                    && (0.0..=1.).contains(&leg.phase)
                    && (0.001..=20.).contains(&leg.radius),
                "Invalid or repeated foot {} on {}",
                leg.tip,
                e.name
            );
        }
        Ok(())
    }
    fn surface<'f>(&self, field: Option<&'f Field>, floor: f32) -> Surface<'f> {
        let settle = if self.print == Print::Pad
            && self.pressure > 0.
            && field.is_some_and(|f| f.spec.detail.geometry)
        {
            self.settlement * self.pressure.sqrt()
        } else {
            0.
        };
        Surface { field, floor, settle }
    }
    pub fn preview_time(&self, time: f32) -> f32 {
        self.offset + if self.playing { time } else { 0. }
    }
    pub fn evaluate(&self, home: Mat4, field: Option<&Field>, time: f32) -> Frame {
        self.sample(&Course::build(home, self), field, time)
    }
    pub fn sample(&self, course: &Course, field: Option<&Field>, time: f32) -> Frame {
        let distance = course.distance(self, time);
        let stride = course.stride(self);
        let step = distance / stride;
        let station = course.at(distance);
        let sample = self.surface(field, course.floor);
        let gain = if course.closed {
            1.
        } else {
            (distance.min(course.length - distance) * 4. / stride).clamp(0., 1.)
        };
        let model = self.chassis(station, course.scale, &sample, gain, step);
        let feet = self.legs.iter().map(|leg| self.foot(leg, course, &sample, step, stride)).collect();
        Frame { model, time, distance, feet, arrived: !course.closed && time >= course.duration(self) }
    }

    fn chassis(&self, station: Station, scale: f32, sample: &Surface<'_>, gain: f32, step: f32) -> Mat4 {
        let mut pos = station.point;
        let (ground, up) = sample.support(pos, self.balance * scale, true);
        let turn = facing(station.forward);
        let tilt = Quat::from_rotation_arc(Vec3::Y, up);
        let rotation = Quat::IDENTITY.slerp(tilt, self.pitch) * turn;
        let cycle = step * TAU;
        pos += station.forward.perp() * (gain * self.sway * scale * cycle.cos());
        let elevation = ground + scale * (self.height + gain * self.bounce * (2. * cycle).cos());
        Mat4::from_scale_rotation_translation(Vec3::splat(scale), rotation, at(pos, elevation))
    }
    fn foot(&self, leg: &Leg, course: &Course, ground: &Surface<'_>, step: f32, stride: f32) -> Foot {
        let scale = course.scale;
        let anchor = |station: f32| ground.plant(leg, course.at(station * stride), scale);
        if course.length <= 1e-4 {
            return anchor(0.);
        }
        let hold = self.stance * 0.5;
        let station = (step + leg.phase + hold).floor() - leg.phase;
        let mut start = station + hold;
        let mut end = station + 1. - hold;
        if !course.closed {
            start = start.max(0.);
            end = end.min(course.length / stride);
        }
        if step <= start {
            return anchor(station);
        }
        if step >= end {
            return anchor(station + 1.);
        }
        let a = anchor(station);
        let b = anchor(station + 1.);
        let u = ((step - start) / (end - start).max(1e-5)).clamp(0., 1.);
        ground.swing(leg, &a, &b, u, scale, self.lift)
    }
}

fn at(xz: Vec2, h: f32) -> Vec3 {
    Vec3::new(xz.x, h, xz.y)
}
fn facing(forward: Vec2) -> Quat {
    Quat::from_rotation_y((-forward.x).atan2(-forward.y))
}

struct Surface<'a> {
    field: Option<&'a Field>,
    floor: f32,
    settle: f32,
}
impl Surface<'_> {
    fn swing(&self, leg: &Leg, a: &Foot, b: &Foot, u: f32, scale: f32, lift: f32) -> Foot {
        let radius = leg.radius * scale;
        let clearance = leg.plant.y * scale;
        let t = u * u * u * (10. + u * (6. * u - 15.));
        let arc = 16. * u * u * (1. - u) * (1. - u);
        let mut center = a.center.lerp(b.center, t);
        let rotation = a.rotation.slerp(b.rotation, t);
        let h = self.contact(center.xz(), rotation, radius);
        center.y = center.y.max(h) + scale * lift * arc;
        Foot {
            center,
            ankle: center + rotation * Vec3::Y * clearance,
            rotation,
            planted: false,
            station: b.station,
            swing: u,
        }
    }
    fn plant(&self, leg: &Leg, stop: Station, scale: f32) -> Foot {
        let p = stop.point + stop.forward.perp() * (leg.plant.x * scale) - stop.forward * (leg.plant.z * scale);
        let r = leg.radius * scale;
        let (_, normal) = self.support(p, r, false);
        let rotation = Quat::from_rotation_arc(Vec3::Y, normal) * facing(stop.forward);
        let center = at(p, self.contact(p, rotation, r));
        Foot {
            center,
            rotation,
            ankle: center + normal * (leg.plant.y * scale),
            planted: true,
            station: stop.distance,
            swing: 0.,
        }
    }
    /// Intersect a tilted rigid pad with the relief at its center, six
    /// tread blocks and the six recesses between them. A foot can bridge
    /// a rut without clipping on the lip or floating above both edges.
    fn contact(&self, p: Vec2, rotation: Quat, r: f32) -> f32 {
        let Some(f) = self.field else { return self.floor };
        let right = rotation * Vec3::X * r;
        let ahead = rotation * Vec3::Z * r;
        let height = |q| if self.settle > 0. { f.crust(q) } else { f.height(q) };
        let mut level = height(p);
        let mut sum = level;
        let diag = 3.0f32.sqrt() * 0.5;
        for span in [
            right,
            right * 0.5 + ahead * diag,
            right * 0.5 - ahead * diag,
            ahead * 0.62,
            (right * diag + ahead * 0.5) * 0.62,
            (right * diag - ahead * 0.5) * 0.62,
        ] {
            let a = height(p + span.xz()) - span.y;
            let b = height(p - span.xz()) + span.y;
            level = level.max(a).max(b);
            sum += a + b;
        }
        if self.settle > 0. {
            let depth = self.settle * (1. + f.sample(p).wetness * 0.68);
            // A single projecting clod carries very little of the load.
            // Once the wider sole bears weight, additional settlement slows.
            return (level - depth).max(sum / 13. - depth * 0.36);
        }
        level
    }
    /// Sample a broad patch under the chassis or a local slope under one foot.
    fn support(&self, p: Vec2, r: f32, body: bool) -> (f32, Vec3) {
        let Some(field) = self.field else { return (self.floor, Vec3::Y) };
        let h = field.height(p);
        let x = Vec2::X * r;
        let z = Vec2::Y * r;
        let height = |q| if !body && self.settle > 0. { field.crust(q) } else { field.height(q) };
        let (l, a, b, c) = (height(p - x), height(p + x), height(p - z), height(p + z));
        let gx = (a - l) * 0.5;
        let gz = (c - b) * 0.5;
        let normal = Vec3::new(-gx, r.max(0.00001), -gz).normalize();
        let height = if body {
            let d = 0.70710677;
            let sum = field.height(p + (x + z) * d)
                + field.height(p - (x + z) * d)
                + field.height(p + (x - z) * d)
                + field.height(p - (x - z) * d);
            (h * 2. + l + a + b + c + sum) * 0.1
        } else {
            h
        };
        (height, normal)
    }
}
