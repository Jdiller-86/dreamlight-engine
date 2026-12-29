//! Audio events, sample cache and camera-relative stereo spatialization.
use crate::{physics::Physics, scene::*, terrain::Rng};
use anyhow::{Result, ensure};
use glam::Vec3;
use kira::{
    AudioManager, AudioManagerSettings, Decibels, DefaultBackend, Frame, Panning, Tween,
    sound::{
        PlaybackState,
        static_sound::{StaticSoundData, StaticSoundHandle},
    },
};
use std::{collections::HashMap, path::Path, time::Duration};

pub const SYNTH: &[&str] = &["wind", "brook", "step", "impact", "rupture", "pulse", "switch"];
#[derive(Clone, Debug)]
pub struct Cue {
    pub id: Id,
    pub position: Vec3,
    pub sound: Sound,
}
impl Cue {
    pub fn effect(clip: &str, p: Vec3, gain: f32) -> Self {
        Self { id: 0, position: p, sound: Sound { clip: clip.into(), gain, radius: 28., ..Default::default() } }
    }
}
/// Sound is tied to the water hit. Use the same seeded release as the
/// renderer and a half-open interval so adjacent ticks never duplicate it.
pub(crate) fn drops(
    scene: &Scene,
    field: Option<&crate::terrain::Field>,
    poses: &HashMap<Id, Pose>,
    eye: Vec3,
    window: std::ops::Range<f32>,
    mut play: impl FnMut(f32, Cue),
) {
    let Some(field) = field else { return };
    let mut budget = 4096;
    for e in &scene.entities {
        let Some(emitter) = e.emitter.as_ref().filter(|m| m.enabled && m.effect == Effect::Drops) else {
            continue;
        };
        let Some(pose) = poses.get(&e.id).filter(|p| p.visible && p.active) else { continue };
        let source = crate::terrain::drops::Stream {
            id: e.id,
            emitter,
            origin: pose.position(),
            field,
            sky: &scene.environment,
        };
        source.visit(window.end, eye, &mut budget, |drop| {
            if !drop.water || !window.contains(&drop.hit) {
                return;
            }
            let Some(bank) = emitter.impacts.as_ref().filter(|m| !m.clips.is_empty() && m.gain > 0.) else {
                return;
            };
            let key = &bank.clips[crate::terrain::hash(drop.seed) as usize % bank.clips.len()];
            if key.is_empty() || drop.position.distance_squared(eye) > 100. {
                return;
            }
            let mut cue = Cue::effect(key, drop.position, bank.gain * drop.energy.sqrt());
            cue.sound.radius = 10.;
            cue.sound.bus = Bus::Ambience;
            cue.sound.pitch = (0.0034 / drop.radius).powf(0.75).clamp(0.72, 1.22);
            play(drop.hit, cue);
        });
        if budget == 0 {
            break;
        }
    }
}

/// Deterministic noise, filters and short transients. No recorded samples are required.
pub fn procedural(name: &str) -> Result<StaticSoundData> {
    ensure!(SYNTH.contains(&name), "Unknown sound {name}");
    let length = match name {
        "wind" => 10.,
        "brook" => 7.,
        "rupture" => 1.55,
        "pulse" => 0.36,
        "switch" => 0.16,
        _ => 0.28,
    };
    let rate = 32000;
    let count = (length * rate as f32) as usize;
    let mut rng = Rng(9927);
    let mut frames = Vec::with_capacity(count);
    let (mut slow, mut mid, mut fast) = (0f32, 0f32, 0f32);
    for i in 0..count {
        let t = i as f32 / rate as f32;
        let x = rng.range(-1., 1.);
        slow += (x - slow) * 0.012;
        mid += (x - mid) * 0.094;
        fast += (x - fast) * 0.42;
        let s = match name {
            "wind" => {
                slow * 1.8 * (0.66 + 0.25 * (t * 1.257).sin() + 0.09 * (t * 4.398).sin()) + (mid - slow) * 0.073
            }
            "brook" => {
                (mid * 0.36 + (fast - mid) * 0.15 + x * 0.037)
                    * (0.81 + 0.12 * (t * 8.08).cos() + 0.07 * (t * 3.59).sin())
            }
            "rupture" => (slow * 6.6 + mid * 0.99 + (fast - mid) * (-6. * t).exp()) * (-3.7 * t).exp(),
            "pulse" => (t * std::f32::consts::TAU * (880. + 1800. * t)).sin() * (-12. * t).exp() * 0.38,
            "switch" => (fast * 0.48 + (t * 2400.).sin() * 0.14) * (-43. * t).exp(),
            "step" => (mid * 1.28 + slow * 2.5 + (fast - mid) * 0.35 * (t * 91.).sin()) * (-19. * t).exp(),
            _ => (slow * 4. + fast * 0.88) * (-20. * t).exp(),
        };
        let fade = (t * 190.).min(1.) * ((length - t) * 95.).clamp(0., 1.);
        frames.push(Frame::from_mono((s * fade).clamp(-1., 1.)));
    }
    Ok(StaticSoundData { sample_rate: rate, frames: frames.into(), settings: Default::default(), slice: None })
}
fn tween() -> Tween {
    Tween { duration: Duration::from_millis(55), ..Default::default() }
}
pub(crate) fn decode(root: &Path, key: &str) -> Result<StaticSoundData> {
    if SYNTH.contains(&key) {
        procedural(key)
    } else {
        StaticSoundData::from_file(resolve(root, key)?).map_err(|e| anyhow::anyhow!("Reading {key}: {e}"))
    }
}
pub(crate) fn spatial(c: &Cue, camera: &Camera, mixer: &Mixer, obstructed: bool) -> (Decibels, Panning) {
    let gain = mixer.master * mixer.buses[c.sound.bus as usize] * c.sound.gain;
    let diff = c.position - camera.position;
    let distance = diff.length();
    let r = c.sound.radius.max(0.001);
    let pan = if c.sound.spatial { camera.right().dot(diff.normalize_or_zero()) } else { 0. };
    let attenuation = if c.sound.spatial {
        (1. - (distance / r).powi(2)).max(0.).powi(2) / (1. + (distance / (r * 0.35)).powi(2))
    } else {
        1.
    };
    let db = 20. * (gain * attenuation).max(0.001).log10() - if obstructed { 9. } else { 0. };
    (Decibels(db.clamp(-60., 6.)), Panning(pan.clamp(-1., 1.)))
}
struct Voice {
    handle: StaticSoundHandle,
    cue: Cue,
    obstructed: bool,
}
pub struct Audio {
    manager: AudioManager<DefaultBackend>,
    cache: HashMap<String, StaticSoundData>,
    voices: Vec<Voice>,
    clock: f32,
}
impl Audio {
    pub fn new() -> Result<Self> {
        let manager = AudioManager::<DefaultBackend>::new(AudioManagerSettings::default())
            .map_err(|e| anyhow::anyhow!("Audio device: {e}"))?;
        Ok(Self { manager, cache: HashMap::new(), voices: vec![], clock: 0. })
    }
    pub fn play(&mut self, root: &Path, cue: Cue, camera: &Camera, mixer: &Mixer) -> Result<()> {
        let key = &cue.sound.clip;
        if key.is_empty() {
            return Ok(());
        }
        if !self.cache.contains_key(key) {
            let clip = decode(root, key)?;
            self.cache.insert(key.clone(), clip);
        }
        if cue.sound.looping {
            for v in &mut self.voices {
                if v.cue.id == cue.id && v.cue.sound.looping {
                    v.handle.stop(tween());
                }
            }
        }
        if self.voices.len() >= 128 {
            let mut old = self.voices.remove(0);
            old.handle.stop(tween());
        }
        let (gain, pan) = spatial(&cue, camera, mixer, false);
        let mut sound =
            self.cache[key].volume(gain).panning(pan).playback_rate(cue.sound.pitch.clamp(0.15, 4.) as f64);
        if cue.sound.looping {
            sound = sound.loop_region(..);
        }
        let handle = self.manager.play(sound).map_err(|e| anyhow::anyhow!("Playing {key}: {e}"))?;
        self.voices.push(Voice { handle, cue, obstructed: false });
        Ok(())
    }
    pub fn voices(&self) -> usize {
        self.voices.len()
    }
    pub fn update(&mut self, scene: &Scene, camera: &Camera, physics: Option<&Physics>, dt: f32) {
        self.voices.retain(|v| v.handle.state() != PlaybackState::Stopped);
        self.clock -= dt;
        let check = self.clock <= 0.;
        if check {
            self.clock = 0.12;
        }
        if self.voices.is_empty() {
            return;
        }
        let poses = scene.poses();
        for v in &mut self.voices {
            if v.cue.id != 0 {
                match poses.get(&v.cue.id) {
                    Some(p) if p.active => v.cue.position = p.position(),
                    _ if v.cue.sound.looping => {
                        v.handle.stop(tween());
                        continue;
                    }
                    _ => {}
                }
            }
            if check && v.cue.sound.spatial {
                let d = v.cue.position - camera.position;
                v.obstructed = physics
                    .and_then(|p| p.cast(camera.position, d, d.length()))
                    .is_some_and(|h| h.id != v.cue.id && h.distance < d.length() - 0.2);
            }
            let (gain, pan) = spatial(&v.cue, camera, &scene.mixer, v.obstructed);
            v.handle.set_volume(gain, tween());
            v.handle.set_panning(pan, tween());
        }
    }
    pub fn pause(&mut self, yes: bool) {
        for v in &mut self.voices {
            if yes {
                v.handle.pause(tween());
            } else {
                v.handle.resume(tween());
            }
        }
    }
    pub fn stop(&mut self) {
        for mut v in self.voices.drain(..) {
            v.handle.stop(tween());
        }
        self.cache.clear();
    }
}

impl Sequence {
    /// Events in a half-open interval. Never fire them in reverse while scrubbing.
    pub fn cues(&self, scene: &Scene, from: f32, to: f32) -> Vec<Cue> {
        let mut events = Vec::new();
        let mut poses = None;
        for marker in &self.sounds {
            if marker.time >= from
                && marker.time < to
                && let Some(obj) = scene.get(marker.source)
                && let Some(sound) = &obj.sound
                && let Some(p) = poses.get_or_insert_with(|| scene.poses()).get(&obj.id).filter(|p| p.active)
            {
                events.push(Cue { id: obj.id, position: p.position(), sound: sound.clone() });
            }
        }
        events.extend(
            self.contacts_between(from, to)
                .iter()
                .filter_map(|v| Some(Cue { id: 0, position: v.position, sound: v.sound.clone()? })),
        );
        events
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_waveform_and_listener_panning() {
        let data = procedural("brook").unwrap();
        assert!(data.frames.iter().any(|f| f.left.abs() > 0.1));
        let cam = Camera::default();
        let mut cue = Cue::effect("step", cam.position + Vec3::X, 1.);
        let (near, pan) = spatial(&cue, &cam, &Mixer::default(), false);
        assert!(pan.0 > 0.99);
        cue.position += Vec3::X * 40.;
        let (far, _) = spatial(&cue, &cam, &Mixer::default(), false);
        assert!(near.0 > far.0 && far.0 <= -59.);
    }
}

#[test]
fn one_spatial_cue_per_impact_at_every_sample_rate() {
    use crate::terrain::Field;
    let mut scene = Scene::default();
    let mut source = Entity::new(951, "Drip", Vec3::new(0., 2., 0.));
    source.emitter = Some(Emitter {
        rate: 3.,
        impacts: Some(DropAudio { clips: vec!["one".into(), "two".into()], ..Default::default() }),
        ..Emitter::drops()
    });
    scene.entities.push(source);
    scene.environment.water = true;
    scene.environment.water_height = 0.15;
    let field =
        Field::load(&Terrain { size: 8., resolution: 16, ..Default::default() }, Path::new(".")).unwrap();
    let poses = scene.poses();
    let run = |scene: &Scene, fps: u32| {
        let mut heard = Vec::new();
        for t in 0..fps * 5 {
            drops(
                scene,
                Some(&field),
                &poses,
                Vec3::Y,
                t as f32 / fps as f32..(t + 1) as f32 / fps as f32,
                |time, cue| {
                    assert_eq!(cue.position.y, 0.15);
                    assert_eq!(cue.sound.bus, Bus::Ambience);
                    heard.push((time, cue.sound.clip, cue.position));
                },
            );
        }
        heard.sort_by(|a, b| a.0.total_cmp(&b.0));
        heard
    };
    let a = run(&scene, 24);
    assert!((14..=16).contains(&a.len()));
    assert!(a.windows(2).all(|p| p[0].0 < p[1].0));
    assert!(a.iter().any(|v| v.1 == "two"));
    assert_eq!(a, run(&scene, 120));
    scene.environment.water = false;
    assert!(run(&scene, 120).is_empty());
}
