//! Play an isolated copy of a document. Gameplay, scripts and physics share a fixed tick.
mod pilot;
mod take;
pub mod trace;
mod tracks;
mod walkers;
use crate::{
    audio::Cue,
    fracture::{self, Assembly},
    navigation::Steering,
    physics::{CookedBreak, Physics, STEP},
    render::Resources,
    scene::*,
    script::{ScriptInput, Scripts},
    terrain::{Field, Rng},
};
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::Arc,
};
use trace::{Outcome, Trace};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Input {
    #[serde(skip_serializing_if = "zero")]
    pub movement: Vec3,
    #[serde(skip_serializing_if = "zero")]
    pub look: Vec2,
    #[serde(skip_serializing_if = "zero")]
    pub sprint: bool,
    #[serde(skip_serializing_if = "zero")]
    pub jump: bool,
    #[serde(skip_serializing_if = "zero")]
    pub toggle_flight: bool,
    #[serde(skip_serializing_if = "zero")]
    pub interact: bool,
    #[serde(skip_serializing_if = "zero")]
    pub fire: bool,
    #[serde(skip_serializing_if = "zero")]
    pub respawn: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
}
fn zero<T: Default + PartialEq>(v: &T) -> bool {
    v == &T::default()
}
impl Input {
    pub fn clear_edges(&mut self) {
        self.jump = false;
        self.respawn = false;
        self.interact = false;
        self.toggle_flight = false;
        self.look = Vec2::ZERO;
        self.keys.clear();
    }
}
#[derive(Clone, Debug)]
pub struct Burst {
    pub position: Vec3,
    pub emitter: Emitter,
    pub count: usize,
}
#[derive(Clone)]
struct Pending {
    condition: Option<f32>,
    index: Option<usize>,
    due: f32,
    source: Id,
    action: Rule,
}
#[derive(Default)]
struct Logic {
    trace: Trace,
    inside: HashSet<(Id, usize)>,
    used: HashSet<(Id, usize)>,
    queue: VecDeque<Pending>,
    vars: HashMap<String, f32>,
}
pub struct Game {
    pub scene: Scene,
    pub camera: Camera,
    pub physics: Physics,
    pub field: Option<Arc<Field>>,
    pub steering: Steering,
    pub time: f32,
    pub ticks: u64,
    pub score: u32,
    pub won: bool,
    completed_at: Option<f32>,
    pub message: String,
    pub interaction: Option<Id>,
    pub guide: Option<(Id, f32)>,
    pub sounds: Vec<Cue>,
    pub bursts: Vec<Burst>,
    pub diagnostics: VecDeque<String>,
    pub next_scene: Option<String>,
    pub playing_sequence: Option<(usize, f32)>,
    pub health: HashMap<Id, f32>,
    pub flying: bool,
    pub grounded: bool,
    pub scripts: Scripts,
    trigger_logic: Logic,
    links: pilot::Links,
    debris: HashMap<Id, f32>,
    assemblies: HashMap<Id, Arc<CookedBreak>>,
    until_message: f32,
    vertical_speed: f32,
    next_fire: f32,
    step_distance: f32,
    gait: tracks::Gait,
    passage: crate::passage::Walk,
    take: Option<take::WalkTake>,
    pending_input: Input,
    accumulator: f32,
    seed: Rng,
}
impl Game {
    pub fn start(scene: &Scene, root: &Path, resources: Option<&Resources>) -> Result<Self> {
        scene.validate()?;
        let field = if let Some(t) = &scene.terrain {
            let stamps = crate::ecology::anchors(t, scene, &scene.poses());
            match resources.and_then(|r| r.field.as_ref()).filter(|f| &f.spec == t && f.anchors == stamps) {
                Some(f) => Some(f.clone()),
                None => Some(Arc::new(Field::build(t, root, stamps)?)),
            }
        } else {
            None
        };
        let mut steering = Steering::default();
        // Keep the exact same surface supports for collisions and future route rebuilds.
        // Headless game sessions have no renderer to provide the cooked placements.
        for layer in scene
            .entities
            .iter()
            .filter(|e| e.body.is_some() && e.scatter.as_ref().is_some_and(|s| s.on_mesh.is_some()))
        {
            let points = if let Some(set) = resources.and_then(|r| r.placements(layer.id)) {
                set.to_vec()
            } else {
                crate::terrain::surface::cook(scene, root, field.as_deref(), layer)?
            };
            steering.surfaces.insert(layer.id, points);
        }
        let mut start = scene.clone();
        walkers::initial(&mut start, field.as_deref());
        let physics = Physics::build_with(&start, field.as_deref(), resources, &steering.surfaces, root)?;
        let scripts = Scripts::load(root, scene)?;
        let health = scene.entities.iter().filter_map(|e| Some((e.id, e.breakable.as_ref()?.health))).collect();
        let mut s = Self {
            scene: start,
            camera: scene.spawn.clone(),
            physics,
            field,
            scripts,
            health,
            steering,
            time: 0.,
            ticks: 0,
            score: 0,
            won: false,
            completed_at: None,
            message: String::new(),
            interaction: None,
            guide: None,
            sounds: vec![],
            bursts: vec![],
            diagnostics: VecDeque::new(),
            next_scene: None,
            playing_sequence: scene.sequences.iter().position(|seq| seq.autoplay).map(|i| (i, 0.)),
            flying: scene.player.fly,
            grounded: false,
            trigger_logic: Logic::default(),
            links: Default::default(),
            debris: HashMap::new(),
            assemblies: HashMap::new(),
            until_message: 0.,
            vertical_speed: 0.,
            next_fire: 0.,
            step_distance: 0.,
            gait: tracks::Gait::new(scene),
            passage: Default::default(),
            take: None,
            pending_input: Input::default(),
            accumulator: 0.,
            seed: Rng(8152),
        };
        s.prepare_breakables(root, resources)?;
        let poses = s.scene.poses();
        for e in &scene.entities {
            let p = poses[&e.id];
            if p.active {
                if let Some(sound) = e.sound.as_ref().filter(|m| m.autoplay) {
                    s.sounds.push(Cue { id: e.id, position: p.position(), sound: sound.clone() });
                }
                s.fire(e.id, Trigger::Start, "");
            }
        }
        s.drain_actions();
        if let Some(f) = s.field.as_ref().filter(|_| !s.flying && s.pilot().is_none()) {
            s.camera.position.y =
                s.camera.position.y.max(f.height(s.camera.position.xz()) + scene.player.eye_height + 0.02);
        }
        s.update_interaction();
        Ok(s)
    }
    fn prepare_breakables(&mut self, root: &Path, resources: Option<&Resources>) -> Result<()> {
        let mut cooked = HashMap::new();
        let poses = self.scene.poses();
        let mut notes = vec![];
        for e in &self.scene.entities {
            let (Some(mesh), Some(b)) = (&e.mesh, &e.breakable) else {
                continue;
            };
            if b.fragments == 0 || b.fracture.pattern == BreakPattern::Chips || e.scatter.is_some() {
                continue;
            }
            let scale = poses[&e.id].model.to_scale_rotation_translation().0;
            let key = (
                &mesh.source,
                mesh.part,
                b.fragments,
                serde_json::to_string(&b.fracture)?,
                scale.to_array().map(|s| (s as f64 * 1e5).round() as i64),
            );
            if let Some(cached) = cooked.get(&key) {
                self.assemblies.insert(e.id, Arc::clone(cached));
                continue;
            }
            let local;
            let model = match resources.and_then(|r| r.model(&mesh.source)) {
                Some(m) => m,
                None => {
                    local = crate::assets::load(root, &mesh.source)?;
                    &local
                }
            };
            match fracture::cut(model, mesh.part, b) {
                Ok(assembled) => {
                    let assembly = Arc::new(CookedBreak::new(assembled, scale));
                    self.assemblies.insert(e.id, Arc::clone(&assembly));
                    cooked.insert(key, assembly);
                }
                Err(error) => notes.push(format!("{} uses chip debris. {error}", e.name)),
            }
        }
        for note in notes {
            self.note(note);
        }
        Ok(())
    }
    pub fn assembly(&self, id: Id) -> Option<&Assembly> {
        self.assemblies.get(&id).map(|a| &a.assembly)
    }
    pub fn note(&mut self, text: impl Into<String>) {
        self.diagnostics.push_back(text.into());
        while self.diagnostics.len() > 80 {
            self.diagnostics.pop_front();
        }
    }
    pub fn advance(&mut self, dt: f32, input: Input) -> u32 {
        let pending = &mut self.pending_input;
        pending.movement = input.movement;
        pending.look += input.look;
        pending.sprint = input.sprint;
        pending.fire |= input.fire;
        pending.jump |= input.jump;
        pending.respawn |= input.respawn;
        pending.interact |= input.interact;
        pending.toggle_flight |= input.toggle_flight;
        pending.keys.extend(input.keys);
        self.accumulator += dt.clamp(0., 0.2);
        let mut steps = 0;
        while self.accumulator + 1e-6 >= STEP && steps < 12 {
            let mut sample = std::mem::take(&mut self.pending_input);
            self.tick(&sample);
            self.sample_walk(&sample);
            sample.clear_edges();
            sample.fire = input.fire;
            self.pending_input = sample;
            self.accumulator -= STEP;
            steps += 1;
        }
        if steps > 0 {
            self.pending_input.fire = false;
        }
        steps
    }
    pub fn passage(&self) -> Option<crate::passage::Passage> {
        if let Some((index, t)) = self.playing_sequence {
            return self.scene.sequences.get(index)?.passage((t - STEP).max(0.));
        }
        self.passage.sample()
    }
    pub fn respawn(&mut self) {
        if self.pilot().is_some() {
            self.reset_machine();
            return;
        }
        self.passage.clear();
        self.camera = self.scene.spawn.clone();
        self.step_distance = 0.;
        self.vertical_speed = 0.;
        self.grounded = false;
        self.playing_sequence = None;
        if let Some(f) = &self.field {
            self.camera.position.y = self
                .camera
                .position
                .y
                .max(f.height(self.camera.position.xz()) + self.scene.player.eye_height + 0.02);
        }
    }
    fn move_player(&mut self, input: &Input) {
        let cfg = &self.scene.player;
        if input.toggle_flight && cfg.allow_flight {
            self.flying = !self.flying;
            self.vertical_speed = 0.;
        }
        self.camera.yaw = (self.camera.yaw + input.look.x).rem_euclid(360.);
        self.camera.pitch = (self.camera.pitch - input.look.y).clamp(-89., 89.);
        let previous = self.camera.position;
        let forward = self.camera.forward();
        let right = if self.flying { self.camera.right() } else { forward.cross(Vec3::Y).normalize_or_zero() };
        let mut motion = right * input.movement.x;
        if self.flying {
            motion += forward * input.movement.z + Vec3::Y * input.movement.y;
        } else {
            motion += Vec3::new(forward.x, 0., forward.z).normalize_or_zero() * input.movement.z;
        }
        let speed = cfg.speed * if input.sprint { 1.85 } else { 1. };
        let mut delta = motion.clamp_length_max(1.) * STEP * speed;
        if self.flying {
            self.camera.position += delta;
            if let Some(area) = &cfg.area {
                let p = area.constrain(self.camera.position.xz(), cfg.radius);
                self.camera.position.x = p.x;
                self.camera.position.z = p.y;
            }
        } else {
            if input.jump && self.grounded {
                self.vertical_speed = cfg.jump;
                self.grounded = false;
            }
            self.vertical_speed = (self.vertical_speed - cfg.gravity * STEP).max(-46.);
            delta.y = self.vertical_speed * STEP;
            let fall_speed = if self.grounded { 0. } else { -self.vertical_speed };
            // Constrain the intended step before collision. Otherwise
            // stepping around a trunk and projecting back onto the path
            // can push the capsule through the far side of the trunk.
            if let Some(area) = &cfg.area {
                let p = area.constrain((previous + delta).xz(), cfg.radius) - previous.xz();
                delta.x = p.x;
                delta.z = p.y;
            }
            let (mut eye, grounded, touched) = self.physics.walk(cfg, previous, delta);
            if let Some(area) = &cfg.area {
                let p = area.constrain(eye.xz(), cfg.radius);
                eye.x = p.x;
                eye.z = p.y;
            }
            self.grounded = grounded && self.vertical_speed <= 0.;
            if let Some(f) = &self.field
                && f.contains(eye.xz())
            {
                let ground = f.height(eye.xz()) + cfg.eye_height + 0.012;
                if eye.y < ground {
                    eye.y = ground;
                    self.grounded = true;
                }
            }
            if self.grounded || (delta.y > 0. && eye.y - previous.y < delta.y * 0.1) {
                self.vertical_speed = 0.;
            }
            self.camera.position = eye;
            for id in touched {
                self.physics.impulse(id, motion * 1.7);
            }
            if self.grounded {
                self.walking_contact(previous, eye, fall_speed);
            }
            if self.camera.position.y < -85. {
                self.respawn();
            }
        }
    }
    /// Camera-relative depth on the physics surface. A median over a narrow
    /// cross rejects small occluders. Filter lens extension (dioptres), so
    /// looking up from one's feet to a long vista doesn't snap through focus.
    fn autofocus(&mut self) {
        let speed = self.scene.player.autofocus;
        if speed <= 0. {
            return;
        }
        let cam = &self.camera;
        let default = || Lens::from_post(&self.scene.post);
        let lens = self.scene.spawn.lens.as_ref().cloned().unwrap_or_else(default);
        if lens.aperture <= 0. {
            return;
        }
        let forward = cam.forward();
        let side = cam.right() * 0.026;
        let up = cam.up() * 0.026;
        let mut depth = [Vec3::ZERO, side, -side, up, -up].map(|v| {
            self.physics
                .cast(cam.position, forward + v, lens.focus + 0.1)
                .map_or(lens.focus, |hit| (hit.point - cam.position).dot(forward).clamp(0.05, lens.focus))
        });
        depth.sort_by(f32::total_cmp);
        let old = cam.lens.as_ref().unwrap_or(&lens).focus;
        let t = 1. - (-speed * STEP).exp();
        let focus = 1. / ((1. - t) / old + t / depth[2]);
        self.camera.lens = Some(Lens { focus: focus.clamp(0.05, lens.focus), ..lens });
    }
    /// A waypoint follows the animated object. Its distance is measured
    /// from the player or linked machine, independent of camera zoom.
    pub fn waypoint(&self) -> Option<(Vec3, f32)> {
        let Some((id, raise)) = self.guide else {
            if !self.scene.player.guide_goals || self.won || self.interaction.is_some() {
                return None;
            }
            let poses = self.scene.poses();
            let from = self.player_position();
            let (target, range) = self
                .scene
                .entities
                .iter()
                .filter_map(|e| {
                    let p = poses.get(&e.id)?;
                    if !p.active
                        || !p.visible
                        || !e.rules.iter().enumerate().any(|(i, r)| {
                            r.when == Trigger::Interact
                                && r.action == Action::Score
                                && self.trigger_logic.eligible(e.id, i, r)
                        })
                    {
                        return None;
                    }
                    let q = e.body.as_ref().map_or(p.position(), |b| p.model.transform_point3(b.offset));
                    Some((q, q.distance(from)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            return Some((target, range));
        };
        let pose = *self.scene.poses().get(&id)?;
        if !pose.active {
            return None;
        }
        let p = pose.position();
        Some((p + Vec3::Y * raise, self.player_position().distance(p)))
    }
    fn update_interaction(&mut self) {
        let poses = self.scene.poses();
        let origin = self.camera.position;
        let forward = self.camera.forward();
        let range = self.scene.player.reach;
        let pilot = self.pilot();
        let body = self.player_position();
        let hit = self.physics.cast_except(origin, forward, range + body.distance(origin), pilot);
        let mut best = 0.;
        let mut pick = None;
        for e in &self.scene.entities {
            let Some(p) = poses.get(&e.id) else { continue };
            if !p.active || !p.visible || pilot == Some(e.id) {
                continue;
            }
            let enabled =
                e.rules.iter().enumerate().any(|(index, r)| {
                    r.when == Trigger::Interact && self.trigger_logic.eligible(e.id, index, r)
                });
            if !enabled && e.script.is_empty() {
                continue;
            }
            let center = e.body.as_ref().map_or(p.position(), |b| p.model.transform_point3(b.offset));
            let v = center - origin;
            let dist = v.length();
            if hit.is_some_and(|h| h.id == e.id && h.point.distance(body) <= range) {
                pick = Some(e.id);
                break;
            }
            if body.distance(center) > range || dist < 0.001 {
                continue;
            }
            let alignment = forward.dot(v / dist);
            if alignment < 0.84 {
                continue;
            }
            if self
                .physics
                .cast_except(origin, v, dist, pilot)
                .is_some_and(|h| h.id != e.id && h.distance < dist - 0.28)
                || (pilot.is_some()
                    && self
                        .physics
                        .cast_except(body, center - body, body.distance(center), pilot)
                        .is_some_and(|h| h.id != e.id && h.distance < body.distance(center) - 0.28))
            {
                continue;
            }
            let value = alignment - 0.078 * dist;
            if value > best {
                pick = Some(e.id);
                best = value;
            }
        }
        self.interaction = pick;
    }
    fn fire(&mut self, id: Id, trigger: Trigger, event: &str) {
        if let Some(e) = self.scene.get(id) {
            for (index, r) in e.rules.iter().enumerate() {
                if r.when != trigger || (!r.event.is_empty() && r.event != event) {
                    continue;
                }
                self.trigger_logic.schedule(self.time, id, index, r);
            }
        }
    }
    pub fn logic_trace(&self) -> &Trace {
        &self.trigger_logic.trace
    }
    pub fn take_logic_trace(&mut self) -> Trace {
        std::mem::take(&mut self.trigger_logic.trace)
    }
    pub fn variables(&self) -> &HashMap<String, f32> {
        &self.trigger_logic.vars
    }
    pub fn signal(&mut self, name: &str) {
        let poses = self.scene.poses();
        for e in &self.scene.entities {
            if !poses[&e.id].active {
                continue;
            }
            for (i, r) in e.rules.iter().enumerate() {
                if r.when == Trigger::Signal && r.event == name {
                    self.trigger_logic.schedule(self.time, e.id, i, r);
                }
            }
        }
    }
    fn tick_actions(&mut self, input: &Input) {
        let poses = self.scene.poses();
        let actor = self.player_position();
        for e in &self.scene.entities {
            let Some(p) = poses.get(&e.id).filter(|p| p.active) else { continue };
            for (i, r) in e.rules.iter().enumerate() {
                let fire = match r.when {
                    Trigger::Enter | Trigger::Leave => {
                        let inside = actor.distance(p.position()) <= r.radius;
                        let key = (e.id, i);
                        let changed = if inside {
                            self.trigger_logic.inside.insert(key)
                        } else {
                            self.trigger_logic.inside.remove(&key)
                        };
                        changed && inside == (r.when == Trigger::Enter)
                    }
                    Trigger::Timer => self.ticks.is_multiple_of((r.interval / STEP).round().max(1.) as u64),
                    Trigger::Key => input.keys.iter().any(|k| k.eq_ignore_ascii_case(&r.event)),
                    _ => false,
                };
                if fire {
                    self.trigger_logic.schedule(self.time, e.id, i, r);
                }
            }
        }
        self.drain_actions();
    }
    fn drain_actions(&mut self) {
        let mut processed = 0;
        while let Some(i) = self.trigger_logic.queue.iter().position(|a| a.due <= self.time) {
            let Pending { source, condition, index, action: r, .. } =
                self.trigger_logic.queue.remove(i).unwrap();
            if let Some(i) = index {
                self.trigger_logic.trace.add(
                    self.time,
                    source,
                    i,
                    &r,
                    if processed >= 256 { Outcome::CycleLimit } else { Outcome::Fired },
                    condition,
                );
            }
            if processed >= 256 {
                self.trigger_logic.queue.clear();
                self.note("Stopped a cyclic or oversized event chain");
                break;
            }
            processed += 1;
            let id = if r.target == 0 { source } else { r.target };
            let p = self.scene.poses().get(&id).map_or(Vec3::ZERO, |p| p.position());
            match r.action {
                Action::SetVariable => {
                    self.trigger_logic.vars.insert(r.text, r.value);
                }
                Action::AddVariable => *self.trigger_logic.vars.entry(r.text).or_default() += r.value,
                Action::Signal => self.signal(&r.text),
                Action::SetSun => self.scene.environment.sun_altitude = r.value.clamp(-90., 90.),
                Action::SetRain => {
                    self.scene.environment.rain = r.value.clamp(0., 1.);
                    self.scene.environment.wetness = self.scene.environment.rain;
                }
                Action::LoadScene => self.next_scene = Some(r.text),
                Action::Respawn => self.respawn(),
                Action::Pilot => {
                    if let Err(err) = self.connect(id) {
                        self.note(err.to_string());
                    }
                }
                Action::Disconnect => self.disconnect(),
                Action::Objective => self.scene.player.objective = r.text,
                Action::Guide => self.guide = Some((id, r.value)),
                Action::ClearGuide => self.guide = None,
                Action::Message => self.notify(r.text, r.value.max(1.)),
                Action::Win => {
                    self.won = true;
                    self.notify(r.text, 8.);
                }
                Action::Sequence => {
                    if let Some(i) = self.scene.sequences.iter().position(|s| s.name == r.text) {
                        self.playing_sequence = Some((i, 0.));
                    }
                }
                Action::Impulse => self.physics.impulse(id, r.vector),
                Action::Damage => self.damage(id, r.value, p),
                Action::Explode => self.destroy(id, p),
                Action::Spawn => {
                    if let Err(err) = self.spawn_copy(id, r.vector) {
                        self.note(err.to_string());
                    }
                }
                Action::Collect | Action::Score => {
                    let poses = self.scene.poses();
                    if poses.get(&id).is_some_and(|p| p.active) {
                        if r.action == Action::Collect {
                            self.set_active(id, false);
                        }
                        self.score = self.score.saturating_add(r.value.max(1.) as u32);
                        self.sounds.push(Cue::effect("pulse", p, 0.86));
                        if r.action == Action::Collect {
                            self.bursts.push(Burst {
                                position: p,
                                emitter: Emitter { color: Vec3::new(0.24, 0.89, 1.), ..Default::default() },
                                count: 32,
                            });
                        }
                        let goal =
                            !self.won && self.scene.player.goal > 0 && self.score >= self.scene.player.goal;
                        if goal {
                            self.won = true;
                        }
                        let poses = self.scene.poses();
                        for e in &self.scene.entities {
                            if !poses[&e.id].active {
                                continue;
                            }
                            for (i, rule) in e.rules.iter().enumerate() {
                                if rule.when == Trigger::Collected || (goal && rule.when == Trigger::Goal) {
                                    self.trigger_logic.schedule(self.time, e.id, i, rule);
                                }
                            }
                        }
                        self.notify(r.text, 2.);
                    }
                }
                Action::PlaySound => {
                    if let Some(sound) = self.scene.get(id).and_then(|e| e.sound.clone()) {
                        self.sounds.push(Cue { id, position: p, sound });
                    } else if !r.text.is_empty() {
                        self.sounds.push(Cue::effect(&r.text, p, r.value));
                    }
                }
                Action::Emit => {
                    let emitter = self.scene.get(id).and_then(|e| e.emitter.clone()).unwrap_or_default();
                    self.bursts.push(Burst { position: p, emitter, count: r.value.clamp(1., 4096.) as usize });
                }
                Action::Disable | Action::Enable => self.set_active(id, r.action == Action::Enable),
                _ => {
                    if matches!(r.action, Action::RestartPath | Action::FollowPath) {
                        self.release_machine(id);
                    }
                    if let Some(e) = self.scene.get_mut(id) {
                        match r.action {
                            Action::FollowPath | Action::PausePath | Action::RestartPath => {
                                if let Some(w) = &mut e.walker {
                                    w.playing = r.action != Action::PausePath;
                                    if r.action == Action::RestartPath {
                                        w.live = None;
                                    }
                                }
                            }
                            Action::Animate => {
                                let a = e.animation.get_or_insert_default();
                                a.playing = true;
                                a.clip = r.value.max(0.) as usize;
                                a.offset = -self.time * a.speed;
                            }
                            Action::Translate => e.transform.position += r.vector,
                            Action::Rotate => e.transform.rotation += r.vector,
                            Action::Show => e.visible = true,
                            Action::Hide => e.visible = false,
                            Action::Toggle => e.visible = !e.visible,
                            _ => {}
                        }
                        if e.body.is_some() && matches!(r.action, Action::Translate | Action::Rotate) {
                            self.physics.teleport(id, self.scene.poses()[&id].model);
                        }
                    }
                }
            }
        }
    }
    fn set_active(&mut self, id: Id, yes: bool) {
        if !yes && self.pilot() == Some(id) {
            self.disconnect();
        }
        if let Some(e) = self.scene.get_mut(id) {
            e.active = yes;
        }
        let poses = self.scene.poses();
        for child in self.scene.descendants(id) {
            if let Some(p) = poses.get(&child) {
                self.physics.set_enabled(child, p.active);
            }
        }
        if self.interaction.is_some_and(|pick| poses.get(&pick).is_none_or(|p| !p.active)) {
            self.interaction = None;
        }
    }
    fn notify(&mut self, text: String, duration: f32) {
        if !text.is_empty() {
            self.message = text;
            self.until_message = self.time + duration;
        }
    }
    fn spawn_copy(&mut self, id: Id, delta: Vec3) -> Result<Id> {
        ensure!(self.scene.entities.len() < MAX_ENTITIES, "Entity budget exhausted");
        let mut e =
            self.scene.get(id).cloned().ok_or_else(|| anyhow::anyhow!("Missing spawn template {id}"))?;
        ensure!(
            e.scatter.is_none() && e.script.is_empty(),
            "Spawn templates support single objects without external scripts"
        );
        e.id = self.scene.next_id();
        e.active = true;
        e.transform.position += delta;
        let new_id = e.id;
        let m = self.scene.poses()[&e.parent].model * e.transform.matrix();
        self.physics.insert(&e, m, true, None)?;
        if let Some(b) = &e.breakable {
            self.health.insert(new_id, b.health);
        }
        if let Some(a) = self.assemblies.get(&id).cloned() {
            self.assemblies.insert(new_id, a);
        }
        self.scene.entities.push(e);
        Ok(new_id)
    }
    pub fn damage(&mut self, id: Id, amount: f32, point: Vec3) {
        if !self.scene.get(id).is_some_and(|e| e.active) {
            return;
        }
        self.fire(id, Trigger::Hit, "");
        if let Some(hp) = self.health.get_mut(&id) {
            *hp -= amount.max(0.);
            if *hp <= 0. {
                self.destroy(id, point);
            }
        }
    }
    fn destroy(&mut self, id: Id, point: Vec3) {
        let Some(e) = self.scene.get(id).filter(|e| e.active).cloned() else { return };
        let b = e.breakable.clone().unwrap_or_default();
        let poses = self.scene.poses();
        let matrix = poses[&id].model;
        let (scale, rotation, _) = matrix.to_scale_rotation_translation();
        let (extent, offset) = e.body.as_ref().map_or((Vec3::ONE, Vec3::ZERO), |b| (b.extents * 2., b.offset));
        let center = matrix.transform_point3(offset);
        self.fire(id, Trigger::Destroyed, "");
        self.set_active(id, false);
        self.sounds.push(Cue::effect("rupture", center, 0.94));
        self.bursts.extend([
            Burst {
                position: center,
                emitter: Emitter {
                    speed: 4.,
                    gravity: -8.,
                    size: 0.055,
                    spread: 1.75,
                    life: 0.75,
                    strength: 6.,
                    ..Default::default()
                },
                count: 74,
            },
            Burst {
                position: center,
                emitter: Emitter {
                    effect: Effect::Smoke,
                    color: Vec3::new(0.27, 0.235, 0.193),
                    speed: 1.5,
                    gravity: -0.26,
                    size: 0.34,
                    spread: 1.34,
                    life: 2.9,
                    strength: 0.49,
                    ..Default::default()
                },
                count: 24,
            },
        ]);
        if b.crater > 0.
            && let Some(f) = &mut self.field
        {
            let stroke = Stroke {
                tool: Brush::Lower,
                center: center.xz(),
                radius: b.crater,
                amount: b.crater * 0.36,
                ..Default::default()
            };
            Arc::make_mut(f).apply(&stroke);
            self.scene.terrain.as_mut().unwrap().strokes.push(stroke);
            self.physics.update_ground(f);
            self.steering.nav = None;
        }
        if b.blast_radius > 0. {
            for body in &self.scene.entities {
                if !body.active || body.id == id {
                    continue;
                }
                let to = poses[&body.id].position() - center;
                let weight = (1. - to.length() / b.blast_radius).clamp(0., 1.);
                if weight <= 0. {
                    continue;
                }
                self.physics.impulse(body.id, (to.normalize_or_zero() + Vec3::Y * 0.32) * b.impulse * weight);
                if body.breakable.is_some() {
                    self.trigger_logic.queue.push_back(Pending {
                        index: None,
                        condition: None,
                        source: body.id,
                        due: self.time + 0.06,
                        action: Rule {
                            action: Action::Damage,
                            value: weight * b.health * 1.6,
                            ..Default::default()
                        },
                    });
                }
            }
        }
        let available = 768usize
            .saturating_sub(self.debris.len())
            .min(MAX_ENTITIES.saturating_sub(self.scene.entities.len()))
            .min(16_000_000u32.saturating_sub(self.scene.next_id()) as usize);
        if let Some(assembly) = self.assemblies.get(&id).cloned() {
            let inherited = self.physics.velocity(id).unwrap_or_default();
            let density = e.body.as_ref().map_or(1., |body| body.density);
            let friction = e.body.as_ref().map_or(0.65, |body| body.friction);
            for (index, (next, piece)) in
                (self.scene.next_id()..).zip(assembly.assembly.fragments.iter().take(available)).enumerate()
            {
                let Ok(mut part) = piece.entity(&e, next, matrix) else {
                    continue;
                };
                let bounds = piece.0.model.bounds(-1);
                let falloff = (part.transform.position - point).normalize_or_zero();
                let radial = (part.transform.position - center).normalize_or_zero();
                let speed = inherited
                    + (falloff * 0.42 + radial * 0.75 + self.seed.sphere() * 0.22 + Vec3::Y * 0.48) * b.impulse;
                let body = Body {
                    shape: Collider::Hull,
                    motion: MotionType::Dynamic,
                    extents: bounds.half().max(Vec3::splat(0.001)),
                    density,
                    friction,
                    bounce: 0.23,
                    velocity: speed,
                    ccd: true,
                    ..Default::default()
                };
                part.body = Some(body);
                if let Err(error) = self.physics.insert_fragment(&mut part, &assembly, index) {
                    self.note(format!("Debris skipped. {error}"));
                    continue;
                }
                self.physics.spin(next, self.seed.sphere() * b.impulse.min(8.) * 1.35);
                self.debris.insert(next, self.time + b.lifetime.max(0.15));
                self.scene.entities.push(part);
            }
            return;
        }
        let count = b.fragments.min(96).min(available as u32);
        let divisions = (count as f32).cbrt().ceil().max(1.) as u32;
        for (next, k) in (self.scene.next_id()..).zip(0..count) {
            let coord = Vec3::new(
                (k % divisions) as f32,
                ((k / divisions) % divisions) as f32,
                (k / (divisions * divisions)) as f32,
            );
            let local = (coord + Vec3::splat(0.5)) / divisions as f32 - Vec3::splat(0.5);
            let position = matrix.transform_point3(offset + extent * local);
            let mut part = Entity::new(next, "Fragment", position).with_mesh("cube");
            part.transform.set_quat(rotation);
            part.transform.scale =
                (extent * scale.abs() / divisions as f32 * self.seed.range(0.49, 0.91)).max(Vec3::splat(0.036));
            if let Some(mesh) = &e.mesh {
                let frag = part.mesh.as_mut().unwrap();
                frag.surface = mesh.surface.clone();
                frag.material = mesh.material.clone();
            }
            let speed = ((position - point).normalize_or_zero() + self.seed.sphere() * 0.82 + Vec3::Y * 0.76)
                * b.impulse;
            part.body = Some(Body {
                motion: MotionType::Dynamic,
                bounce: 0.32,
                velocity: speed,
                ccd: true,
                ..Default::default()
            });
            if self.physics.insert(&part, part.transform.matrix(), true, None).is_ok() {
                self.physics.spin(part.id, self.seed.sphere() * 9.);
                self.debris.insert(part.id, self.time + b.lifetime.max(0.15));
                self.scene.entities.push(part);
            }
        }
    }
    pub fn finishing(&self) -> bool {
        self.won && !self.scene.player.completion.is_empty()
    }

    /// Let the final contact settle. A running sequence owns the camera
    /// until it finishes or is explicitly skipped.
    pub fn results_ready(&self) -> bool {
        self.completed_at.is_some_and(|t| self.time - t >= 1.35)
    }

    pub fn results_opacity(&self) -> f32 {
        self.completed_at.map_or(0., |t| crate::terrain::smooth(1.35, 1.74, self.time - t))
    }

    fn tick(&mut self, input: &Input) {
        let finishing = self.finishing();
        let end_input;
        let input = if finishing {
            end_input = Input {
                keys: input
                    .keys
                    .iter()
                    .filter(|k| self.playing_sequence.is_some() && k.eq_ignore_ascii_case("Enter"))
                    .cloned()
                    .collect(),
                ..Default::default()
            };
            &end_input
        } else {
            input
        };
        if input.respawn {
            self.respawn();
        }
        let start_time = self.time;
        self.time += STEP;
        self.ticks += 1;
        if self.time >= self.until_message {
            self.message.clear();
        }
        self.drive(input, self.playing_sequence.is_none());
        if self.playing_sequence.is_none() && self.pilot().is_none() {
            self.move_player(input);
            if !finishing {
                self.autofocus();
            }
            if self.flying { self.passage.clear() } else { self.passage.advance(self.camera.position) }
        } else {
            self.passage.clear();
        }
        let env = &mut self.scene.environment;
        if env.day_minutes > 0. {
            env.sun_azimuth = (env.sun_azimuth + STEP * 6. / env.day_minutes).rem_euclid(360.);
            env.sun_altitude = (env.sun_azimuth - 90.).to_radians().sin() * 62.;
        }
        self.update_interaction();
        let activate = if input.interact && self.playing_sequence.is_none() { self.interaction } else { None };
        if let Some(id) = activate {
            self.fire(id, Trigger::Interact, "");
        }
        let mut hit_id = None;
        if self.playing_sequence.is_none()
            && input.fire
            && self.time >= self.next_fire
            && self.scene.player.damage > 0.
        {
            self.next_fire = self.time + 0.22;
            let dir = self.camera.forward();
            if let Some(hit) = self.physics.cast_except(self.camera.position, dir, 95., self.pilot()) {
                hit_id = Some(hit.id);
                if hit.id == 0 && self.scene.soil.footsteps {
                    self.track(Imprint {
                        center: hit.point.xz(),
                        kind: Print::Impact,
                        length: 0.113,
                        yaw: self.camera.yaw,
                        pressure: 1.56,
                        bearing: None,
                    });
                }
                self.physics.impulse(hit.id, dir * 3.2);
                self.damage(hit.id, self.scene.player.damage, hit.point);
                self.sounds.push(Cue::effect("impact", hit.point, 0.8));
                self.bursts.push(Burst {
                    position: hit.point + hit.normal * 0.035,
                    emitter: Emitter { gravity: -5., life: 0.36, ..Default::default() },
                    count: 12,
                });
            }
        }
        let poses = self.scene.poses();
        crate::audio::drops(
            &self.scene,
            self.field.as_deref(),
            &poses,
            self.camera.position,
            start_time..self.time,
            |_, cue| self.sounds.push(cue),
        );
        let mut outputs = vec![];
        let player = self.player_position();
        for e in &mut self.scene.entities {
            if !poses[&e.id].active {
                continue;
            }
            if let Some(a) = &e.animation
                && a.playing
            {
                e.transform.rotation += a.spin * STEP * a.speed;
                let angle = (self.time * a.speed + a.offset) * std::f32::consts::TAU;
                e.transform.position.y +=
                    a.bob * (angle.sin() - (angle - STEP * a.speed * std::f32::consts::TAU).sin());
            }
            if !e.script.is_empty() {
                let si = ScriptInput {
                    dt: STEP,
                    time: self.time,
                    player,
                    interact: activate == Some(e.id),
                    hit: hit_id == Some(e.id),
                    score: self.score,
                };
                let out = self.scripts.run(e, &si);
                outputs.push((e.id, out));
            }
        }
        for (id, output) in outputs {
            match output {
                Ok(out) => {
                    if !out.message.is_empty() {
                        self.notify(out.message, 2.3);
                    }
                    if !out.signal.is_empty() {
                        self.signal(&out.signal);
                    }
                    if out.impulse != Vec3::ZERO {
                        self.physics.impulse(id, out.impulse);
                    }
                }
                Err(err) => self.note(err.to_string()),
            }
        }
        self.tick_actions(input);
        let actor = self.player_position();
        self.steering.tick(&mut self.scene, self.field.as_deref(), actor, STEP);
        if let Some((i, mut t)) = self.playing_sequence {
            if let Some(seq) = self.scene.sequences.get(i) {
                let skip = input.keys.iter().any(|k| k.eq_ignore_ascii_case("Enter"));
                if skip || t + STEP >= seq.duration {
                    t = seq.duration;
                }
                seq.apply(t, &mut self.camera, &mut self.scene.entities);
                let marks = if !skip {
                    self.sounds.extend(seq.cues(&self.scene, t, t + STEP));
                    seq.contacts_between(t, t + STEP)
                        .iter()
                        .flat_map(|c| c.marks.iter().cloned())
                        .collect::<Vec<_>>()
                } else {
                    vec![]
                };
                self.playing_sequence = if t < seq.duration {
                    Some((i, t + STEP))
                } else if seq.looping && !skip {
                    Some((i, 0.))
                } else {
                    None
                };
                for mark in marks {
                    self.track(mark);
                }
                if self.playing_sequence.is_none() {
                    self.vertical_speed = 0.;
                    self.grounded = false;
                    if !self.finishing() {
                        self.camera.lens = self.scene.spawn.lens.clone();
                    }
                }
            } else {
                self.playing_sequence = None;
            }
        }
        self.walk_machines();
        let pairs = self.physics.step(&mut self.scene);
        for (a, b) in pairs {
            let tag = self.scene.get(b).map_or(String::new(), |e| e.tag.clone());
            self.fire(a, Trigger::Contact, &tag);
            let tag = self.scene.get(a).map_or(String::new(), |e| e.tag.clone());
            self.fire(b, Trigger::Contact, &tag);
        }
        self.drain_actions();
        if !self.debris.is_empty() {
            self.scene.entities.retain(|e| {
                if self.debris.get(&e.id).is_some_and(|&end| self.time >= end) {
                    self.physics.remove(e.id);
                    self.debris.remove(&e.id);
                    false
                } else {
                    true
                }
            });
        }
        if self.finishing() && self.playing_sequence.is_none() {
            self.completed_at.get_or_insert(self.time);
        } else {
            self.completed_at = None;
        }
        self.sounds.truncate(256);
        self.bursts.truncate(256);
    }
}
impl Logic {
    fn eligible(&self, id: Id, i: usize, r: &Rule) -> bool {
        self.blocked(id, i, r).is_none()
    }
    fn blocked(&self, id: Id, i: usize, r: &Rule) -> Option<Outcome> {
        if r.once && self.used.contains(&(id, i)) {
            Some(Outcome::Used)
        } else if !r.variable.is_empty() && self.vars.get(&r.variable).copied().unwrap_or(0.) < r.minimum {
            Some(Outcome::Condition)
        } else if self.queue.len() >= 4096 {
            Some(Outcome::QueueFull)
        } else {
            None
        }
    }
    fn schedule(&mut self, time: f32, id: Id, i: usize, r: &Rule) {
        let value = (!r.variable.is_empty()).then(|| self.vars.get(&r.variable).copied().unwrap_or(0.));
        if let Some(outcome) = self.blocked(id, i, r) {
            self.trace.add(time, id, i, r, outcome, value);
            return;
        }
        if r.once {
            self.used.insert((id, i));
        }
        self.queue.push_back(Pending {
            condition: value,
            index: Some(i),
            due: time + r.delay.max(0.),
            source: id,
            action: r.clone(),
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> Scene {
        let mut s = Scene {
            terrain: Some(Terrain { resolution: 32, size: 32., ..Default::default() }),
            ..Default::default()
        };
        s.spawn.position = Vec3::new(0., 1.7, 2.5);
        s.spawn.pitch = 0.;
        s.player.goal = 1;
        let mut beacon = Entity::new(1, "Beacon", Vec3::new(0., 1.5, 0.)).with_mesh("cube");
        beacon.body = Some(Body::default());
        beacon.rules.push(Rule { when: Trigger::Interact, action: Action::Collect, ..Default::default() });
        s.entities.push(beacon);
        s
    }
    #[test]
    fn play_is_isolated_and_input_edges_are_not_lost() {
        let s = setup();
        let mut g = Game::start(&s, Path::new("."), None).unwrap();
        assert_eq!(g.advance(0.005, Input { interact: true, ..Default::default() }), 0);
        g.advance(0.026, Input::default());
        assert!(g.won && !g.scene.entities[0].active && s.entities[0].active);
        assert_eq!(g.score, 1);
    }
    #[test]
    fn destruction_craters_and_removes_debris() {
        let mut s = setup();
        s.entities[0].breakable =
            Some(Breakable { crater: 2., fragments: 8, lifetime: 0.1, ..Default::default() });
        let mut g = Game::start(&s, Path::new("."), None).unwrap();
        g.damage(1, 30., Vec3::Y);
        assert_eq!(g.scene.entities.len(), 9);
        assert!(g.field.as_ref().unwrap().height(Vec2::ZERO) < -0.5);
        assert!(s.terrain.unwrap().strokes.is_empty());
        for _ in 0..10 {
            g.advance(STEP, Input::default());
        }
        assert_eq!(g.scene.entities.len(), 1);
    }
    #[test]
    fn delayed_signal_and_animation() {
        let mut s = setup();
        s.entities[0].rules = vec![
            Rule {
                when: Trigger::Start,
                action: Action::Signal,
                text: "open".into(),
                delay: 0.05,
                ..Default::default()
            },
            Rule {
                when: Trigger::Signal,
                event: "open".into(),
                action: Action::Translate,
                vector: Vec3::Y,
                ..Default::default()
            },
        ];
        let mut g = Game::start(&s, Path::new("."), None).unwrap();
        assert_eq!(g.scene.entities[0].transform.position.y, 1.5);
        g.advance(0.1, Input::default());
        assert_eq!(g.scene.entities[0].transform.position.y, 2.5);
    }
}
