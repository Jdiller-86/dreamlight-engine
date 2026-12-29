//! Offline sequence export. One clock drives camera, sound, atmosphere and
//! animation. The encoder only receives complete frames from the game renderer.
//! A numbered PNG sequence with a PCM mix is available without external tools.
use crate::{
    audio::{self, Cue},
    project,
    render::{Gpu, Options, Renderer},
    scene::*,
};
use anyhow::{Context, Result, ensure};
use kira::{Frame, sound::static_sound::StaticSoundData};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

#[derive(Clone, Debug)]
pub struct Settings {
    pub sequence: usize,
    pub output: PathBuf,
    pub size: [u32; 2],
    pub quality: Quality,
    pub fps: u32,
    pub start: f32,
    pub end: Option<f32>,
    pub samples: u32,
    pub audio: bool,
    pub crf: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            sequence: 0,
            output: "artifacts/movie.mp4".into(),
            size: [1920, 1080],
            quality: Quality::High,
            fps: 60,
            start: 0.,
            end: None,
            samples: 1,
            audio: true,
            crf: 16,
        }
    }
}
impl Settings {
    pub fn frames(&self, s: &Scene) -> Result<u32> {
        let seq = s.sequences.get(self.sequence).context("Select a sequence")?;
        let end = self.end.unwrap_or(seq.duration);
        ensure!(
            (1..=240).contains(&self.fps)
                && self.size.iter().all(|v| (8..=8192).contains(v))
                && (1..=64).contains(&self.samples)
                && self.crf <= 51,
            "Invalid movie settings"
        );
        ensure!(
            self.start >= 0. && self.start < end && end <= seq.duration && end - self.start <= 7200.,
            "Select a nonempty interval within this sequence, up to two hours"
        );
        ensure!(!self.output.as_os_str().is_empty(), "Choose an output file");
        let ext = project::ext(&self.output.to_string_lossy());
        if ext == "mp4" {
            ensure!(self.size.iter().all(|n| n.is_multiple_of(2)), "H.264 dimensions must be even");
        } else {
            ensure!(
                ext.is_empty() && !self.output.exists(),
                "Choose an .mp4 or a new folder for numbered frames"
            );
        }
        Ok(((end - self.start) * self.fps as f32).round().max(1.) as u32)
    }
}

#[derive(Clone, Default)]
pub struct Progress {
    done: Arc<AtomicU32>,
    cancelled: Arc<AtomicBool>,
}
impl Progress {
    pub fn current(&self) -> u32 {
        self.done.load(Ordering::Relaxed)
    }
    pub fn stop(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
    fn check(&self) -> Result<()> {
        ensure!(!self.cancelled(), "Movie export cancelled");
        Ok(())
    }
}

const RATE: u32 = 48000;
struct Source {
    cue: Cue,
    clip: StaticSoundData,
    start: i64,
    stop: i64,
    last: Option<Frame>,
}

fn sample(voice: &Source, at: i64) -> Frame {
    let t = at - voice.start;
    if t < 0 || at >= voice.stop {
        return Frame::ZERO;
    }
    let data = &voice.clip.frames;
    let pos =
        t as f64 * (voice.clip.sample_rate as f64 / RATE as f64) * voice.cue.sound.pitch.clamp(0.15, 4.) as f64;
    let mut i = pos as usize;
    if voice.cue.sound.looping {
        i %= data.len();
    }
    if i >= data.len() {
        return Frame::ZERO;
    }
    let j = if voice.cue.sound.looping { (i + 1) % data.len() } else { (i + 1).min(data.len() - 1) };
    let f = pos.fract() as f32;
    data[i] * (1. - f) + data[j] * f
}

fn render_mix(
    s: &Scene,
    root: &Path,
    settings: &Settings,
    frames: u32,
    file: &Path,
    report: &Progress,
    field: Option<&crate::terrain::Field>,
) -> Result<bool> {
    let scene = &mut s.clone();
    let seq = &s.sequences[settings.sequence];
    let poses = s.poses();
    let entity_events = s
        .entities
        .iter()
        .filter(|e| e.sound.as_ref().is_some_and(|a| a.autoplay))
        .map(|e| (0., e.id))
        .chain(seq.sounds.iter().map(|m| (m.time, m.source)))
        .filter_map(|(t, id)| {
            let sound = s.get(id)?.sound.as_ref()?;
            let pose = poses.get(&id).filter(|p| p.active)?;
            Some((t, Cue { id, position: pose.position(), sound: sound.clone() }))
        });
    let spatial = seq
        .contacts
        .iter()
        .filter_map(|m| Some((m.time, Cue { id: 0, position: m.position, sound: m.sound.clone()? })));
    let mut events = entity_events.chain(spatial).collect::<Vec<_>>();
    let span = (settings.start - 2.).max(0.)..settings.start + frames as f32 / settings.fps as f32;
    crate::walker::preview_landings(s, &poses, field, span, None, 65536, |walk, hit| {
        if events.len() <= 65536 {
            events.extend(walk.sounds(&hit, s, field).into_iter().map(|sound| (hit.time, sound)));
        }
    });
    ensure!(events.len() <= 65536, "Too many sound events for one movie");
    if field.is_some()
        && s.entities.iter().any(|e| {
            e.emitter.as_ref().is_some_and(|e| e.enabled && e.effect == Effect::Drops && e.impacts.is_some())
        })
    {
        // Sample at a fixed cadence, independent of the movie's output FPS.
        // Keep tails that began immediately before the selected range.
        let mut time = (settings.start - 1.).max(0.);
        let end = settings.start + frames as f32 / settings.fps as f32;
        while time < end {
            report.check()?;
            let next = (time + 1. / 60.).min(end);
            ensure!(next > time, "Movie time out of range");
            seq.apply(next, &mut scene.camera, &mut scene.entities);
            audio::drops(scene, field, &scene.poses(), scene.camera.position, time..next, |t, cue| {
                events.push((t, cue))
            });
            ensure!(events.len() <= 65_536, "Too many sound events for one movie");
            time = next;
        }
        *scene = s.clone();
    }
    let path = |time| {
        seq.apply(time, &mut scene.camera, &mut scene.entities);
        let poses = scene.poses().into_iter().map(|(id, p)| (id, p.position())).collect();
        Listener { camera: scene.camera.clone(), poses }
    };
    write_mix(root, settings, frames, file, report, Soundtrack { events, mixer: &s.mixer, listener: path })
}

struct Listener {
    camera: Camera,
    poses: HashMap<Id, glam::Vec3>,
}
struct Soundtrack<'a, F> {
    events: Vec<(f32, Cue)>,
    mixer: &'a Mixer,
    listener: F,
}

fn write_mix(
    root: &Path,
    settings: &Settings,
    frames: u32,
    file: &Path,
    report: &Progress,
    Soundtrack { mut events, mixer, mut listener }: Soundtrack<impl FnMut(f32) -> Listener>,
) -> Result<bool> {
    let mut cache = HashMap::new();
    let mut voices: Vec<Source> = Vec::new();
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (time, cue) in events {
        report.check()?;
        let id = cue.id;
        let sound = &cue.sound;
        let key = &sound.clip;
        if key.is_empty() {
            continue;
        }
        if !cache.contains_key(key) {
            cache.insert(key.clone(), audio::decode(root, key)?);
        }
        let clip = cache[key].clone();
        if clip.frames.is_empty() {
            continue;
        }
        let start = (time as f64 * RATE as f64).round() as i64;
        if sound.looping
            && let Some(prev) = voices.iter_mut().rev().find(|v| v.cue.id == id)
        {
            prev.stop = start;
        }
        let stop = if sound.looping {
            i64::MAX
        } else {
            let frames = clip.frames.len() as f64 * RATE as f64
                / (clip.sample_rate as f64 * sound.pitch.clamp(0.15, 4.) as f64);
            start + frames.ceil() as i64
        };
        voices.push(Source { cue, clip, start, stop, last: None });
    }
    if voices.is_empty() {
        return Ok(false);
    }
    let n = (frames as u64 * RATE as u64).div_ceil(settings.fps as u64) as u32;
    let zero = (settings.start as f64 * RATE as f64).round() as i64;
    let mut f = BufWriter::new(File::create(file)?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + n * 4).to_le_bytes())?;
    f.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0")?;
    f.write_all(&RATE.to_le_bytes())?;
    f.write_all(&(RATE * 4).to_le_bytes())?;
    f.write_all(b"\x04\0\x10\0data")?;
    f.write_all(&(n * 4).to_le_bytes())?;
    let mut samples = [Frame::ZERO; 800];
    let mut pending = voices.into_iter().peekable();
    let mut active: Vec<Source> = Vec::new();
    for base in (0..n).step_by(samples.len()) {
        report.check()?;
        let len = (n - base).min(samples.len() as u32) as usize;
        samples.fill(Frame::ZERO);
        let time = settings.start + (base + len as u32) as f32 / RATE as f32;
        let head = listener(time);
        let begin = zero + base as i64;
        while pending.peek().is_some_and(|v| v.start < begin + len as i64) {
            active.push(pending.next().unwrap());
        }
        active.retain(|v| v.stop > begin);
        for v in &mut active {
            // Zero denotes a one-shot at a world position. Pose zero is
            // the scene root, not a target for those voices.
            if v.cue.id != 0
                && let Some(position) = head.poses.get(&v.cue.id)
            {
                v.cue.position = *position;
            }
            let (db, pan) = audio::spatial(&v.cue, &head.camera, mixer, false);
            let gain = Frame::from_mono(db.as_amplitude()).panned(pan);
            let last = v.last.replace(gain).unwrap_or(gain);
            for (j, frame) in samples[..len].iter_mut().enumerate() {
                let value = sample(v, begin + j as i64);
                let t = (j + 1) as f32 / len as f32;
                let a = last * (1. - t) + gain * t;
                *frame += Frame::new(value.left * a.left, value.right * a.right);
            }
        }
        for (j, frame) in samples[..len].iter().enumerate() {
            let i = base + j as u32;
            let fade = (i.min(n - i - 1) as f32 / 384.).min(1.);
            for v in [frame.left, frame.right] {
                let sample = (v.clamp(-1., 1.) * fade * 32767.).round() as i16;
                f.write_all(&sample.to_le_bytes())?;
            }
        }
    }
    f.flush()?;
    Ok(true)
}

// Child is fully reaped on errors, including an encoder that stops reading stdin.
struct Encoder(Child);
impl Drop for Encoder {
    fn drop(&mut self) {
        self.0.stdin.take();
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn encoder(s: &Settings, temp: &Path, audio: Option<&Path>, log: &Path) -> Result<Encoder> {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.args(["-nostdin", "-v", "error", "-y", "-f", "rawvideo", "-pixel_format", "rgba", "-video_size"])
        .arg(format!("{}x{}", s.size[0], s.size[1]))
        .arg("-framerate")
        .arg(s.fps.to_string())
        .args(["-i", "pipe:0"]);
    if let Some(wave) = audio {
        cmd.arg("-i").arg(wave).args(["-c:a", "aac", "-b:a", "224k"]);
    }
    cmd.args([
        "-vf",
        "scale=out_color_matrix=bt709,format=yuv420p",
        "-c:v",
        "libx264",
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-preset",
        "fast",
        "-crf",
    ])
    .arg(s.crf.to_string())
    .args(["-movflags", "+faststart"])
    .arg(temp)
    .stdin(Stdio::piped())
    .stderr(File::create(log)?)
    .stdout(Stdio::null());
    Ok(Encoder(
        cmd.spawn().context("Start FFmpeg for H.264, or choose a new folder to export PNGs and PCM sound")?,
    ))
}

pub fn record(scene: &Scene, root: &Path, s: &Settings, progress: &Progress) -> Result<u32> {
    scene.validate()?;
    let frames = s.frames(scene)?;
    progress.check()?;
    let parent = project::root_of(&s.output);
    fs::create_dir_all(parent)?;
    let temp = tempfile::Builder::new().prefix(".dreamlight-movie-").tempdir_in(parent)?;
    let wave = temp.path().join("Sound.wav");
    let log = temp.path().join("encoder.log");
    let path = temp.path().join("sequence.mp4");
    let mut r = Renderer::new(Gpu::headless()?, root, s.size, s.quality, &scene.environment.sky)?;
    if s.audio && scene.entities.iter().any(|e| e.emitter.as_ref().is_some_and(|m| m.impacts.is_some())) {
        r.prepare(scene)?;
    }
    let mix = s.audio && render_mix(scene, root, s, frames, &wave, progress, r.resources.field.as_deref())?;
    let movie = project::ext(&s.output.to_string_lossy()) == "mp4";
    let mut enc = if movie { Some(encoder(s, &path, mix.then_some(wave.as_path()), &log)?) } else { None };
    let mut world = scene.clone();
    let seq = &scene.sequences[s.sequence];
    let mut opts = Options { quality: s.quality, ..Default::default() };
    for index in 0..frames {
        progress.check()?;
        opts.time = s.start + index as f32 / s.fps as f32;
        opts.passage = seq.passage(opts.time);
        seq.apply(opts.time, &mut world.camera, &mut world.entities);
        seq.seek_surface(opts.time, scene.impressions.len(), &mut world.impressions, &mut world.touches);
        let iterations = if index == 0 && scene.post.temporal { s.samples.max(16) } else { s.samples };
        for _ in 0..iterations {
            r.render(&world, &world.camera, &opts)?;
        }
        let image = r.capture()?;
        if let Some(proc) = &mut enc {
            proc.write(&image, &log)?;
        } else {
            image.save(temp.path().join(format!("{index:06}.png")))?;
        }
        progress.done.store(index + 1, Ordering::Relaxed);
    }
    if let Some(proc) = &mut enc {
        proc.finish(&log)?;
        progress.check()?;
        tempfile::TempPath::try_from_path(path)?.persist(&s.output)?;
    } else {
        progress.check()?;
        fs::rename(temp.path(), &s.output)?;
    }
    Ok(frames)
}

/// A gameplay export encodes the actual HUD surface. Mix the same tick's
/// events with its listener and emitter poses, even on a machine without speakers.
pub(crate) struct ReplayMovie {
    stream: Encoder,
    workspace: tempfile::TempDir,
    target: PathBuf,
}
impl ReplayMovie {
    pub fn begin(
        s: &Scene,
        root: &Path,
        settings: &Settings,
        tape: &crate::replay::Tape,
        resources: &crate::render::Resources,
    ) -> Result<Self> {
        use crate::{physics::STEP, replay::Playback, runtime::Game};
        ensure!(
            settings.fps == 60 && settings.start == 0.,
            "Replay movies must start at zero and use the fixed clock"
        );
        ensure!(project::ext(&settings.output.to_string_lossy()) == "mp4", "Choose an .mp4 for the replay");
        ensure!(settings.size.iter().all(|n| n.is_multiple_of(2)), "H.264 dimensions must be even");
        let parent = project::root_of(&settings.output);
        fs::create_dir_all(parent)?;
        let workspace = tempfile::Builder::new().prefix(".gameplay-").tempdir_in(parent)?;
        let wave = workspace.path().join("Sound.wav");
        let mix = if settings.audio {
            let mut play = Playback::new(tape.clone(), s)?;
            let mut game = Game::start(s, root, Some(resources))?;
            let mut events = vec![];
            let mut heads = Vec::new();
            // A short prepass stages sound without a second GPU pass. Store
            // positions only for emitting entities, independent of mesh count.
            let mut poses = 0usize;
            while !play.done() {
                let time = play.tick as f32 * STEP;
                play.advance(&mut game, STEP)?;
                game.bursts.clear();
                events.extend(game.sounds.drain(..).map(|cue| (time, cue)));
                let mut head = Listener { camera: game.camera.clone(), poses: HashMap::new() };
                let transforms = game.scene.poses();
                for e in &game.scene.entities {
                    if e.sound.is_some()
                        && let Some(p) = transforms.get(&e.id)
                    {
                        head.poses.insert(e.id, p.position());
                    }
                }
                poses += head.poses.len();
                ensure!(
                    poses <= 4_000_000 && events.len() <= 250_000,
                    "Shorten this replay or record without audio"
                );
                heads.push(head);
            }
            let mut heads = heads.into_iter();
            write_mix(
                root,
                settings,
                play.total as u32,
                &wave,
                &Progress::default(),
                Soundtrack {
                    events,
                    mixer: &s.mixer,
                    listener: move |_| heads.next().expect("One mix block per tick"),
                },
            )?
        } else {
            false
        };
        let stream = encoder(
            settings,
            &workspace.path().join("movie.mp4"),
            mix.then_some(&wave),
            &workspace.path().join("encoder.log"),
        )?;
        Ok(Self { stream, workspace, target: settings.output.clone() })
    }
    pub fn push(&mut self, image: &image::RgbaImage) -> Result<()> {
        self.stream.write(image, &self.workspace.path().join("encoder.log"))
    }
    pub fn finish(mut self) -> Result<()> {
        self.stream.finish(&self.workspace.path().join("encoder.log"))?;
        tempfile::TempPath::try_from_path(self.workspace.path().join("movie.mp4"))?.persist(&self.target)?;
        Ok(())
    }
}

impl Encoder {
    fn write(&mut self, image: &image::RgbaImage, log: &Path) -> Result<()> {
        self.0
            .stdin
            .as_mut()
            .context("Encoder is closed")?
            .write_all(image.as_raw())
            .with_context(|| format!("FFmpeg stopped. {}", fs::read_to_string(log).unwrap_or_default()))
    }
    fn finish(&mut self, log: &Path) -> Result<()> {
        self.0.stdin.take();
        let status = self.0.wait()?;
        ensure!(status.success(), "FFmpeg failed. {}", fs::read_to_string(log).unwrap_or_default());
        Ok(())
    }
}

#[test]
fn offline_impacts_stay_at_the_hit_and_entity_sounds_follow_their_parent() -> Result<()> {
    use glam::Vec3;
    let folder = tempfile::tempdir()?;
    let file = folder.path().join("pan.wav");
    let render = |id| -> Result<[u64; 2]> {
        let mut cue = Cue::effect("impact", Vec3::X * 30., 0.75);
        cue.id = id;
        let path = |_| Listener {
            camera: Camera { position: Vec3::X * 29., yaw: 0., pitch: 0., roll: 0., ..Default::default() },
            poses: HashMap::from([(0, Vec3::ZERO), (7, Vec3::X * 28.)]),
        };
        write_mix(
            folder.path(),
            &Settings::default(),
            16,
            &file,
            &Progress::default(),
            Soundtrack { events: vec![(0., cue)], mixer: &Mixer::default(), listener: path },
        )?;
        let data = fs::read(&file)?;
        let mut totals = [0; 2];
        for frame in data[44..].as_chunks::<4>().0 {
            for (channel, bytes) in frame.as_chunks::<2>().0.iter().enumerate() {
                totals[channel] += i16::from_le_bytes([bytes[0], bytes[1]]).unsigned_abs() as u64;
            }
        }
        Ok(totals)
    };
    let shot = render(0)?;
    let moving = render(7)?;
    assert!(shot[1] > shot[0] * 10 && shot[1] > 1000, "{shot:?}");
    assert!(moving[0] > moving[1] * 10 && moving[0] > 1000, "{moving:?}");
    Ok(())
}
