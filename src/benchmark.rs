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
) -> Result<Value> {
    ensure!((1..=100000).contains(&frames), "Choose 1 to 100000 frames");
    ensure!(size.iter().all(|&v| (1..=8192).contains(&v)), "Invalid render size");
    let mut world = Scene::load(scene)?;
    let seq =
        sequence.map(|i| world.sequences.get(i).cloned().context("No such camera sequence")).transpose()?;
    let authored = world.impressions.len();
    let gpu = Gpu::headless()?;
    let mut renderer = Renderer::new(gpu, scene.parent().unwrap(), size, quality, &world.environment.sky)?;
    let mut opts = Options { quality, ..Default::default() };
    renderer.profile(true);
    let mut times = vec![];
    let mut gpu_ms = vec![];
    let mut cpu = vec![];
    let mut totals = GpuTimes::default();
    let mut visible = 0f64;
    let mut shadows = 0f64;
    let mut draws = 0.;
    let warmup = 8;
    for i in 0..frames + warmup {
        let frame = i.saturating_sub(warmup);
        opts.time = frame as f32 / 60.;
        if let Some(ref seq) = seq {
            opts.time = seq.duration * frame as f32 / frames as f32;
            seq.apply(opts.time, &mut world.camera, &mut world.entities);
            seq.seek_contacts(opts.time, authored, &mut world.impressions);
        }
        let start = Instant::now();
        renderer.render(&world, &world.camera, &opts)?;
        renderer.gpu.wait()?;
        let wall = start.elapsed().as_secs_f32() * 1000.;
        if i >= warmup {
            cpu.push(renderer.stats.cpu_ms);
            times.push(wall);
            visible += renderer.stats.triangles as f64;
            shadows += renderer.stats.shadow_triangles as f64;
            draws += (renderer.stats.draws + renderer.stats.shadow_draws) as f64;
            if let Some(t) = renderer.read_profile()? {
                gpu_ms.push(t.total);
                totals.shadows += t.shadows;
                totals.geometry += t.geometry;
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
            "lighting":totals.lighting/n, "post":totals.post/n, "total":totals.total/n,
            "p50":percentile(&gpu_ms,0.5),"p95":percentile(&gpu_ms,0.95)
        })
    };
    Ok(json!({
        "version":env!("CARGO_PKG_VERSION"),"scene":world.name,"quality":quality,"sequence":sequence,"resolution":size,
        "device":renderer.gpu.info.name,"backend":format!("{:?}",renderer.gpu.info.backend),
        "warmup":warmup,"frames":frames,"mode":"offscreen, synchronized per frame, rendering only",
        "wall_ms":{"mean":mean,"p50":percentile(&times,0.5),"p95":percentile(&times,0.95),"p99":percentile(&times,0.99)},
        "equivalent_fps":1000./mean, "cpu_encode_mean_ms":cpu.iter().sum::<f32>()/n, "gpu_ms":gpu,
        "mean_geometry_triangles":(visible/frames as f64) as u64,"mean_shadow_triangles":(shadows/frames as f64) as u64,
        "mean_draws":draws/frames as f64,"material_bytes":renderer.stats.textures,"geometry_bytes":renderer.stats.meshes
    }))
}
