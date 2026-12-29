//! Reproducible native offscreen benchmark. Each frame waits for completion, with no presentation or UI.
use crate::{render::*, scene::*};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{path::Path, time::Instant};

pub fn percentile(ms: &[f32], q: f32) -> f32 {
    if ms.is_empty() {
        return 0.;
    }
    let mut sorted = ms.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted[((sorted.len() - 1) as f32 * q.clamp(0., 1.)).round() as usize]
}
pub fn run(
    scene: &Path,
    size: [u32; 2],
    quality: Quality,
    frames: usize,
    sequence: Option<usize>,
    occlusion: bool,
    shaders: Option<&Path>,
) -> Result<Value> {
    measure(scene, size, frames, sequence, Options { quality, occlusion, ..Default::default() }, shaders)
}
pub fn measure(
    scene: &Path,
    size: [u32; 2],
    frames: usize,
    sequence: Option<usize>,
    opts: Options,
    shaders: Option<&Path>,
) -> Result<Value> {
    measure_lit(scene, size, frames, sequence, opts, shaders, "")
}
pub fn measure_lit(
    scene: &Path,
    size: [u32; 2],
    frames: usize,
    sequence: Option<usize>,
    mut opts: Options,
    shaders: Option<&Path>,
    lighting: &str,
) -> Result<Value> {
    let quality = opts.quality;
    ensure!((1..=100000).contains(&frames), "Choose 1 to 100000 frames");
    ensure!(size.iter().all(|&v| (1..=8192).contains(&v)), "Invalid render size");
    let mut world = Scene::load_lit(scene, lighting)?;
    let seq =
        sequence.map(|i| world.sequences.get(i).cloned().context("No such camera sequence")).transpose()?;
    let authored = world.impressions.len();
    let gpu = Gpu::headless()?;
    let mut renderer = Renderer::new(gpu, scene.parent().unwrap(), size, quality, &world.environment.sky)?;
    if let Some(path) = shaders {
        renderer.install_shaders(&shaders::ShaderSet::read(path)?)?;
    }
    let mut coverage = 0u64;
    let mut stamps = [0_u64; 3];
    renderer.profile(true);
    let mut times = vec![];
    let mut gpu_ms = vec![];
    let mut cpu = vec![];
    let mut totals = GpuTimes::default();
    let mut hidden = 0u64;
    let mut hidden_tris = 0u64;
    let mut visible = 0f64;
    let mut shadows = 0f64;
    let mut draws = 0.;
    let warmup = 8;
    for i in 0..frames + warmup {
        let frame = i.saturating_sub(warmup);
        opts.time = frame as f32 / 60.;
        if let Some(ref seq) = seq {
            opts.time = seq.duration * frame as f32 / frames as f32;
            opts.passage = seq.passage(opts.time);
            seq.apply(opts.time, &mut world.camera, &mut world.entities);
            seq.seek_surface(opts.time, authored, &mut world.impressions, &mut world.touches);
        }
        let start = Instant::now();
        renderer.render(&world, &world.camera, &opts)?;
        renderer.gpu.wait()?;
        let wall = start.elapsed().as_secs_f32() * 1000.;
        if i >= warmup {
            coverage += renderer.stats.terrain_prepass_triangles;
            stamps[0] += renderer.stats.decals as u64;
            stamps[1] += renderer.stats.decal_passes as u64;
            stamps[2] += renderer.stats.decal_pixels;
            cpu.push(renderer.stats.cpu_ms);
            times.push(wall);
            visible += renderer.stats.triangles as f64;
            shadows += renderer.stats.shadow_triangles as f64;
            draws += (renderer.stats.draws + renderer.stats.shadow_draws) as f64;
            if let Some(t) = renderer.read_profile()? {
                gpu_ms.push(t.total);
                totals.shadows += t.shadows;
                totals.geometry += t.geometry;
                totals.volume += t.volume;
                hidden += t.hidden as u64;
                hidden_tris += t.hidden_triangles;
                totals.lighting += t.lighting;
                totals.post += t.post;
                totals.total += t.total;
            }
        }
    }
    let n = frames as f32;
    let mean = times.iter().sum::<f32>() / n;
    let gpu = if gpu_ms.is_empty() {
        Value::Null
    } else {
        json!({
            "shadows":totals.shadows/n, "geometry":totals.geometry/n,
            "volume":totals.volume/n, "lighting":totals.lighting/n, "post":totals.post/n, "total":totals.total/n,
            "p50":percentile(&gpu_ms,0.5),"p95":percentile(&gpu_ms,0.95)
        })
    };
    Ok(json!({
        "version":env!("CARGO_PKG_VERSION"),"scene":world.name,"quality":quality,"sequence":sequence,"resolution":size,
        "lighting_setup":lighting,"device":renderer.gpu.info.name,"backend":format!("{:?}",renderer.gpu.info.backend),
        "warmup":warmup,"frames":frames,"mode":"offscreen, synchronized per frame, rendering only",
        "wall_ms":{"mean":mean,"p50":percentile(&times,0.5),"p95":percentile(&times,0.95),"p99":percentile(&times,0.99)},
        "equivalent_fps":1000./mean, "cpu_encode_mean_ms":cpu.iter().sum::<f32>()/n, "gpu_ms":gpu,
        "decals":{"mean_visible":stamps[0] as f64 / frames as f64,"mean_passes":stamps[1] as f64 / frames as f64,"mean_copied_pixels":stamps[2]/frames as u64},
        "lights":renderer.stats.lights,"light_grid":renderer.stats.light_grid,
        "light_index_bytes":renderer.stats.light_index_bytes,"clustered_lights_requested":opts.clustered_lights,"cache_lamps":opts.cache_lamps,
        "terrain_prepass_requested":opts.terrain_prepass, "mean_prepass_triangles":coverage/frames as u64,
        "occlusion_requested":opts.occlusion,"mean_hidden_instances":hidden/frames as u64,"mean_hidden_triangles":hidden_tris/frames as u64,
        "mean_geometry_triangles":(visible/frames as f64) as u64,"mean_shadow_triangles":(shadows/frames as f64) as u64,
        "mean_draws":draws/frames as f64,"material_bytes":renderer.stats.textures,"geometry_bytes":renderer.stats.meshes,
        "volume_bytes":renderer.stats.voxel_bytes,"mist_volumes":renderer.stats.mist
    }))
}

fn timings(values: &[f32]) -> Value {
    let n = values.len();
    if n == 0 {
        return Value::Null;
    }
    let mean = values.iter().sum::<f32>() / n as f32;
    json!({"mean":mean,"p50":percentile(values,0.5),"p95":percentile(values,0.95),"p99":percentile(values,0.99),
        "over_60hz":values.iter().filter(|&&ms|ms>1000./60.).count(),"max":percentile(values,1.)})
}

/// Runs the actual controller, physics, scripts, renderer and HUD. Checkpoint
/// captures and optional movie encoding are always outside the timed interval.
pub fn replay<'a>(
    scene: &Path,
    tape: crate::replay::Tape,
    size: [u32; 2],
    quality: Quality,
    capture: Option<&Path>,
    movie: Option<crate::capture::Settings>,
    profile: impl Into<ReplayProfile<'a>>,
) -> Result<Value> {
    let ReplayProfile { trace, objects, occlusion, whole_cutouts, fresh_lamps, lighting } = profile.into();
    ensure!(!objects || trace.is_some(), "Object reporting requires a trace");
    use crate::{
        capture::ReplayMovie,
        editor::{Editor, studio::Offscreen},
        physics::STEP,
        project,
    };
    let mounted =
        if project::ext(&scene.to_string_lossy()) == "dlpak" { Some(project::unpack(scene)?) } else { None };
    let path = match &mounted {
        Some(m) => m.recording_path(&tape.scene)?,
        None => scene,
    };
    let world = Scene::load_lit(path, lighting)?;
    let name = world.name.clone();
    let mut editor = Editor::new(path.into(), world, true);
    editor.options.quality = quality;
    editor.options.occlusion = occlusion;
    editor.options.spatial_cutouts = !whole_cutouts;
    editor.options.cache_lamps = !fresh_lamps;
    let mut app = Offscreen::new(editor, size)?;
    let frames = tape.ticks();
    let mut trace_bytes = Vec::new();
    if trace.is_some() {
        app.studio.renderer.profile(true);
    }
    let mut writer = movie
        .as_ref()
        .map(|settings| {
            ReplayMovie::begin(
                &app.studio.editor.scene,
                project::root_of(path),
                settings,
                &tape,
                &app.studio.renderer.resources,
            )
        })
        .transpose()?;
    app.studio.editor.replay(tape, &mut app.studio.renderer)?;
    const WARMUP: usize = 8;
    for _ in 0..WARMUP {
        app.tick(Vec::new(), 0.)?;
    }
    app.studio.renderer.gpu.wait()?;
    if let Some(folder) = capture {
        std::fs::create_dir_all(folder)?;
    }
    let mut checkpoints = vec![];
    let mut timings_ms = Vec::with_capacity(frames as usize);
    let mut walk = vec![];
    let mut sequence = vec![];
    let mut uploads = 0u64;
    let mut peak_pages = 0;
    let mut peak_triangles = 0;
    let mut slowest = 0usize;
    for index in 0..frames {
        let check = app.studio.editor.playback.as_ref().context("Playback stopped")?.next_check().cloned();
        app.studio.editor.trace_checkpoint = objects && check.is_some();
        let start = Instant::now();
        app.tick(Vec::new(), STEP)?;
        let submit_ms = start.elapsed().as_secs_f32() * 1000.;
        app.studio.renderer.gpu.wait()?;
        let ms = start.elapsed().as_secs_f32() * 1000.;
        if ms > timings_ms.get(slowest).copied().unwrap_or_default() {
            slowest = index as usize;
        }
        timings_ms.push(ms);
        let game = app.studio.editor.game.as_ref().context("Simulation stopped")?;
        ensure!(game.ticks == index + 1, "Expected one tick per frame");
        if game.playing_sequence.is_some() {
            sequence.push(ms);
        } else {
            walk.push(ms);
        }
        let stats = &app.studio.renderer.stats;
        if trace.is_some() {
            let mut frame = crate::trace::Frame::capture(stats, &name, quality, &game.camera);
            frame.ms = ms;
            frame.submit = submit_ms;
            frame.gpu = app.studio.renderer.read_profile()?;
            frame.tick = game.ticks;
            frame.marks = game.scene.impressions.len();
            if let Some(point) = &check {
                frame.checkpoint.clone_from(&point.name);
                if objects {
                    frame.attach_objects(app.studio.renderer.geometry_costs.as_deref());
                }
            }
            frame.write(&mut trace_bytes)?;
        }
        uploads += u64::from(stats.soil_uploads);
        peak_pages = peak_pages.max(stats.soil_pages);
        peak_triangles = peak_triangles.max(stats.triangles);
        let image =
            if writer.is_some() || (check.is_some() && capture.is_some()) { Some(app.read()?) } else { None };
        if let Some(point) = check {
            let tick = game.ticks;
            if let Some(folder) = capture
                && let Some(image) = &image
            {
                image.save(folder.join(format!("tick-{tick:06}.png")))?;
            }
            checkpoints.push(json!({"tick":tick,"name":point.name,"score":game.score,"won":game.won,
                "marks":game.scene.impressions.len(),"position":game.camera.position,"sequence":game.playing_sequence,
                "pilot":game.pilot(),"player":game.player_position(),"guide":game.guide.map(|a|a.0)}));
        }
        if let Some(movie) = &mut writer
            && let Some(image) = &image
        {
            movie.push(image)?;
        }
    }
    if let Some(path) = trace {
        atomic_write(path, &trace_bytes)?;
    }
    if let Some(movie) = writer {
        movie.finish()?;
    }
    let replay = app.studio.editor.playback.as_ref().context("No recording")?;
    ensure!(replay.done() && replay.tick == frames, "Incomplete replay");
    let g = app.studio.editor.game.as_ref().context("Lost gameplay state")?;
    let r = &app.studio.renderer;
    ensure!(r.stats.size == size, "Render scale differs from the requested benchmark size");
    Ok(json!({
        "version":env!("CARGO_PKG_VERSION"),"scene":name,"packed":mounted.is_some(),"quality":quality,
        "mode":"fixed simulation, renderer and HUD, offscreen synchronized, no presentation or audio device",
        "resolution":r.stats.size,"device":r.gpu.info.name,"driver":r.gpu.info.driver_info,
        "lighting_setup":lighting,"backend":format!("{:?}",r.gpu.info.backend),"ticks":g.ticks,"warmup":WARMUP,
        "occlusion":occlusion,"spatial_cutouts":!whole_cutouts,"cache_lamps":!fresh_lamps,"object_reports":objects,"clock_hz":60,"walk_frames":walk.len(),"sequence_frames":sequence.len(),"slowest_tick":slowest+1,
        "wall_ms":timings(&timings_ms),"walk_ms":timings(&walk),"sequence_ms":timings(&sequence),
        "score":g.score,"won":g.won,"grounded":g.grounded,"impressions":g.scene.impressions.len(),
        "peak_geometry_triangles":peak_triangles,"peak_soil_pages":peak_pages,"page_uploads":uploads,
        "material_bytes":r.stats.textures,"geometry_bytes":r.stats.meshes,"checks_passed":replay.checks,
        "variables":g.variables(),"logic":g.logic_trace().entries,"omitted_logic_events":g.logic_trace().dropped,
        "checkpoints":checkpoints
    }))
}

#[derive(Default)]
pub struct ReplayProfile<'a> {
    pub lighting: &'a str,
    pub trace: Option<&'a Path>,
    pub objects: bool,
    pub occlusion: bool,
    pub whole_cutouts: bool,
    pub fresh_lamps: bool,
}
impl<'a> From<Option<&'a Path>> for ReplayProfile<'a> {
    fn from(trace: Option<&'a Path>) -> Self {
        Self { trace, ..Self::default() }
    }
}
