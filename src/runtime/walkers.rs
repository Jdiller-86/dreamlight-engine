//! Advance walkers before the kinematic physics step. The authored root
//! stays intact, so pausing and restarting never translate the route.
use super::*;
use crate::walker::{Course, Landing};

struct Travel {
    entity: Id,
    steps: Vec<Landing>,
    arrived: bool,
}
fn advance(scene: &mut Scene, field: Option<&Field>, dt: f32) -> Vec<Travel> {
    let mut events = vec![];
    if !scene.entities.iter().any(|e| e.walker.is_some()) {
        return events;
    }
    let poses = scene.poses();
    for e in &mut scene.entities {
        let Some(w) = &mut e.walker else {
            continue;
        };
        let running = w.playing && poses[&e.id].active;
        let clock = w.live.as_ref().map_or(w.offset, |p| p.time);
        let next = clock + if running { dt } else { 0. };
        let path = Course::build(poses[&e.parent].model * e.transform.matrix(), w);
        let mut current = w.sample(&path, field, next);
        let arrived = current.arrived && w.live.as_ref().is_some_and(|f| !f.arrived);
        if dt > 0. && running {
            let steps = w.contacts(&path, field, clock..next, 256);
            if arrived || !steps.is_empty() {
                events.push(Travel { entity: e.id, steps, arrived });
            }
        }
        if path.closed && path.length > 1e-4 && next > path.duration(w) {
            current.time = next.rem_euclid(path.duration(w));
        }
        w.live = Some(current);
    }
    events
}
pub(super) fn initial(scene: &mut Scene, field: Option<&Field>) {
    advance(scene, field, 0.);
}
impl Game {
    pub(super) fn walk_machines(&mut self) {
        for event in advance(&mut self.scene, self.field.as_deref(), STEP) {
            for contact in event.steps {
                let Some(w) = self.scene.get(event.entity).and_then(|e| e.walker.as_ref()) else { continue };
                let tip = w.legs[contact.leg].tip.clone();
                let mark = w.pressure > 0.
                    && self.scene.soil.footsteps
                    && self.field.as_ref().is_some_and(|f| f.contains(contact.mark.center));
                self.sounds.extend(w.sounds(&contact, &self.scene, self.field.as_deref()));
                if mark {
                    self.track(contact.mark);
                }
                self.fire(event.entity, Trigger::Footfall, &tip);
            }
            if event.arrived {
                self.fire(event.entity, Trigger::Arrive, "");
            }
        }
    }
}
