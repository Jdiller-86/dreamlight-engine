//! Reproduce a continuous Studio slider edit. Warm imports and the first
//! terrain cook are outside the measured region. Use an existing layer ID.
use anyhow::{Context, Result, ensure};
use dreamlight::{
    project::root_of,
    render::{Gpu, Renderer},
    scene::*,
};
use std::{path::PathBuf, time::Instant};
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let path = PathBuf::from(args.next().unwrap_or_else(|| "projects/Stillwater/Canopy.dream".into()));
    let id: Id = args.next().as_deref().unwrap_or("25").parse()?;
    let mode = args.next().unwrap_or_else(|| "feather".to_string());
    let n: usize = args.next().as_deref().unwrap_or("14").parse()?;
    ensure!(n >= 2, "Measure at least two edits");
    let mut scene = Scene::load(&path)?;
    let t = scene.terrain.as_ref().context("Need terrain")?;
    let index = t.biomes.iter().position(|b| b.id == id).context("No such layer")?;
    let layer = t.biomes[index].clone();
    let start = Instant::now();
    let mut r =
        Renderer::new(Gpu::headless()?, root_of(&path), [960, 540], Quality::High, &scene.environment.sky)?;
    r.prepare(&scene)?;
    r.gpu.wait()?;
    let first = start.elapsed().as_secs_f64() * 1000.;
    let mut times = vec![];
    let mut weights = vec![];
    for i in 0..n {
        let x = 0.02 + 0.30 * (i as f32 / (n - 1) as f32);
        let t = scene.terrain.as_mut().unwrap();
        let b = &mut t.biomes[index];
        match mode.as_str() {
            "feather" => b.feather = layer.feather + x,
            "tint" => b.tint = layer.tint * (1. + x),
            "height" => b.height = layer.height + x * 0.1,
            "material" => b.coverage = 0.50 + x,
            _ => anyhow::bail!("Choose feather, tint, height or material"),
        }
        let start = Instant::now();
        r.prepare(&scene)?;
        r.gpu.wait()?;
        times.push(start.elapsed().as_secs_f64() * 1000.);
        weights.push(r.resources.field.as_ref().unwrap().mask(id).unwrap().mean);
    }
    let mut sorted = times[1..].to_vec();
    sorted.sort_by(f64::total_cmp);
    println!(
        "{}",
        serde_json::json!({"mode":mode,"layer":layer.name,"warmup":first,"edits_ms":times,
        "median_after_first":sorted[sorted.len()/2],"means":[weights[0],weights[n-1]]})
    );
    Ok(())
}
