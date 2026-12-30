//! Interactive steering for an arbitrary walking rig. Keep planted soles
//! pinned in world space as the chassis changes heading. A moving landing
//! target is only consulted while the corresponding leg is airborne.
use super::*;
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Drive {
    /// Speed multiplier with the run input held.
    pub fast: f32,
    pub acceleration: f32,
    /// Maximum change of heading, in degrees per second.
    pub turn: f32,
    pub slope: f32,
    /// Horizontal obstacle clearance and height of the sweep centre.
    pub radius: f32,
    pub center: f32,
    pub boom: f32,
    pub aim: f32,
    pub pitch: f32,
    /// Clearance of the lens from scene geometry.
    pub probe: f32,
    /// Lens height at full extension above the terrain.
    pub clearance: f32,
    pub fov: f32,
}
impl Default for Drive {
    fn default() -> Self {
        Self {
            fast: 1.68,
            acceleration: 5.2,
            turn: 139.,
            slope: 37.,
            radius: 0.70,
            center: 0.78,
            boom: 3.64,
            aim: 1.02,
            pitch: -14.,
            probe: 0.16,
            clearance: 1.42,
            fov: 63.,
        }
    }
}
impl Drive {
    pub(super) fn standard(&self) -> bool {
        *self == Self::default()
    }
    pub(super) fn valid(&self) -> bool {
        (1.0..=5.).contains(&self.fast)
            && (0.05..=100.).contains(&self.acceleration)
            && (1.0..=540.).contains(&self.turn)
            && (0.0..=85.).contains(&self.slope)
            && (0.01..=20.).contains(&self.radius)
            && (0.0..=50.).contains(&self.center)
            && (0.2..=100.).contains(&self.boom)
            && (0.0..=50.).contains(&self.aim)
            && (-85.0..=45.).contains(&self.pitch)
            && (0.01..=3.).contains(&self.probe)
            && (0.0..=30.).contains(&self.clearance)
            && (20.0..=129.).contains(&self.fov)
    }
}
fn angle(dir: Vec2) -> f32 {
    dir.x.atan2(-dir.y)
}
fn facing2(yaw: f32) -> Vec2 {
    Vec2::new(yaw.sin(), -yaw.cos())
}
fn wrap(t: f32) -> f32 {
    (t + PI).rem_euclid(TAU) - PI
}

#[derive(Clone, Debug)]
struct Swing {
    from: Foot,
    to: Foot,
    progress: f32,
}
#[derive(Clone, Debug)]
pub struct Motor {
    pub(crate) area: Option<crate::scene::PlayArea>,
    pub point: Vec2,
    pub scale: f32,
    yaw: f32,
    speed: f32,
    angular: f32,
    floor: f32,
    gain: f32,
    cycle: f32,
    serial: u32,
    feet: Vec<Option<Swing>>,
}
impl Motor {
    pub fn new(w: &Walker, start: &Frame) -> Self {
        let m = start.model;
        let scale = m.x_axis.truncate().length().max(0.0001);
        Self {
            area: None,
            point: m.w_axis.xz(),
            yaw: angle(-m.z_axis.xz()),
            scale,
            floor: m.w_axis.y - w.height * scale,
            speed: 0.,
            angular: 0.,
            gain: 0.,
            cycle: 0.5 + w.stance * 0.5 - 0.03,
            serial: 0,
            feet: vec![None; w.legs.len()],
        }
    }
    pub fn speed(&self) -> f32 {
        self.speed
    }
    pub fn heading(&self) -> f32 {
        self.yaw.to_degrees()
    }
    pub fn settled(&self) -> bool {
        self.gain == 0. && self.speed == 0. && self.angular == 0. && self.feet.iter().all(Option::is_none)
    }

    /// Advance at a fixed tick. The callback resolves the desired sweep
    /// against solid bodies and returns the permitted XZ displacement.
    pub fn advance(
        &mut self,
        w: &Walker,
        frame: &mut Frame,
        field: Option<&Field>,
        target: Vec2,
        dt: f32,
        sweep: impl FnOnce(Vec3, Vec2) -> Vec2,
    ) -> Vec<Landing> {
        if dt <= 0. || frame.feet.len() != w.legs.len() || self.feet.len() != w.legs.len() {
            return Vec::new();
        }
        let scale = self.scale;
        let cfg = w.drive;
        let ground = w.surface(field, self.floor);
        let stride = w.stride * scale;
        let radius = w.legs.iter().map(|leg| leg.plant.xz().length() * scale).fold(stride * 0.25, f32::max);
        let desired = target.length().min(w.speed * cfg.fast);
        let difference = if desired > 0.0001 { wrap(angle(target) - self.yaw) } else { 0. };
        let limit = cfg.turn.to_radians().min(w.speed * cfg.fast / radius.max(0.001));
        let spin = (difference / dt).clamp(-limit, limit);
        let allowed = limit * dt * 9.;
        self.angular += (spin - self.angular).clamp(-allowed, allowed);
        if self.angular.signum() != difference.signum() {
            self.angular = 0.;
        }
        let turn = difference.clamp(-self.angular.abs() * dt, self.angular.abs() * dt);
        self.angular = turn / dt;
        self.yaw = wrap(self.yaw + turn);
        let forward = facing2(self.yaw);
        let desired = desired * difference.cos().max(0.);
        self.speed += (desired - self.speed).clamp(-cfg.acceleration * dt * 1.45, cfg.acceleration * dt);
        let p = self.point;
        let (y, _) = ground.support(p, w.balance * scale, true);
        let margin = radius.max(cfg.radius * scale);
        let delta = forward * self.speed * dt;
        let delta = self.area.as_ref().map_or(delta, |area| area.constrain(p + delta, margin) - p);
        let mut offset = if delta.length_squared() > 1e-12 {
            sweep(at(p, y + scale * (w.height + cfg.center)), delta).clamp_length_max(delta.length())
        } else {
            Vec2::ZERO
        };
        if let Some(f) = field {
            let end = p + offset;
            let outside = end.abs().max_element() + margin > f.spec.size * 0.5;
            let up = f.normal(end);
            // Accept downhill travel off a slope and slide across the
            // contour when an uphill step would exceed the climb limit.
            if outside {
                offset = Vec2::ZERO;
            } else if up.y < cfg.slope.to_radians().cos() {
                let normal = up.xz().normalize_or_zero();
                offset -= normal * offset.dot(normal).min(0.);
            }
        }
        // Check after both the obstacle sweep and the slope slide. Either
        // can redirect an otherwise legal movement across the trail edge.
        if let Some(area) = &self.area {
            let end = p + offset;
            offset += area.constrain(end, margin) - end;
        }
        self.point += offset;
        let travel = offset.length();
        let advance = travel + turn.abs() * radius;
        let moving = advance > 1e-6 * scale;
        if travel < 0.20 * self.speed * dt {
            self.speed = travel / dt;
        }
        let rate = (advance / (dt * stride)).min(5.);
        let wanted = if moving { (rate * stride / w.speed).min(1.) } else { 0. };
        self.gain += (wanted - self.gain).clamp(-5.8 * dt, 5.8 * dt);
        // Maintain a minimum gait frequency while braking. All raised feet
        // can finish their arcs even after collision stops the chassis.
        let cadence = rate.max((0.85 * w.speed / stride).clamp(0.76, 2.4));
        let phase = (cadence * dt).min(0.17);
        let prior = self.cycle;
        self.cycle = (prior + phase).fract();
        frame.time += dt;
        frame.distance += travel;
        let body = Station { point: self.point, forward, distance: frame.distance };
        frame.model = w.chassis(body, scale, &ground, self.gain, self.cycle);
        let mut out = Vec::new();
        let start = w.stance * 0.5;
        for (i, (leg, tip)) in w.legs.iter().zip(&mut frame.feet).enumerate() {
            let slot = &mut self.feet[i];
            let last = (prior + leg.phase - start).rem_euclid(1.);
            let opening = last + phase >= 1. || last < 1e-6;
            if slot.is_none() && !opening && tip.planted {
                continue;
            }
            let steady = ground.plant(leg, body, scale);
            if slot.is_none() {
                if !moving && tip.planted && tip.center.distance(steady.center) < 0.039 * scale {
                    continue;
                }
                if !moving && tip.planted && self.gain == 0. && frame.distance == 0. {
                    continue;
                }
                *slot = Some(Swing { from: tip.clone(), to: steady.clone(), progress: 0. });
            }
            let step = slot.as_mut().unwrap();
            step.progress = (step.progress + phase / (1. - w.stance)).min(1.);
            let u = step.progress;
            let remain = (1. - u) * (1. - w.stance) + start;
            let time = (remain / cadence).min(0.82);
            let to_turn = (self.angular * time).clamp(-(difference - turn).abs(), (difference - turn).abs());
            let velocity = offset / dt;
            let mut next = body;
            next.point += velocity * time;
            next.distance += travel * time / dt;
            next.forward = facing2(self.yaw + to_turn);
            let prediction = ground.plant(leg, next, scale);
            // Low pass retargeting fades out just before contact. Blend
            // the horizontal target only, then re-solve contact on the slope.
            let blend = if step.progress <= phase / (1. - w.stance) + 1e-5 {
                1.
            } else {
                (1. - (-dt * 28.).exp()) * ((1. - u) * 7.).min(1.)
            };
            let center = step.to.center.lerp(prediction.center, blend).xz();
            let rotation = step.to.rotation.slerp(prediction.rotation, blend);
            let center = at(center, ground.contact(center, rotation, leg.radius * scale));
            step.to = Foot {
                center,
                rotation,
                ankle: center + rotation * Vec3::Y * leg.plant.y * scale,
                station: next.distance,
                planted: true,
                swing: 0.,
            };
            if u >= 1. {
                *tip = step.to.clone();
                self.serial = self.serial.wrapping_add(1);
                let direction = -(tip.rotation * Vec3::Z).xz();
                out.push(w.landing(tip, i, scale, direction, frame.time, self.serial));
                *slot = None;
            } else {
                *tip = ground.swing(leg, &step.from, &step.to, u, scale, w.lift);
            }
        }
        out
    }
}
