//! Transfer player control to an existing walker. Rule evaluation, live
//! simulation and recorded input all use the same fixed tick and camera.
use super::*;
use crate::walker::{Drive, Frame, Motor};

#[derive(Default)]
pub(super) struct Links {
    pub active: Option<Seat>,
    pub machines: HashMap<Id, Motor>,
}
pub(super) struct Seat {
    id: Id,
    outside: Camera,
    flying: bool,
    start: Frame,
    anchor: Vec3,
    length: f32,
    rise: f32,
    pitch: f32,
    finish_from: Option<Vec2>,
    pub since: f32,
}
impl Game {
    pub fn pilot(&self) -> Option<Id> {
        self.links.active.as_ref().map(|s| s.id)
    }
    pub fn driving_since(&self) -> Option<f32> {
        self.links.active.as_ref().map(|s| s.since)
    }
    pub fn player_position(&self) -> Vec3 {
        self.pilot()
            .and_then(|id| self.scene.get(id))
            .and_then(|e| e.walker.as_ref())
            .and_then(|w| w.live.as_ref().map(|f| f.model.transform_point3(Vec3::Y * w.drive.center)))
            .unwrap_or(self.camera.position)
    }
    pub fn pilot_speed(&self) -> Option<f32> {
        self.links.machines.get(&self.pilot()?).map(Motor::speed)
    }

    pub fn connect(&mut self, id: Id) -> Result<()> {
        if self.pilot() == Some(id) {
            return Ok(());
        }
        let poses = self.scene.poses();
        ensure!(poses.get(&id).is_some_and(|p| p.active), "The selected machine is inactive");
        let Some(w) = self.scene.get(id).and_then(|e| e.walker.as_ref()) else {
            anyhow::bail!("Pilot needs a walking rig on object {id}");
        };
        let Some(frame) = w.live.clone() else { anyhow::bail!("No active walking pose for {id}") };
        let cfg = w.drive;
        let motor = self.links.machines.entry(id).or_insert_with(|| Motor::new(w, &frame));
        motor.area.clone_from(&self.scene.player.area);
        let scale = motor.scale;
        let anchor = frame.model.w_axis.truncate() + Vec3::Y * (cfg.aim * scale);
        // A new link inherits the viewing azimuth. The first movement
        // turns the chassis independently, including a full about-face.
        let outside = self
            .links
            .active
            .take()
            .map(|seat| (seat.outside, seat.flying))
            .unwrap_or_else(|| (self.camera.clone(), self.flying));
        self.links.active = Some(Seat {
            id,
            outside: outside.0,
            flying: outside.1,
            start: frame,
            anchor,
            length: cfg.boom * scale,
            rise: 0.,
            pitch: cfg.pitch,
            finish_from: None,
            since: self.time,
        });
        self.flying = false;
        self.grounded = true;
        self.interaction = None;
        self.vertical_speed = 0.;
        self.passage.clear();
        self.camera.pitch = cfg.pitch;
        self.camera.roll = 0.;
        self.camera.fov = cfg.fov;
        self.camera.lens = None;
        self.follow(cfg, scale, anchor);
        Ok(())
    }
    /// Return to the operator. The former machine finishes its step at
    /// the parked position. RestartPath explicitly returns it to its route.
    pub fn disconnect(&mut self) {
        if let Some(seat) = self.links.active.take() {
            self.camera = seat.outside;
            self.flying = seat.flying;
            self.grounded = false;
            self.vertical_speed = 0.;
            self.interaction = None;
            self.passage.clear();
        }
    }
    pub(super) fn release_machine(&mut self, id: Id) {
        if self.pilot() == Some(id) {
            self.disconnect();
        }
        self.links.machines.remove(&id);
    }
    pub(super) fn reset_machine(&mut self) {
        let Some(seat) = &mut self.links.active else {
            return;
        };
        let Some(w) = self.scene.get_mut(seat.id).and_then(|e| e.walker.as_mut()) else {
            return;
        };
        w.live = Some(seat.start.clone());
        let mut motor = Motor::new(w, &seat.start);
        self.camera.yaw = seat.outside.yaw;
        self.camera.pitch = w.drive.pitch;
        seat.pitch = w.drive.pitch;
        seat.rise = 0.;
        seat.anchor = seat.start.model.w_axis.truncate() + Vec3::Y * (w.drive.aim * motor.scale);
        motor.area.clone_from(&self.scene.player.area);
        self.links.machines.insert(seat.id, motor);
        self.physics.teleport(seat.id, seat.start.model);
        self.playing_sequence = None;
    }
    fn follow(&mut self, cfg: Drive, scale: f32, anchor: Vec3) {
        let seat = self.links.active.as_mut().unwrap();
        let delta = anchor - seat.anchor;
        // Smooth vertical bob and lateral roll without adding input lag to aim.
        seat.anchor += delta * Vec3::new(0.216, 0.124, 0.216);
        let focus = seat.anchor;
        let mut direction = -self.camera.forward();
        let span = cfg.boom * scale;
        // Sample the bank under the entire boom. Near the target the
        // line only needs to clear dirt. At the lens, leave enough room
        // for ground cover. A slow release avoids bobbing over every rut.
        if let Some(field) = self.field.as_ref().filter(|_| cfg.clearance > 0.) {
            let horizontal = direction.xz().normalize_or_zero();
            let pitch = direction.y.clamp(-1., 1.).asin();
            let mut need = pitch;
            // Measure ground-cover clearance at the lens, also when a
            // wall has shortened the arm. Still probe ahead as it extends.
            let length = (seat.length + 0.109 * (span - seat.length)).max(span * 0.5);
            for i in 1..=16 {
                let t = i as f32 / 16.;
                let floor = field.height(focus.xz() + direction.xz() * (span * t));
                let reach = (span * t / length).min(1.);
                let height = cfg.probe + (cfg.clearance - cfg.probe) * reach * reach;
                let angle = (floor + height * scale - focus.y).atan2(span * t * direction.xz().length());
                need = need.max(angle);
            }
            let rise = (need - pitch).max(0.);
            seat.rise = rise.max(seat.rise * 0.892);
            let (y, r) = (pitch + seat.rise).min(1.43).sin_cos();
            direction = Vec3::new(horizontal.x * r, y, horizontal.y * r);
        }
        let allowed = self.physics.camera_distance(seat.id, focus, direction * span, cfg.probe * scale);
        // If a wall leaves no room behind the rig, pivot the arm upward.
        // Blend by available clearance, keeping the body in the shot.
        let limit = (1.85 * scale).min(span * 0.74);
        let clearance = if allowed < limit && direction.y < 0.96 {
            let t = (1. - allowed / limit).clamp(0., 1.);
            let flat = direction.xz().normalize_or_zero();
            let pitch = direction.y.asin() + (1.39 - direction.y.asin()) * (t * t * (3. - 2. * t));
            let raised = Vec3::new(flat.x * pitch.cos(), pitch.sin(), flat.y * pitch.cos());
            let better = self.physics.camera_distance(seat.id, focus, raised * span, cfg.probe * scale);
            if better > allowed {
                direction = raised;
                better
            } else {
                allowed
            }
        } else {
            allowed
        };
        // Fast retraction prevents clipping. Recovery is gradual.
        seat.length = (seat.length + 0.109 * (span - seat.length)).min(clearance);
        let pitch = self.camera.pitch;
        self.camera.position = focus + direction * seat.length;
        self.camera.pitch = -direction.y.clamp(-1., 1.).asin().to_degrees();
        seat.pitch = pitch;
    }

    /// Step linked and parked rigs before input-dependent actions. Iterate
    /// in document order so simultaneous contacts have deterministic audio.
    pub(super) fn drive(&mut self, input: &Input, play: bool) {
        if self.links.machines.is_empty() {
            return;
        }
        let poses = self.scene.poses();
        if self.pilot().is_some_and(|id| poses.get(&id).is_none_or(|p| !p.active)) {
            self.disconnect();
        }
        if play && let Some(seat) = &mut self.links.active {
            if let Some(at) = self.completed_at {
                // Settle the orbit toward the scene's opening bearing even
                // if the player backed into the final loop. The normal boom
                // still guards against the slope and any nearby obstructions.
                let start = seat.finish_from.get_or_insert(Vec2::new(self.camera.yaw, seat.pitch));
                let t = crate::terrain::smooth(0.12, 1.3, self.time - at);
                let turn = (self.scene.camera.yaw - start.x + 180.).rem_euclid(360.) - 180.;
                self.camera.yaw = (start.x + turn * t).rem_euclid(360.);
                self.camera.pitch = start.y + (self.scene.camera.pitch.clamp(-78., 33.) - start.y) * t;
            } else {
                seat.finish_from = None;
                self.camera.yaw = (self.camera.yaw + input.look.x).rem_euclid(360.);
                self.camera.pitch = (seat.pitch - input.look.y).clamp(-78., 33.);
            }
        }
        let forward = self.camera.forward().xz().normalize_or_zero();
        let control = (forward * input.movement.z + forward.perp() * input.movement.x).clamp_length_max(1.);
        let active = self.pilot().filter(|_| play);
        let mut events = Vec::new();
        let mut focus = None;
        for e in &mut self.scene.entities {
            let id = e.id;
            let Some(motor) = self.links.machines.get_mut(&id) else {
                continue;
            };
            if !poses[&id].active || (active != Some(id) && motor.settled()) {
                continue;
            }
            let Some(w) = e.walker.as_mut() else {
                continue;
            };
            let Some(mut frame) = w.live.take() else {
                continue;
            };
            let scale = motor.scale;
            let cfg = w.drive;
            let velocity = if active == Some(id) {
                control * w.speed * if input.sprint { cfg.fast } else { 1. }
            } else {
                Vec2::ZERO
            };
            let steps = motor.advance(w, &mut frame, self.field.as_deref(), velocity, STEP, |center, delta| {
                self.physics.slide_rig(id, center, cfg.radius * scale, delta)
            });
            if !steps.is_empty() {
                events.push((id, steps));
            }
            if active == Some(id) {
                focus = Some((cfg, scale, frame.model.w_axis.truncate() + Vec3::Y * (cfg.aim * scale)));
            }
            w.live = Some(frame);
        }
        if let Some((cfg, scale, anchor)) = focus {
            self.follow(cfg, scale, anchor);
        }
        for (id, steps) in events {
            self.landings(id, steps);
        }
    }
}
