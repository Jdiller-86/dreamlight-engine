use anyhow::{Result, ensure};
use clap::{Parser, Subcommand};
use dreamlight::{
    desktop::{self, SAMPLE, bundled},
    editor::{Drawer, Editor, Selection, Tool, studio::Offscreen},
    project::{self, root_of},
    render::{Gpu, Options, Renderer},
    scene::*,
    study::{Axis, Study},
};
use std::{path::PathBuf, time::Instant};

#[derive(Parser)]
#[command(version, about = "Dreamlight native 3D engine and editor")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    /// Inspect a Type C IES lamp, integrate output and sample an angle in degrees.
    Photometry {
        profile: PathBuf,
        /// Polar angle from the light axis, pointing along local -Z.
        #[arg(long, default_value_t = 0., allow_hyphen_values = true)]
        polar: f32,
        /// Zero lies along local +X. Positive angles turn towards local +Y.
        #[arg(long, default_value_t = 0., allow_hyphen_values = true)]
        azimuth: f32,
    },
    /// Compare rigid foot meshes with displaced terrain and pressure grooves at each landing.
    Footing {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long)]
        object: Id,
        #[arg(long, default_value = "High")]
        quality: String,
        /// Fail when a planted foot is above or inside the terrain by more than this distance.
        #[arg(long)]
        tolerance_mm: Option<f32>,
    },
    /// Measure leg reach, planted foot drift and contact across an authored path.
    Gait {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long)]
        object: Id,
        #[arg(long, default_value_t = 60)]
        fps: u32,
        /// Fail when solved foot slip or target error exceeds this many millimetres.
        #[arg(long)]
        tolerance_mm: Option<f32>,
    },
    /// Inspect a linked instance or write a new copy of the scene after updating its source group.
    Prefab {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        /// Select by any member of the instance.
        #[arg(long)]
        object: Id,
        /// Pull source changes into every instance of this prefab.
        #[arg(long, group = "operation", requires = "output")]
        update: bool,
        /// Restore the stored baseline for this instance, preserving its placement.
        #[arg(long, group = "operation", requires = "output")]
        revert: bool,
        /// Make the instance independent.
        #[arg(long, group = "operation", requires = "output")]
        unlink: bool,
        /// Write a sibling .dream scene to keep relative project references valid.
        #[arg(short, long, requires = "operation")]
        output: Option<PathBuf>,
    },
    /// Evaluate the biome stack and show area and coverage, optionally saving one mask.
    Mask {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        /// Filter by a single layer id.
        #[arg(long)]
        layer: Option<Id>,
        /// Write a linear grayscale 16-bit PNG.
        #[arg(short, long, requires = "layer")]
        output: Option<PathBuf>,
    },
    /// Collect rain in closed terrain depressions and report the water balance.
    Rainfall {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        /// Existing Pool layer or a new id with --mm.
        #[arg(long)]
        layer: Id,
        /// Rainfall in millimetres on the source mask.
        #[arg(long)]
        mm: Option<f32>,
        /// Export final water depth in a linear 16-bit PNG.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Water depth in mm that maps to white.
        #[arg(long, default_value_t = 100.)]
        white: f32,
        /// Save the updated layer.
        #[arg(long)]
        apply: bool,
    },
    /// Measure projected foliage area or shade for a terrain biome.
    Canopy {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        /// Existing canopy layer id, or an unused id with --source.
        #[arg(long)]
        layer: Id,
        /// A source object or group, including terrain populations.
        #[arg(long)]
        source: Option<Id>,
        /// Litter weighs leaf area. Shade weighs projected area.
        #[arg(long)]
        mode: Option<String>,
        /// Leaves, Opaque, Everything or Material.
        #[arg(long)]
        parts: Option<String>,
        /// Select a single material slot.
        #[arg(long)]
        material: Option<String>,
        /// Horizontal metres along X and Z per metre of fall.
        #[arg(long, num_args = 2, allow_negative_numbers = true)]
        drift: Vec<f32>,
        /// Lateral spreading per metre above terrain.
        #[arg(long)]
        spread: Option<f32>,
        /// Minimum height above ground in metres.
        #[arg(long)]
        above: Option<f32>,
        /// Write the raw area map in 16-bit PNG format.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Install the capture and save the scene.
        #[arg(long)]
        apply: bool,
    },
    /// Bake triangle coverage into an antialiased texture for leaf and cutout meshes.
    Silhouette {
        model: PathBuf,
        #[arg(long, default_value = "")]
        material: String,
        #[arg(long, default_value_t = 0)]
        uv: u32,
        #[arg(long, default_value_t = 1024)]
        size: u32,
        #[arg(short, long, default_value = "artifacts/coverage.png")]
        output: PathBuf,
    },
    /// Inspect a breakable mesh in isolation and export a GPU capture and geometry report.
    Fracture {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long)]
        entity: u32,
        #[arg(short, long, default_value = "artifacts/fracture.png")]
        output: PathBuf,
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 800)]
        height: u32,
        #[arg(long, default_value_t = 0.42)]
        gap: f32,
        #[arg(long)]
        intact: bool,
        /// Simulate this many seconds after impact, instead of separating the cells.
        #[arg(long)]
        impact: Option<f32>,
        #[arg(long, default_value_t = 26., allow_hyphen_values = true)]
        turn: f32,
        #[arg(long, default_value_t = 21.)]
        elevation: f32,
        #[arg(long, default_value_t = 3.8)]
        distance: f32,
        #[arg(long)]
        pieces: Option<u32>,
        #[arg(long)]
        seed: Option<u32>,
    },
    /// Export the built-in shader set to an empty folder or check a local set.
    Shaders {
        folder: PathBuf,
        #[arg(long)]
        init: bool,
    },
    /// Launch the authoring environment.
    Edit {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long, default_value = "High")]
        quality: String,
        #[arg(long)]
        mute: bool,
        #[arg(long, default_value_t = 0)]
        smoke_frames: u64,
    },
    /// Run a scene or .dlpak directly in the standalone player.
    Play {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long, default_value = "High")]
        quality: String,
        #[arg(long)]
        mute: bool,
        #[arg(long, default_value_t = 0)]
        smoke_frames: u64,
    },
    /// Capture the native editor or gameplay HUD in a reproducible headless session.
    Snapshot {
        /// Apply a project-relative .dlenv lighting setup before the first frame.
        #[arg(long, default_value = "")]
        lighting: String,
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(short, long, default_value = "artifacts/studio.png")]
        output: PathBuf,
        #[arg(long, default_value_t = 1600)]
        width: u32,
        #[arg(long, default_value_t = 960)]
        height: u32,
        #[arg(long, default_value_t = 20)]
        frames: usize,
        #[arg(long, default_value = "High")]
        quality: String,
        #[arg(long, default_value = "Assets")]
        panel: String,
        /// Load a replay or Studio timing trace in the Profiler.
        #[arg(long, conflicts_with_all=["play","menu","surface","logic_report","study","sequence","movie"])]
        profile: Option<PathBuf>,
        /// Move the Studio camera to a recorded frame.
        #[arg(long, requires = "profile")]
        tick: Option<u64>,
        /// Zero-based end joint to inspect with the Footing panel.
        #[arg(long, default_value_t = 0)]
        foot: usize,
        /// Inspect events saved by the input replay command.
        #[arg(long, conflicts_with = "play")]
        logic_report: Option<PathBuf>,
        #[arg(long)]
        play: bool,
        /// Show the live start screen with this zero-based entry selected.
        #[arg(long, conflicts_with_all=["play","select","surface","sequence","terrain","tracks","probes","mask","sediment","pools","decals","bare","logic_report","probe","movie","grade","study"])]
        menu: Option<usize>,
        #[arg(long)]
        terrain: bool,
        #[arg(long)]
        tracks: bool,
        #[arg(long)]
        probes: bool,
        #[arg(long)]
        mask: Option<u32>,
        /// Open the erosion recipe and preview the resulting cuts and deposits.
        #[arg(long, conflicts_with_all=["mask","play","tracks","terrain","probes","select","study","grade"])]
        sediment: Option<u32>,
        /// Inspect a Pool operation with the water depth overlay.
        #[arg(long,conflicts_with_all=["mask","play","tracks","terrain","probes","select","study","grade","sediment"])]
        pools: Option<u32>,
        /// Inspect projected material coverage and sample a mark with --probe.
        #[arg(long,conflicts_with_all=["mask","play","tracks","terrain","probes","study","grade","sediment","pools"])]
        decals: bool,
        /// Open the surface editor and wait for its shaded node previews.
        #[arg(long,conflicts_with_all=["mask","play","tracks","terrain","probes","study","grade","sediment","pools","decals","probe","movie"])]
        surface: Option<String>,
        #[arg(long)]
        bare: bool,
        #[arg(long)]
        select: Option<u32>,
        #[arg(long, num_args = 2)]
        probe: Vec<f32>,
        #[arg(long)]
        sequence: Option<usize>,
        #[arg(long, default_value_t = 0.)]
        time: f32,
        #[arg(long)]
        movie: bool,
        #[arg(long, conflicts_with = "play")]
        study: bool,
        /// Show the color curves and sample the current viewport histogram.
        #[arg(long, conflicts_with_all=["play","study"])]
        grade: bool,
    },
    /// Compress the assets reachable from this scene.
    Pack {
        scene: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Build a self-contained game in a new folder.
    Export {
        scene: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Render a matrix of lighting or terrain variants and a JSON index.
    Study {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(short, long, default_value = "artifacts/study.png")]
        output: PathBuf,
        #[arg(long, value_enum, default_value = "azimuth")]
        x: Axis,
        #[arg(long, value_enum, default_value = "elevation")]
        y: Axis,
        #[arg(long)]
        dx: Option<f32>,
        #[arg(long)]
        dy: Option<f32>,
        #[arg(long, default_value_t = 3)]
        columns: u32,
        #[arg(long, default_value_t = 3)]
        rows: u32,
        #[arg(long, default_value_t = 448)]
        width: u32,
        #[arg(long, default_value_t = 252)]
        height: u32,
        #[arg(long, default_value_t = 4)]
        samples: u32,
        #[arg(long, default_value = "High")]
        quality: String,
        #[arg(long)]
        sequence: Option<usize>,
        #[arg(long, default_value_t = 1.2)]
        time: f32,
    },
    /// Save the display curves, creative LUT and mix as a 33³ .cube file.
    Look {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(short, long, default_value = "artifacts/Look.cube")]
        output: PathBuf,
    },
    /// Render a scene through the same GPU path as the editor.
    Render {
        /// Apply a project-relative .dlenv lighting setup before the first frame.
        #[arg(long, default_value = "")]
        lighting: String,
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(short, long, default_value = "artifacts/frame.png")]
        output: PathBuf,
        #[arg(long, default_value_t = 1600)]
        width: u32,
        #[arg(long, default_value_t = 900)]
        height: u32,
        #[arg(long, default_value_t = 1.2)]
        time: f32,
        #[arg(long, default_value = "High")]
        quality: String,
        #[arg(long, default_value = "Lit")]
        view: String,
        #[arg(long)]
        diffuse: Option<String>,
        /// Compare the original on the left and the color grade on the right.
        #[arg(long)]
        grade_split: bool,
        /// Use same-frame GPU depth bounds to skip hidden instances.
        #[arg(long)]
        occlusion: bool,
        /// Draw whole cutout meshes instead of culling out-of-view clusters.
        #[arg(long)]
        whole_cutouts: bool,
        /// Redraw the entire local shadow atlas every frame for comparison.
        #[arg(long)]
        fresh_lamps: bool,
        /// Shade terrain immediately to compare the cost of depth-first terrain.
        #[arg(long)]
        direct_terrain: bool,
        /// Evaluate every visible lamp per pixel, bypassing the clustered light lists.
        #[arg(long)]
        all_lights: bool,
        /// Use a trusted folder of editable WGSL stages for this run.
        #[arg(long)]
        shaders: Option<PathBuf>,
        /// Bypass cooked arrays for a side-by-side quality check.
        #[arg(long)]
        originals: bool,
        /// Write the resident material arrays and their GPU payload sizes as JSON.
        #[arg(long)]
        textures: Option<PathBuf>,
        /// Write triangle counts by object, LOD and cascade to a JSON file.
        #[arg(long)]
        breakdown: Option<PathBuf>,
        /// Print the material, object, world position and underlying layers at normalized x,y.
        #[arg(long,num_args=2,action=clap::ArgAction::Append)]
        inspect: Vec<f32>,
        /// Temporal samples at the requested time. Use one to inspect the first unaccumulated frame.
        #[arg(long,value_parser=clap::value_parser!(u32).range(1..=64))]
        samples: Option<u32>,
        #[arg(long)]
        sequence: Option<usize>,
    },
    /// Export a sequence to MP4 via FFmpeg, or to a new folder as PNG + WAV.
    Record {
        /// Apply a project-relative .dlenv lighting setup before the first frame.
        #[arg(long, default_value = "")]
        lighting: String,
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(short, long, default_value = "artifacts/movie.mp4")]
        output: PathBuf,
        #[arg(long, default_value_t = 0)]
        sequence: usize,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        #[arg(long, default_value_t = 60)]
        fps: u32,
        #[arg(long, default_value_t = 0.)]
        start: f32,
        #[arg(long)]
        end: Option<f32>,
        #[arg(long, default_value_t = 1)]
        samples: u32,
        #[arg(long, default_value_t = 16)]
        crf: u32,
        #[arg(long, default_value = "High")]
        quality: String,
        #[arg(long)]
        mute: bool,
    },
    /// Measure a warmed-up, GPU-synchronized render loop and output JSON.
    Bench {
        /// Apply a project-relative .dlenv lighting setup before the first frame.
        #[arg(long, default_value = "")]
        lighting: String,
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        #[arg(long, default_value_t = 120)]
        frames: usize,
        /// Measure same-frame GPU hidden-instance rejection.
        #[arg(long)]
        occlusion: bool,
        /// Draw whole cutout meshes instead of culling out-of-view clusters.
        #[arg(long)]
        whole_cutouts: bool,
        /// Redraw the entire local shadow atlas every frame for comparison.
        #[arg(long)]
        fresh_lamps: bool,
        /// Shade terrain immediately to compare the cost of depth-first terrain.
        #[arg(long)]
        direct_terrain: bool,
        /// Evaluate every visible lamp per pixel, bypassing the clustered light lists.
        #[arg(long)]
        all_lights: bool,
        /// Use a trusted folder of editable WGSL stages for this run.
        #[arg(long)]
        shaders: Option<PathBuf>,
        #[arg(long, default_value = "High")]
        quality: String,
        #[arg(long)]
        sequence: Option<usize>,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Replay a .dlplay recording on a scene or packed game and verify its checkpoints.
    Replay {
        /// Apply a project-relative .dlenv lighting setup before the first frame.
        #[arg(long, default_value = "")]
        lighting: String,
        tape: PathBuf,
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        #[arg(long, default_value = "High")]
        quality: String,
        /// Write a game and HUD image for each checkpoint into this directory.
        #[arg(long)]
        snapshots: Option<PathBuf>,
        /// Export per-tick CPU and GPU intervals, submission counts and page uploads as JSON lines.
        #[arg(long)]
        trace: Option<PathBuf>,
        /// Include a ranked object breakdown at checkpoints (some CPU overhead).
        #[arg(long, requires = "trace")]
        costs: bool,
        /// Enable the conservative hierarchical depth test for eligible instances.
        #[arg(long)]
        occlusion: bool,
        /// Draw whole cutout meshes instead of culling out-of-view clusters.
        #[arg(long)]
        whole_cutouts: bool,
        /// Redraw the entire local shadow atlas every frame for comparison.
        #[arg(long)]
        fresh_lamps: bool,
        /// Optionally stream every gameplay frame into an MP4 with sound.
        #[arg(long)]
        movie: Option<PathBuf>,
        #[arg(long)]
        mute: bool,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Bake sky visibility, diffuse bounce and local reflection captures.
    Bake {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        /// Write the resulting lighting reference to the scene.
        #[arg(long,conflicts_with_all=["lighting","save_setup"])]
        apply: bool,
        /// Bake under an alternate lighting setup without modifying the map.
        #[arg(long)]
        lighting: Option<String>,
        /// Store the baked light and reflections in a new named lighting setup.
        #[arg(long)]
        save_setup: Option<String>,
    },
    /// Test sampled track bounds against authored and generated geometry.
    Clearance {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long, default_value_t = 0)]
        sequence: usize,
        #[arg(long, default_value_t = 0)]
        track: usize,
        #[arg(long, default_value_t = 120)]
        samples: usize,
        #[arg(long, default_value_t = 0.)]
        padding: f32,
        #[arg(long)]
        fail_on_contact: bool,
        /// Save a new sibling scene excluding only obstructing scatter, then recheck it.
        #[arg(long)]
        trim_to: Option<PathBuf>,
    },
    /// Compile or bake a project-relative surface graph to reusable PBR maps.
    Surface {
        /// Path relative to --root, e.g. assets/surfaces/Silt.dlgraph.
        graph: String,
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Start a new recipe from a template. An existing graph is kept intact.
        #[arg(long, value_enum)]
        preset: Option<dreamlight::material::Preset>,
        /// Edge of the square maps, in pixels.
        #[arg(long)]
        size: Option<u32>,
        #[arg(long)]
        seed: Option<u32>,
        /// Arrange nodes by evaluation order before saving.
        #[arg(long)]
        arrange: bool,
        /// Compile and validate only.
        #[arg(long)]
        check: bool,
        /// Save the generated WGSL for inspection.
        #[arg(long)]
        shader: Option<PathBuf>,
        /// Export a shaded preview or any material channel.
        #[arg(long)]
        preview: Option<PathBuf>,
        #[arg(long, value_enum, default_value = "lit")]
        view: dreamlight::material::Display,
        /// Preview just one node, leaving the saved recipe unchanged.
        #[arg(long, requires = "preview")]
        solo: Option<Id>,
    },
    /// Bake GPU-ready BC7 mip chains for reachable materials. No graphics adapter required.
    Cook {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
        #[arg(long, default_value = "High")]
        quality: String,
        /// Also write a player package with this set of blocks and original images.
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Check a scene document and its references.
    Check {
        #[arg(default_value=SAMPLE)]
        scene: PathBuf,
    },
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Photometry { profile, polar, azimuth }) => {
            ensure!((0.0..=180.).contains(&polar) && azimuth.is_finite(), "Invalid angular coordinates");
            let web = dreamlight::photometry::Profile::load(&profile)?;
            let [v, h] = web.dimensions();
            println!("{}    {:?}    {v} vertical × {h} horizontal", web.name, web.symmetry);
            println!("Peak {:.3} cd     Integrated flux {:.3} lm", web.peak, web.lumens);
            println!("Polar {polar:.2}°    C{azimuth:.2}    {:.3} cd", web.candela(polar, azimuth));
        }
        Some(Command::Footing { scene, object, quality, tolerance_mm }) => {
            let path = bundled(&scene);
            let world = Scene::load(&path)?;
            let quality: Quality = serde_json::from_value(quality.into())?;
            let mut renderer =
                Renderer::new(Gpu::headless()?, root_of(&path), [400, 256], quality, &world.environment.sky)?;
            let report = dreamlight::walker::footing::survey(&mut renderer, &world, object, quality)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if let Some(limit) = tolerance_mm {
                ensure!(
                    report.max_hover.max(report.max_penetration) * 1000. <= limit,
                    "Planted foot clearance exceeds {limit} mm"
                );
            }
        }
        Some(Command::Gait { scene, object, fps, tolerance_mm }) => {
            use anyhow::Context;
            let path = bundled(&scene);
            let root = root_of(&path);
            let world = Scene::load(&path)?;
            let e = world.get(object).context("Select an object with a walking rig")?;
            let walk = e.walker.as_ref().context("This object has no walking rig")?;
            let model = dreamlight::assets::load(root, &e.mesh.as_ref().context("Missing model")?.source)?;
            let p = world.poses();
            let course = dreamlight::walker::Course::build(p[&object].model, walk);
            let field = world
                .terrain
                .as_ref()
                .map(|t| {
                    dreamlight::terrain::Field::build(t, root, dreamlight::ecology::anchors(t, &world, &p))
                })
                .transpose()?;
            let report = walk.report(&model, e.animation.as_ref(), &course, field.as_ref(), fps)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if let Some(limit) = tolerance_mm {
                ensure!(
                    report.max_miss.max(report.max_slip) * 1000. <= limit,
                    "Foot slip or reach error exceeds {limit} mm"
                );
            }
        }
        Some(Command::Prefab { scene, object, update, revert, unlink, output }) => {
            use dreamlight::prefab;
            let path = bundled(&scene);
            let mut world = Scene::load(&path)?;
            let root = root_of(&path);
            let prior = prefab::inspect(&world, object)?;
            let mut result = serde_json::json!({"instance":prior});
            if update {
                result["update"] = serde_json::to_value(prefab::refresh(&mut world, root, object)?)?;
            } else if revert {
                prefab::revert(&mut world, object)?;
            } else if unlink {
                prefab::unlink(&mut world, object)?;
            } else {
                match prefab::changed(&world, root, object) {
                    Ok(changed) => result["source_changed"] = changed.into(),
                    Err(e) => result["source_error"] = e.to_string().into(),
                }
            }
            if let Some(dest) = output {
                ensure!(
                    project::ext(&dest.to_string_lossy()) == "dream"
                        && root_of(&dest).canonicalize()? == root.canonicalize()?,
                    "Choose a .dream file beside the input scene"
                );
                ensure!(!dest.exists(), "Choose a new output filename");
                world.save(&dest)?;
                result["output"] = serde_json::to_value(&dest)?;
            }
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Some(Command::Mask { scene, layer, output }) => {
            let path = bundled(&scene);
            let world = Scene::load(&path)?;
            let t = world.terrain.as_ref().ok_or_else(|| anyhow::anyhow!("Scene needs terrain"))?;
            let stamps = dreamlight::ecology::anchors(t, &world, &world.poses());
            let start = Instant::now();
            let f = dreamlight::terrain::Field::build(t, root_of(&path), stamps)?;
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            let mut report = vec![];
            for (b, mask) in t.biomes.iter().zip(&f.masks) {
                if layer.is_some_and(|id| id != b.id) {
                    continue;
                }
                if let Some(file) = &output {
                    ensure!(project::ext(&file.to_string_lossy()) == "png", "Choose a .png path");
                    mask.save(file, f.stride)?;
                }
                // The two triangles of each terrain quad give the four
                // corners weights of 1/6, 2/6, 2/6 and 1/6.
                let mut total = 0.;
                for z in 0..f.stride - 1 {
                    for x in 0..f.stride - 1 {
                        let i = x + z * f.stride;
                        let v = &mask.data;
                        total += f64::from(v[i] + 2. * (v[i + 1] + v[i + f.stride]) + v[i + 1 + f.stride]);
                    }
                }
                let area = total * f64::from(f.step).powi(2) / 6.;
                report.push(serde_json::json!({"id":b.id,"layer":b.name,"domain":b.domain,
                    "weighted_m2":area,"fraction":area/f64::from(t.size).powi(2),"enabled":b.enabled}));
            }
            ensure!(layer.is_none() || !report.is_empty(), "Unknown layer");
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"build_ms":elapsed,"grid_step":f.step,"masks":report})
                )?
            );
        }
        Some(Command::Rainfall { scene, layer, mm, output, white, apply }) => {
            let path = bundled(&scene);
            let root = root_of(&path);
            let mut world = Scene::load(&path)?;
            let t = world.terrain.as_mut().ok_or_else(|| anyhow::anyhow!("Scene needs terrain"))?;
            if !t.biomes.iter().any(|b| b.id == layer) {
                ensure!(mm.is_some() && layer != 0, "Use --mm to create a Pool layer");
                t.biomes.push(Biome {
                    id: layer,
                    name: format!("Rainwater {layer}"),
                    relief: Relief::Pool,
                    ..Default::default()
                });
            }
            let b = t.biomes.iter_mut().find(|b| b.id == layer).unwrap();
            ensure!(b.relief == Relief::Pool && b.enabled, "Expected an enabled Pool operation");
            if let Some(mm) = mm {
                b.rainfall.rain_mm = mm;
            }
            world.validate()?;
            let t = world.terrain.as_ref().unwrap();
            let f = dreamlight::terrain::Field::build(
                t,
                root,
                dreamlight::ecology::anchors(t, &world, &world.poses()),
            )?;
            let water = f.water.as_ref().unwrap();
            let report = f.mask(layer).and_then(|m| m.water).unwrap();
            if let Some(file) = output {
                ensure!(project::ext(&file.to_string_lossy()) == "png", "Use a .png output path");
                water.save(&file, f.stride, white)?;
            }
            if apply {
                world.save(&path)?;
            }
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"layer":layer,"balance":report,"final":water.balance})
                )?
            );
        }
        Some(Command::Canopy {
            scene,
            layer,
            source,
            mode,
            parts,
            material,
            drift,
            spread,
            above,
            output,
            apply,
        }) => {
            use dreamlight::canopy;
            let path = bundled(&scene);
            let root = root_of(&path);
            let mut world = Scene::load(&path)?;
            let land = world.terrain.as_mut().ok_or_else(|| anyhow::anyhow!("Scene needs terrain"))?;
            if !land.biomes.iter().any(|b| b.id == layer) {
                ensure!(source.is_some() && layer != 0, "Set --source when creating a new canopy layer");
                land.biomes.push(Biome {
                    id: layer,
                    name: format!("Canopy {layer}"),
                    domain: Domain::Canopy,
                    ..Default::default()
                });
            }
            let b = land.biomes.iter_mut().find(|b| b.id == layer).unwrap();
            ensure!(b.domain == Domain::Canopy, "Layer {layer} already has a different source");
            let p = &mut b.cover.projection;
            if let Some(value) = source {
                p.source = value;
            }
            if let Some(mode) = mode {
                p.model = serde_json::from_value(mode.into())?;
            }
            if let Some(parts) = parts {
                p.parts = serde_json::from_value(parts.into())?;
            }
            if let Some(slot) = material {
                p.parts = Intercept::Material;
                p.material = slot;
            }
            if !drift.is_empty() {
                p.drift = glam::Vec2::from_slice(&drift);
            }
            if let Some(v) = spread {
                p.spread = v;
            }
            if let Some(v) = above {
                p.above = v;
            }
            let data = canopy::capture(&world, layer, root)?;
            if let Some(file) = output {
                ensure!(project::ext(&file.to_string_lossy()) == "png", "Use a .png output path");
                atomic_write(&file, &data.encode()?)?;
            }
            if apply {
                data.apply(&mut world, root)?;
                world.save(&path)?;
            }
            println!("{}", serde_json::to_string_pretty(&data)?);
        }
        Some(Command::Silhouette { model, material, uv, size, output }) => {
            ensure!(project::ext(&output.to_string_lossy()) == "png", "Choose a PNG file for coverage");
            let mask = dreamlight::assets::coverage::silhouette(&model, &material, uv, size)?;
            let mut encoded = std::io::Cursor::new(Vec::new());
            mask.write_to(&mut encoded, image::ImageFormat::Png)?;
            atomic_write(&output, &encoded.into_inner())?;
            println!("{}   {size} × {size}   TEXCOORD_{uv}", output.display());
        }
        Some(Command::Fracture {
            scene,
            entity,
            output,
            width,
            height,
            gap,
            intact,
            impact,
            turn,
            elevation,
            distance,
            pieces,
            seed,
        }) => {
            use anyhow::Context;
            use dreamlight::fracture;
            ensure!(
                (64..=8192).contains(&width)
                    && (64..=8192).contains(&height)
                    && (0.0..=5.).contains(&gap)
                    && (0.25..=24.).contains(&distance)
                    && turn.is_finite()
                    && (0.1..=89.).contains(&elevation)
                    && impact.is_none_or(|t| (0.0..=30.).contains(&t)),
                "Invalid fracture view"
            );
            let path = bundled(&scene);
            let root = root_of(&path);
            let world = Scene::load(&path)?;
            let mut item = world.get(entity).context("Select an existing entity")?.clone();
            let mesh = item.mesh.as_ref().context("Choose a mesh")?;
            let b = item.breakable.get_or_insert_with(Default::default);
            if let Some(n) = pieces {
                b.fragments = n;
            }
            if let Some(k) = seed {
                b.fracture.seed = k;
            }
            let source = dreamlight::assets::load(root, &mesh.source)?;
            let start = Instant::now();
            let assembly = fracture::cut(&source, mesh.part, b)?;
            println!("{} pieces in {:.3} ms", assembly.fragments.len(), start.elapsed().as_secs_f64() * 1000.);
            let stage = fracture::stage::Stage::new(&item, assembly.bounds, &world.environment.sky);
            let cam = stage.camera(turn, elevation, distance, width as f32 / height as f32);
            let mut r =
                Renderer::new(Gpu::headless()?, root, [width, height], Quality::High, &world.environment.sky)?;
            let state = if intact {
                stage.world
            } else if let Some(t) = impact {
                let g = stage.impact(root, None, &cam, t)?;
                println!(
                    "Simulated {} steps, {} moving fragments, {:?}",
                    g.ticks,
                    g.scene.entities.len().saturating_sub(3),
                    g.diagnostics
                );
                g.scene
            } else {
                stage.separate(&assembly, gap)?
            };
            for _ in 0..12 {
                r.render(&state, &cam, &Options { time: impact.unwrap_or(0.), ..Default::default() })?;
            }
            r.save(&output)?;
            atomic_write(&output.with_extension("json"), &serde_json::to_vec_pretty(&assembly.stats)?)?;
            println!("{}   {:?}", output.display(), assembly.stats);
        }
        Some(Command::Shaders { folder, init }) => {
            use dreamlight::render::shaders::ShaderSet;
            if init {
                ShaderSet::default().export(&folder)?;
            }
            let candidate = ShaderSet::read(&folder)?;
            candidate.validate()?;
            let mut test =
                Renderer::new(Gpu::headless()?, std::path::Path::new("."), [160, 96], Quality::High, "")?;
            test.install_shaders(&candidate)?;
            println!("Six WGSL files compiled for {}  {}", test.gpu.info.name, folder.display());
        }
        Some(Command::Edit { scene, quality, mute, smoke_frames }) => {
            desktop::launch(Some(scene), false, serde_json::from_value(quality.into())?, smoke_frames, mute)?
        }
        Some(Command::Play { scene, quality, mute, smoke_frames }) => {
            desktop::launch(Some(scene), true, serde_json::from_value(quality.into())?, smoke_frames, mute)?
        }
        Some(Command::Surface {
            graph: key,
            root,
            preset,
            size,
            seed,
            arrange,
            check,
            shader,
            preview,
            view,
            solo,
        }) => {
            use dreamlight::material::{Baker, Document, Program};
            let mut graph = if let Some(p) = preset {
                ensure!(
                    !root.join(&key).exists() || check || solo.is_some(),
                    "Graph exists. Omit --preset to bake it or choose another name."
                );
                p.graph()
            } else {
                Document::read(&root, &key)?.graph
            };
            if let Some(n) = size {
                graph.side = n;
            }
            if let Some(n) = seed {
                graph.seed = n;
            }
            if arrange {
                graph.arrange()?;
            }
            if let Some(ref path) = shader {
                ensure!(
                    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wgsl")),
                    "Export a .wgsl file"
                );
            }
            if let Some(ref path) = preview {
                ensure!(
                    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")),
                    "Export a .png preview"
                );
            }
            let program = Program::compile(&root, &key, &graph, solo)?;
            program.validate()?;
            println!(
                "{}   {} nodes   {} input images   {} × {}",
                graph.name,
                graph.nodes.len(),
                program.textures.len(),
                graph.side,
                graph.side
            );
            if let Some(path) = shader {
                atomic_write(&path, program.source.as_bytes())?;
            }
            if !check {
                let gpu = Gpu::headless()?;
                let mut baker = Baker::new(&gpu)?;
                if let Some(path) = preview {
                    let images = baker.preview(&root, &key, &graph, solo, graph.side.min(1024))?;
                    images.display(view, 0.72, 1.).save(&path)?;
                    println!("Preview   {}", path.display());
                }
                if solo.is_none() {
                    let start = Instant::now();
                    let document = Document::publish(&mut baker, &root, &key, &graph)?;
                    let result = dreamlight::assets::Maps::from_path(&root, &key)?;
                    println!(
                        "Baked {} in {:.3}s   {}",
                        root.join(&key).display(),
                        start.elapsed().as_secs_f32(),
                        result.base
                    );
                    if document.bake.as_ref().is_some_and(|b| b.alpha) {
                        println!("Alpha mask   {}", result.opacity);
                    }
                }
            }
        }
        Some(Command::Cook { scene, quality, output }) => {
            let start = Instant::now();
            let preset = serde_json::from_value(quality.into())?;
            let report = dreamlight::render::cook(&scene, preset)?;
            println!(
                "{} BC7 arrays ({} newly encoded) · {:.1} MiB to {:.1} MiB · {:.2}s",
                report.files().len(),
                report.written,
                report.original as f64 / 1048576.,
                report.encoded as f64 / 1048576.,
                start.elapsed().as_secs_f32()
            );
            if let Some(path) = output {
                let count = project::pack_with_cache(&scene, &path, &report)?;
                println!("Packed {count} files into {}", path.display());
            }
        }
        Some(Command::Pack { scene, output }) => {
            println!("Packed {} files into {}", project::pack(&scene, &output)?, output.display());
        }
        Some(Command::Export { scene, output }) => {
            let exe = std::env::current_exe()?;
            let gui =
                root_of(&exe).join(if cfg!(windows) { "dreamlight-studio.exe" } else { "dreamlight-studio" });
            let studio = root_of(&exe).join(if cfg!(windows) { "Dreamlight.exe" } else { "Dreamlight" });
            let player = if gui.is_file() {
                gui
            } else if studio.is_file() {
                studio
            } else {
                exe
            };
            let path = project::export(&scene, &output, &player)?;
            println!("Built {}", path.display());
        }
        Some(Command::Snapshot {
            lighting,
            scene,
            output,
            width,
            height,
            frames,
            quality,
            panel,
            profile,
            tick,
            foot,
            logic_report,
            play,
            menu,
            terrain,
            tracks,
            probes,
            mask,
            sediment,
            pools,
            decals,
            surface,
            bare,
            select,
            probe,
            sequence,
            time,
            movie,
            study,
            grade,
        }) => {
            let path = bundled(&scene);
            let package = if project::ext(&path.to_string_lossy()) == "dlpak" {
                Some(project::unpack(&path)?)
            } else {
                None
            };
            let scene = package.as_ref().map_or(path, |m| m.path.clone());
            let world = Scene::load_lit(&scene, &lighting)?;
            let mut e = Editor::new(scene, world, play || menu.is_some());
            if let Some(index) = menu {
                e.show_menu(index)?;
            }
            e.options.quality = serde_json::from_value(quality.into())?;
            e.drawer = match panel.to_ascii_lowercase().as_str() {
                "assets" | "prefabs" => Drawer::Assets,
                "player" => {
                    e.selection = Selection::Player;
                    Drawer::Assets
                }
                "biomes" => Drawer::Biomes,
                "timeline" | "sequencer" => Drawer::Timeline,
                "logic" => Drawer::Logic,
                "mixer" | "audio" => Drawer::Mixer,
                "profiler" | "objects" | "textures" | "trace" => Drawer::Profiler,
                "console" => Drawer::Console,
                "script" => Drawer::Script,
                "shaders" | "wgsl" => Drawer::Shaders,
                "fracture" => Drawer::Fracture,
                "motion" | "footing" => Drawer::Motion,
                "lamps" => Drawer::Lamps,
                "model" => Drawer::Model,
                _ => anyhow::bail!("Unknown tools panel {panel}"),
            };
            if let Some(report) = logic_report {
                e.import_logic_trace(&report)?;
            }
            if panel.eq_ignore_ascii_case("objects") {
                e.profile_page = dreamlight::editor::ProfilePage::Objects;
            } else if panel.eq_ignore_ascii_case("textures") {
                e.profile_page = dreamlight::editor::ProfilePage::Textures;
            } else if panel.eq_ignore_ascii_case("trace") {
                e.profile_page = dreamlight::editor::ProfilePage::Trace;
            }
            if let Some(file) = profile {
                e.load_profile(&file, tick)?;
            }
            if e.drawer == Drawer::Biomes {
                e.show_biomes(0);
            }
            if let Some(id) = mask {
                e.preview_biome(id, bare);
            }
            if let Some(id) = sediment {
                e.preview_erosion(id, bare)?;
            }
            if let Some(id) = pools {
                e.preview_pool(id, bare)?;
            }
            if terrain {
                e.selection = Selection::Terrain;
                e.tool = Tool::Sculpt;
            }
            if tracks {
                e.show_tracks();
            }
            if probes {
                e.selection = Selection::Lighting;
                e.show_probes = true;
            }
            if let Some(id) = select {
                ensure!(e.scene.get(id).is_some(), "No object #{id}");
                e.selection = Selection::Object(id);
            }
            if let Some(index) = sequence {
                e.seek(index, time)?;
            }
            if panel.eq_ignore_ascii_case("lamps") {
                e.show_lamps(time);
            }
            if panel.eq_ignore_ascii_case("motion") || panel.eq_ignore_ascii_case("footing") {
                e.show_motion(time)?;
                if panel.eq_ignore_ascii_case("footing") {
                    e.inspect_sole(foot)?;
                }
            }
            if panel.eq_ignore_ascii_case("prefabs") {
                e.show_prefabs();
            }
            if decals {
                e.options.view = ViewMode::Decals;
            }
            if movie {
                e.show_recording();
            }
            if let Some(key) = surface.as_deref() {
                e.show_surface(Some(key))?;
            }
            let mut app = Offscreen::new(e, [width, height])?;
            app.run(frames.max(1))?;
            if surface.is_some() {
                let start = Instant::now();
                while !app.studio.editor.surface_ready()? {
                    ensure!(start.elapsed().as_secs() < 60, "Surface preview timed out");
                    app.run(1)?;
                }
                app.run(3)?;
            }
            if grade {
                app.studio.editor.show_grading();
                app.run(12)?;
            }
            if study {
                app.studio.editor.start_study()?;
                let start = Instant::now();
                while app.studio.editor.comparing() {
                    ensure!(start.elapsed().as_secs() < 120, "Study exceeded two minutes");
                    app.run(1)?;
                }
                app.run(5)?;
            }
            if probe.len() == 2 {
                app.studio.editor.sample_surface(&app.studio.renderer, glam::Vec2::from_slice(&probe))?;
                app.run(16)?;
            }
            app.save(&output)?;
            if let Some(key) = surface {
                println!("{}   Surface graph   {}", output.display(), key);
            } else {
                println!(
                    "{}   {:?}   {} visible instances",
                    output.display(),
                    app.studio.editor.viewport,
                    app.studio.renderer.stats.visible
                );
            }
        }
        Some(Command::Study {
            scene,
            output,
            x,
            y,
            dx,
            dy,
            columns,
            rows,
            width,
            height,
            samples,
            quality,
            sequence,
            time,
        }) => {
            let path = bundled(&scene);
            let mut world = Scene::load(&path)?;
            if let Some(index) = sequence {
                let seq =
                    world.sequences.get(index).ok_or_else(|| anyhow::anyhow!("Missing sequence {index}"))?;
                seq.apply(time, &mut world.camera, &mut world.entities);
                seq.seek_surface(time, world.impressions.len(), &mut world.impressions, &mut world.touches);
            }
            let study = Study {
                passage: sequence.and_then(|i| world.sequences[i].passage(time)),
                x,
                y,
                step_x: dx.unwrap_or_else(|| x.increment()),
                step_y: dy.unwrap_or_else(|| y.increment()),
                columns,
                rows,
                size: [width, height],
                quality: serde_json::from_value(quality.into())?,
                samples,
                time,
            };
            study.save(&world, root_of(&path), &output)?;
            println!(
                "{} × {} views of {} and {} saved to {} and {}",
                columns,
                rows,
                x.name(),
                y.name(),
                output.display(),
                output.with_extension("json").display()
            );
        }
        Some(Command::Look { scene, output }) => {
            let path = bundled(&scene);
            Scene::load(&path)?.post.grade.export(root_of(&path), &output)?;
            println!("Exported {}", output.display());
        }
        Some(Command::Render {
            lighting,
            scene,
            output,
            width,
            height,
            time,
            quality,
            view,
            diffuse,
            grade_split,
            originals,
            occlusion,
            whole_cutouts,
            fresh_lamps,
            direct_terrain,
            all_lights,
            shaders,
            textures,
            breakdown,
            sequence,
            samples,
            inspect,
        }) => {
            let path = bundled(&scene);
            let package = (project::ext(&path.to_string_lossy()) == "dlpak")
                .then(|| project::unpack(&path))
                .transpose()?;
            let scene = package.as_ref().map_or(path, |m| m.path.clone());
            let mut world = Scene::load_lit(&scene, &lighting)?;
            let root = root_of(&scene);
            let quality: Quality = serde_json::from_value(quality.into())?;
            let view: ViewMode = serde_json::from_value(view.into())?;
            if let Some(name) = diffuse {
                world.post.diffuse = serde_json::from_value(name.into())?;
            }
            if let Some(i) = sequence {
                let seq = world.sequences.get(i).ok_or_else(|| anyhow::anyhow!("Missing sequence {i}"))?;
                seq.apply(time, &mut world.camera, &mut world.entities);
                seq.seek_surface(time, world.impressions.len(), &mut world.impressions, &mut world.touches);
            }
            ensure!(width > 0 && height > 0 && width <= 8192 && height <= 8192, "Invalid resolution");
            let gpu = Gpu::headless()?;
            println!("{} / {:?}", gpu.info.name, gpu.info.backend);
            let start = Instant::now();
            let mut renderer = Renderer::new(gpu, root, [width, height], quality, &world.environment.sky)?;
            let count =
                samples.unwrap_or(if world.post.temporal && quality != Quality::Low && view == ViewMode::Lit {
                    16
                } else {
                    1
                });
            if let Some(path) = shaders {
                renderer.install_shaders(&dreamlight::render::shaders::ShaderSet::read(&path)?)?;
            }
            renderer.resources.use_blocks = !originals;
            if breakdown.is_some() {
                renderer.geometry_costs = Some(Vec::new());
            }
            for sample in 0..count {
                renderer.render(
                    &world,
                    &world.camera,
                    &Options {
                        time,
                        view,
                        quality,
                        grade_split,
                        occlusion,
                        spatial_cutouts: !whole_cutouts,
                        cache_lamps: !fresh_lamps,
                        terrain_prepass: !direct_terrain,
                        clustered_lights: !all_lights,
                        passage: sequence.and_then(|i| world.sequences[i].passage(time)),
                        ..Default::default()
                    },
                )?;
                if sample == 0
                    && let Some(path) = &textures
                {
                    atomic_write(path, &serde_json::to_vec_pretty(&renderer.resources.texture_costs)?)?;
                }
                if sample == 0
                    && let Some(path) = &breakdown
                {
                    atomic_write(path, &serde_json::to_vec_pretty(&renderer.geometry_costs.take().unwrap())?)?;
                }
            }
            renderer.gpu.wait()?;
            let first_frame = start.elapsed();
            renderer.save(&output)?;
            for pair in inspect.as_chunks::<2>().0 {
                let pixel = renderer.inspect(glam::Vec2::from_slice(pair))?;
                let name = world
                    .get(pixel.id)
                    .map_or(if pixel.world.is_some() { "Terrain" } else { "Sky" }, |e| e.name.as_str());
                println!("{}", serde_json::json!({"object":name,"uv":pair,"sample":pixel}));
            }
            let s = &renderer.stats;
            println!(
                "{}  {}×{}  cold capture ({count} samples) {:.3}s\n{} draws  {} visible  {} triangles  {} shadow triangles  {} lights  {} local shadow views  {} KiB light index",
                output.display(),
                width,
                height,
                first_frame.as_secs_f32(),
                s.draws,
                s.visible,
                s.triangles,
                s.shadow_triangles,
                s.lights,
                s.local_faces,
                s.light_index_bytes.div_ceil(1024)
            );
        }
        Some(Command::Record {
            lighting,
            scene,
            output,
            sequence,
            width,
            height,
            fps,
            start,
            end,
            samples,
            crf,
            quality,
            mute,
        }) => {
            use dreamlight::capture::{self, Settings};
            let path = bundled(&scene);
            let package = if project::ext(&path.to_string_lossy()) == "dlpak" {
                Some(project::unpack(&path)?)
            } else {
                None
            };
            let path = package.as_ref().map_or(path, |m| m.path.clone());
            let world = Scene::load_lit(&path, &lighting)?;
            let settings = Settings {
                output,
                sequence,
                size: [width, height],
                fps,
                start,
                end,
                samples,
                crf,
                audio: !mute,
                quality: serde_json::from_value(quality.into())?,
            };
            let count = settings.frames(&world)?;
            println!(
                "Recording {} at {width}x{height}, {count} frames at {fps} fps",
                world.sequences[sequence].name
            );
            let clock = Instant::now();
            capture::record(&world, root_of(&path), &settings, &Default::default())?;
            println!("Saved {} in {:.2}s", settings.output.display(), clock.elapsed().as_secs_f32());
        }
        Some(Command::Bench {
            lighting,
            scene,
            width,
            height,
            frames,
            quality,
            sequence,
            output,
            occlusion,
            whole_cutouts,
            fresh_lamps,
            direct_terrain,
            all_lights,
            shaders,
        }) => {
            let quality = serde_json::from_value(quality.into())?;
            let value = dreamlight::benchmark::measure_lit(
                &bundled(&scene),
                [width, height],
                frames,
                sequence,
                Options {
                    quality,
                    occlusion,
                    spatial_cutouts: !whole_cutouts,
                    cache_lamps: !fresh_lamps,
                    terrain_prepass: !direct_terrain,
                    clustered_lights: !all_lights,
                    ..Default::default()
                },
                shaders.as_deref(),
                &lighting,
            )?;
            let text = serde_json::to_string_pretty(&value)?;
            println!("{text}");
            if let Some(path) = output {
                atomic_write(&path, text.as_bytes())?;
            }
        }
        Some(Command::Replay {
            lighting,
            tape,
            scene,
            width,
            height,
            quality,
            snapshots,
            trace,
            costs,
            occlusion,
            whole_cutouts,
            fresh_lamps,
            movie,
            mute,
            output,
        }) => {
            let tape = dreamlight::replay::Tape::load(&bundled(&tape))?;
            let size = [width, height];
            let quality = serde_json::from_value(quality.into())?;
            let movie = movie.map(|output| dreamlight::capture::Settings {
                output,
                size,
                quality,
                audio: !mute,
                ..Default::default()
            });
            let value = dreamlight::benchmark::replay(
                &bundled(&scene),
                tape,
                size,
                quality,
                snapshots.as_deref(),
                movie,
                dreamlight::benchmark::ReplayProfile {
                    trace: trace.as_deref(),
                    lighting: &lighting,
                    objects: costs,
                    occlusion,
                    whole_cutouts,
                    fresh_lamps,
                },
            )?;
            let text = serde_json::to_string_pretty(&value)?;
            println!("{text}");
            if let Some(path) = output {
                atomic_write(&path, text.as_bytes())?;
            }
        }
        Some(Command::Bake { scene, apply, lighting, save_setup }) => {
            use dreamlight::render::volume;
            let path = bundled(&scene);
            let root = root_of(&path);
            let mut world = Scene::load(&path)?;
            let mut setup =
                lighting.as_ref().map(|key| dreamlight::lighting::Setup::load(root, key)).transpose()?;
            if let Some(s) = &setup {
                s.apply(&mut world)?;
            }
            let start = Instant::now();
            let count = world.illumination.grid.count();
            let glossy = world.illumination.reflections.len();
            println!(
                "Baking {count} diffuse and {glossy} reflection probes ({} HDR faces)",
                (count + glossy) * 6
            );
            let data = volume::bake(&world, root, &volume::Progress::default())?;
            let file = data.save(root)?;
            println!("{}   {:.2}s", file, start.elapsed().as_secs_f32());
            world.illumination.file = file;
            world.illumination.enabled = true;
            if apply {
                world.save(&path)?;
            } else if let Some(name) = save_setup {
                let mut baked = setup
                    .take()
                    .unwrap_or_else(|| dreamlight::lighting::Setup::capture(&world, true, false, true));
                baked.probes = Some(world.illumination);
                println!("Saved {}", baked.save(root, &name)?);
            }
        }
        Some(Command::Clearance { scene, sequence, track, samples, padding, fail_on_contact, trim_to }) => {
            let path = bundled(&scene);
            let mut world = Scene::load(&path)?;
            let mut renderer = Renderer::new(
                Gpu::headless()?,
                root_of(&path),
                [16, 16],
                Quality::Low,
                &world.environment.sky,
            )?;
            renderer.prepare(&world)?;
            let mut hits =
                dreamlight::clearance::check(&world, &renderer.resources, sequence, track, samples, padding)?;
            if let Some(dest) = trim_to {
                ensure!(
                    dest.extension().is_some_and(|s| s.eq_ignore_ascii_case("dream"))
                        && root_of(&dest).canonicalize()? == root_of(&path).canonicalize()?
                        && !dest.try_exists()?,
                    "Choose an unused .dream filename beside the source scene"
                );
                let removed = dreamlight::clearance::exclude_generated(&mut world, &renderer.resources, &hits)?;
                renderer.prepare(&world)?;
                hits = dreamlight::clearance::check(
                    &world,
                    &renderer.resources,
                    sequence,
                    track,
                    samples,
                    padding,
                )?;
                world.save(&dest)?;
                eprintln!("Saved {} with {removed} generated instances excluded", dest.display());
            }
            println!("{}", serde_json::to_string_pretty(&hits)?);
            ensure!(!fail_on_contact || hits.is_empty(), "Found {} obstructions", hits.len());
        }
        Some(Command::Check { scene }) => {
            let entry = bundled(&scene);
            let mounted = if project::ext(&entry.to_string_lossy()) == "dlpak" {
                Some(project::unpack(&entry)?)
            } else {
                None
            };
            let path = mounted.as_ref().map_or(entry, |p| p.path.clone());
            let world = Scene::load(&path)?;
            let deps = project::Dependencies::gather(&path)?;
            println!("{}  {} entities, {} reachable files", world.name, world.entities.len(), deps.files.len());
            ensure!(deps.warnings.is_empty(), "{}", deps.warnings.join("\n"));
        }
        None => desktop::launch(None, false, Quality::High, 0, false)?,
    }
    Ok(())
}
