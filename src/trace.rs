//! Interchange between Studio's live profiler and synchronized input replays.
//! One JSON record per frame. Geometry dumps are sparse and optional.
use crate::render::{GeometryCost, GpuTimes, RenderStats};
use crate::scene::{Camera, Quality, atomic_write};
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
};

pub const LIVE_LIMIT: usize = 18_000;
const IMPORT_LIMIT: usize = 150_000;
const MAX_BYTES: u64 = 192 * 1024 * 1024;
const MAX_ROW: u64 = 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq)]
pub enum Clock {
    #[default]
    Replay,
    Live,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Frame {
    pub tick: u64,
    pub ms: f32,
    pub submit: f32,
    pub encode: f32,
    pub gpu: Option<GpuTimes>,
    pub position: Vec3,
    pub draws: u32,
    pub tris: u64,
    pub shadows: u64,
    #[serde(default)]
    pub local_faces: u32,
    #[serde(default)]
    pub reused_faces: u32,
    #[serde(default)]
    pub local_triangles: u64,
    #[serde(default)]
    pub unshadowed_lamps: u32,
    #[serde(default)]
    pub sector_triangles: u64,
    #[serde(default)]
    pub terrain: u64,
    #[serde(default)]
    pub partial: u32,
    #[serde(default)]
    pub shadow_pixels: u64,
    #[serde(default)]
    pub soil: u32,
    #[serde(default)]
    pub soil_texels: u32,
    #[serde(default)]
    pub marks: usize,
    #[serde(default)]
    pub clock: Clock,
    #[serde(default)]
    pub size: [u32; 2],
    #[serde(default)]
    pub scene: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<Quality>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub checkpoint: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<GeometryCost>,
}
impl Frame {
    pub fn capture(stats: &RenderStats, scene: &str, quality: Quality, camera: &Camera) -> Self {
        Self {
            tick: 0,
            ms: 0.,
            submit: 0.,
            encode: stats.cpu_ms,
            gpu: None,
            position: camera.position,
            draws: stats.draws,
            tris: stats.triangles,
            shadows: stats.shadow_triangles,
            local_faces: stats.local_faces,
            reused_faces: stats.reused_faces,
            local_triangles: stats.local_triangles,
            unshadowed_lamps: stats.unshadowed_lamps,
            sector_triangles: stats.sector_triangles,
            terrain: stats.terrain_triangles,
            partial: stats.shadow_patches,
            shadow_pixels: stats.shadow_pixels,
            soil: stats.soil_uploads,
            soil_texels: stats.soil_texels,
            marks: 0,
            clock: Clock::Replay,
            size: stats.size,
            scene: scene.to_owned(),
            quality: Some(quality),
            camera: Some(camera.clone()),
            checkpoint: String::new(),
            objects: vec![],
        }
    }
    pub fn attach_objects(&mut self, objects: Option<&[GeometryCost]>) {
        if let Some(rows) = objects {
            // Keep both geometry and shadow-heavy entities. The full frame
            // totals remain independent of this optional shortlist.
            self.objects = rows.to_vec();
            self.objects.sort_unstable_by_key(|r| (std::cmp::Reverse(r.triangles() + r.casters()), r.id));
            self.objects.truncate(1024);
        }
    }
    /// Group complete asset paths, keeping the heaviest member as a jump target.
    /// Old or procedural rows without a source remain individually selectable.
    pub fn by_asset(&self) -> Vec<GeometryCost> {
        let mut groups = std::collections::HashMap::<&str, usize>::new();
        let mut rows = Vec::<GeometryCost>::new();
        for obj in &self.objects {
            if obj.source.is_empty() {
                rows.push(obj.clone());
                continue;
            }
            let i = *groups.entry(obj.source.as_str()).or_insert_with(|| {
                let name =
                    Path::new(&obj.source).file_name().unwrap_or_default().to_string_lossy().into_owned();
                rows.push(GeometryCost { source: obj.source.clone(), name, id: obj.id, ..Default::default() });
                rows.len() - 1
            });
            let row = &mut rows[i];
            row.instances = row.instances.saturating_add(obj.instances);
            row.local += obj.local;
            for j in 0..3 {
                row.lod[j] += obj.lod[j];
                row.shadows[j] += obj.shadows[j];
            }
        }
        rows.sort_unstable_by_key(|r| (std::cmp::Reverse(r.triangles() + r.casters()), r.id));
        rows
    }
    pub fn write(&self, bytes: &mut Vec<u8>) -> Result<()> {
        let offset = bytes.len();
        serde_json::to_writer(&mut *bytes, self)?;
        bytes.push(b'\n');
        ensure!((bytes.len() - offset) as u64 <= MAX_ROW, "A profile frame is larger than 1 MiB");
        Ok(())
    }
    fn validate(&self) -> Result<()> {
        let valid = |t: f32| (0.0..=86_400_000.).contains(&t);
        ensure!(
            self.position.is_finite() && [self.ms, self.submit, self.encode].into_iter().all(valid),
            "Invalid frame measurements"
        );
        if let Some(g) = self.gpu {
            ensure!(
                [g.shadows, g.geometry, g.volume, g.lighting, g.post, g.total].into_iter().all(valid),
                "Invalid GPU timing"
            );
        }
        if let Some(cam) = &self.camera {
            ensure!(
                cam.valid() && cam.position.abs().max_element() < 1.0e8 && cam.far <= 1.0e8,
                "Invalid profile camera"
            );
        }
        ensure!(
            self.objects.len() <= 1024
                && self.objects.iter().all(|r| r
                    .lod
                    .iter()
                    .chain(&r.shadows)
                    .chain([&r.local])
                    .all(|&n| n <= u64::MAX / 8192)),
            "Invalid object measurements"
        );
        Ok(())
    }
}
pub fn load(path: &Path) -> Result<Vec<Frame>> {
    let mut file = BufReader::new(std::fs::File::open(path)?);
    let mut data = vec![];
    let mut bytes = vec![];
    let mut read = 0;
    loop {
        bytes.clear();
        let n = file.by_ref().take(MAX_ROW + 1).read_until(b'\n', &mut bytes)? as u64;
        if n == 0 {
            break;
        }
        read += n;
        ensure!(
            n <= MAX_ROW && read <= MAX_BYTES && data.len() < IMPORT_LIMIT,
            "Trace exceeds the viewer's input limit"
        );
        let frame: Frame = serde_json::from_slice(&bytes)
            .with_context(|| format!("Invalid trace record {}", data.len() + 1))?;
        frame.validate().with_context(|| format!("Check trace record {}", data.len() + 1))?;
        data.push(frame);
    }
    ensure!(!data.is_empty(), "Trace has no frame samples");
    Ok(data)
}
pub fn save(path: &Path, frames: &[Frame]) -> Result<()> {
    ensure!(!frames.is_empty(), "Nothing to export");
    let mut bytes = Vec::new();
    for frame in frames {
        frame.write(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_BYTES, "Trace is larger than 192 MiB");
    }
    atomic_write(path, &bytes)
}
