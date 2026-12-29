//! Contact sheets of controlled changes to one shot. Every tile starts a fresh
//! history at the same camera and time, using a single resident asset set.
use crate::{
    render::{Gpu, Options, Renderer},
    scene::{Camera, Quality, Scene, atomic_write},
};
use anyhow::{Context, Result, ensure};
use image::{GenericImage, RgbaImage};
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Axis {
    Azimuth,
    Elevation,
    Intensity,
    SunRadius,
    SkyLight,
    Fog,
    Shafts,
    Exposure,
    ShadowLift,
    HighlightRecovery,
    EdgeWeight,
    FineContrast,
    Temperature,
    Contrast,
    Saturation,
    Grade,
    Grain,
    GrainSize,
    Relief,
    BankSlope,
    BankBlend,
    HeightBlend,
    Wetness,
    Occlusion,
    Bounce,
    BounceRadius,
}
impl Axis {
    pub fn name(self) -> &'static str {
        self.info().0
    }
    pub fn increment(self) -> f32 {
        self.info().1
    }
    fn info(self) -> (&'static str, f32, f32, f32) {
        use Axis::*;
        match self {
            Azimuth => ("Sun azimuth", 8., -360., 360.),
            Elevation => ("Sun elevation", 5., -90., 90.),
            Intensity => ("Sun intensity", 3., 0., 500.),
            SunRadius => ("Sun radius", 0.15, 0., 2.),
            SkyLight => ("Sky light", 0.15, 0., 4.),
            Fog => ("Fog density", 0.004, 0., 0.5),
            Shafts => ("Light shafts", 0.1, 0., 4.),
            Exposure => ("Exposure", 0.4, -10., 10.),
            ShadowLift => ("Shadow lift", 0.45, 0., 3.),
            HighlightRecovery => ("Highlight recovery", 0.25, 0., 3.),
            EdgeWeight => ("Edge weight", 0.2, 0., 1.),
            FineContrast => ("Fine contrast", 0.08, -0.2, 0.4),
            Temperature => ("Temperature", 0.15, -1., 1.),
            Contrast => ("Contrast", 0.07, 0.25, 2.),
            Saturation => ("Saturation", 0.13, 0., 2.),
            Grade => ("Grade amount", 0.25, 0., 1.),
            Grain => ("Fine grain", 0.17, 0., 1.),
            GrainSize => ("Grain size", 0.12, 0.02, 8.),
            Relief => ("Relief", 0.012, 0., 0.2),
            BankSlope => ("Bank slope", 8., 12., 80.),
            BankBlend => ("Bank blend", 0.15, 0., 1.),
            HeightBlend => ("Height blend", 0.13, 0., 1.),
            Wetness => ("Wetness", 0.12, 0., 1.),
            Occlusion => ("Occlusion", 0.25, 0., 3.),
            Bounce => ("Bounce gain", 0.35, 0., 5.),
            BounceRadius => ("Bounce radius", 0.25, 0.01, 5.),
        }
    }
    fn field(self, s: &mut Scene) -> Result<&mut f32> {
        use Axis::*;
        Ok(match self {
            Azimuth => &mut s.environment.sun_azimuth,
            Elevation => &mut s.environment.sun_altitude,
            Intensity => &mut s.environment.sun_strength,
            SunRadius => &mut s.environment.sun_radius,
            SkyLight => &mut s.environment.sky_light,
            Fog => &mut s.environment.fog_density,
            Shafts => &mut s.environment.shafts,
            Exposure => &mut s.post.exposure,
            ShadowLift => &mut s.post.local_exposure.shadows,
            HighlightRecovery => &mut s.post.local_exposure.highlights,
            EdgeWeight => &mut s.post.local_exposure.edges,
            FineContrast => &mut s.post.local_exposure.detail,
            Temperature => &mut s.post.temperature,
            Contrast => &mut s.post.contrast,
            Saturation => &mut s.post.saturation,
            Grade => &mut s.post.grade.amount,
            Wetness => &mut s.environment.wetness,
            Occlusion => &mut s.post.ao,
            Bounce => &mut s.post.contact_light.strength,
            BounceRadius => &mut s.post.contact_light.radius,
            axis => {
                let t = s.terrain.as_mut().context("Select a scene with terrain to compare ground settings")?;
                match axis {
                    Grain => &mut t.detail.grain,
                    GrainSize => {
                        ensure!(
                            !t.detail.micro.material.is_empty(),
                            "Choose a grain source in Material layers first"
                        );
                        &mut t.detail.micro.size
                    }
                    Relief => &mut t.relief,
                    BankSlope => &mut t.detail.banks.slope,
                    BankBlend => &mut t.detail.banks.strength,
                    HeightBlend => &mut t.detail.transition,
                    _ => unreachable!(),
                }
            }
        })
    }
    fn samples(self, scene: &mut Scene, count: u32, step: f32) -> Result<Vec<f32>> {
        let v = *self.field(scene)?;
        let (_, _, lo, hi) = self.info();
        ensure!(step.is_finite() && step > 0. && v.is_finite(), "Use a positive step for {}", self.name());
        // Shift a study at the end of a slider instead of showing duplicate
        // clamped tiles. Keep the artist's original value on the grid.
        let step = step.min((hi - lo) / count.max(1) as f32);
        let before = ((v - lo) / step + 0.00001).floor() as u32;
        let after = ((hi - v) / step + 0.00001).floor() as u32;
        let home = (count / 2).min(before).max((count - 1).saturating_sub(after));
        Ok((0..count).map(|i| (v + step * (i as f32 - home as f32)).clamp(lo, hi)).collect())
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Study {
    pub x: Axis,
    pub y: Axis,
    pub step_x: f32,
    pub step_y: f32,
    pub columns: u32,
    pub rows: u32,
    pub size: [u32; 2],
    pub quality: Quality,
    pub samples: u32,
    pub time: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passage: Option<crate::passage::Passage>,
}
impl Default for Study {
    fn default() -> Self {
        Self {
            x: Axis::Azimuth,
            y: Axis::Elevation,
            step_x: Axis::Azimuth.increment(),
            step_y: Axis::Elevation.increment(),
            columns: 3,
            rows: 3,
            size: [448, 252],
            quality: Quality::High,
            samples: 4,
            time: 1.2,
            passage: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Tile {
    pub column: u32,
    pub row: u32,
    pub x: f32,
    pub y: f32,
}
impl Study {
    pub fn tiles(&self, scene: &Scene) -> Result<Vec<Tile>> {
        ensure!(self.x != self.y, "Choose different settings on the two axes");
        ensure!((1..=9).contains(&self.columns) && (1..=9).contains(&self.rows), "Use 1 to 9 rows and columns");
        ensure!((1..=32).contains(&self.samples) && self.time.is_finite(), "Invalid sample count or time");
        ensure!(
            self.size.iter().all(|s| (32..=4096).contains(s))
                && self.size[0] * self.columns <= 8192
                && self.size[1] * self.rows <= 8192,
            "Study must fit in 8192 × 8192 pixels"
        );
        if [self.x, self.y].iter().any(|axis| {
            matches!(axis, Axis::ShadowLift | Axis::HighlightRecovery | Axis::EdgeWeight | Axis::FineContrast)
        }) {
            ensure!(
                scene.post.local_exposure.enabled,
                "Enable Local exposure in Film & exposure before comparing its controls"
            );
        }
        if [self.x, self.y].iter().any(|axis| matches!(axis, Axis::Bounce | Axis::BounceRadius)) {
            ensure!(
                scene.post.contact_light.enabled && self.quality.rank() >= 2,
                "Enable screen-space bounce in World and choose High or Ultra to compare bounced light"
            );
        }
        let mut probe = scene.clone();
        let xs = self.x.samples(&mut probe, self.columns, self.step_x)?;
        let ys = self.y.samples(&mut probe, self.rows, self.step_y)?;
        let mut result = Vec::new();
        for (row, &y) in ys.iter().rev().enumerate() {
            for (column, &x) in xs.iter().enumerate() {
                result.push(Tile { column: column as u32, row: row as u32, x, y });
            }
        }
        Ok(result)
    }
    /// Which tile preserves the authored settings, including at a slider end.
    pub fn original(&self, scene: &Scene) -> Result<usize> {
        let tiles = self.tiles(scene)?;
        let mut copy = scene.clone();
        let x = *self.x.field(&mut copy)?;
        let y = *self.y.field(&mut copy)?;
        Ok(tiles.iter().position(|t| t.x == x && t.y == y).unwrap_or(0))
    }
    /// Preflight both fields before changing the live scene. An editor may
    /// have removed a material or terrain while a snapshot was running.
    pub fn apply(&self, scene: &mut Scene, tile: Tile) -> Result<()> {
        self.x.field(scene)?;
        self.y.field(scene)?;
        *self.x.field(scene)? = tile.x;
        *self.y.field(scene)? = tile.y;
        Ok(())
    }
    pub fn render(
        &self,
        scene: &Scene,
        root: &Path,
        mut accept: impl FnMut(Tile, RgbaImage) -> Result<bool>,
    ) -> Result<()> {
        let tiles = self.tiles(scene)?;
        let mut copy = scene.clone();
        let mut renderer =
            Renderer::new(Gpu::headless()?, root, self.size, self.quality, &scene.environment.sky)?;
        let opt =
            Options { quality: self.quality, time: self.time, passage: self.passage, ..Default::default() };
        for tile in tiles {
            self.apply(&mut copy, tile)?;
            renderer.invalidate_shadows();
            renderer.effects.clear();
            for _ in 0..self.samples {
                renderer.render(&copy, &copy.camera, &opt)?;
            }
            if !accept(tile, renderer.capture()?)? {
                break;
            }
        }
        Ok(())
    }
    /// The image is a lossless grid. A sidecar identifies each parameter pair.
    pub fn save(&self, scene: &Scene, root: &Path, output: &Path) -> Result<()> {
        ensure!(output.extension().is_some_and(|s| s.eq_ignore_ascii_case("png")), "Choose a PNG output path");
        let tiles = self.tiles(scene)?;
        let mut sheet = RgbaImage::new(self.columns * self.size[0], self.rows * self.size[1]);
        self.render(scene, root, |tile, pixels| {
            sheet.copy_from(&pixels, tile.column * self.size[0], tile.row * self.size[1])?;
            Ok(true)
        })?;
        #[derive(Serialize)]
        struct Report<'a> {
            study: &'a Study,
            camera: &'a Camera,
            tiles: Vec<Tile>,
        }
        std::fs::create_dir_all(crate::project::root_of(output))?;
        sheet.save(output)?;
        atomic_write(
            &output.with_extension("json"),
            &serde_json::to_vec_pretty(&Report { study: self, camera: &scene.camera, tiles })?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exposure_study_preserves_the_original_tile() -> Result<()> {
        let mut scene = Scene::default();
        let spec = Study {
            x: Axis::ShadowLift,
            y: Axis::HighlightRecovery,
            step_x: 0.4,
            step_y: 0.32,
            ..Default::default()
        };
        assert!(spec.tiles(&scene).is_err());
        scene.post.local_exposure.enabled = true;
        let original = scene.clone();
        let tiles = spec.tiles(&scene)?;
        spec.apply(&mut scene, tiles[spec.original(&original)?])?;
        assert_eq!(scene, original);
        for tile in tiles {
            spec.apply(&mut scene, tile)?;
            assert_eq!(scene.post.local_exposure.shadows, tile.x);
            assert_eq!(scene.post.local_exposure.highlights, tile.y);
            scene.validate()?;
        }
        Ok(())
    }
    #[test]
    fn screen_lighting_studies_only_offer_observable_changes() -> Result<()> {
        let mut s = Scene::default();
        let mut spec =
            Study { x: Axis::Bounce, y: Axis::BounceRadius, step_x: 0.5, step_y: 0.35, ..Study::default() };
        assert!(spec.tiles(&s).is_err());
        s.post.contact_light.enabled = true;
        spec.quality = Quality::Balanced;
        assert!(spec.tiles(&s).is_err());
        spec.quality = Quality::High;
        let values = spec.tiles(&s)?;
        for value in values {
            spec.apply(&mut s, value)?;
            s.validate()?;
        }
        s.post.contact_light.thickness = 0.;
        assert!(s.validate().is_err());
        Ok(())
    }
    #[test]
    fn compares_a_fixed_frame_and_changes_only_the_chosen_pair() -> Result<()> {
        let mut s = Scene::default();
        let spec = Study::default();
        let tiles = spec.tiles(&s)?;
        assert_eq!(tiles.len(), 9);
        assert_eq!(tiles[4].x, s.environment.sun_azimuth);
        assert_eq!(tiles[4].y, s.environment.sun_altitude);
        assert!(tiles[0].y > tiles[4].y && tiles[0].x < tiles[4].x);
        let mut expect = s.clone();
        expect.environment.sun_azimuth = tiles[2].x;
        expect.environment.sun_altitude = tiles[2].y;
        spec.apply(&mut s, tiles[2])?;
        assert_eq!(s, expect);
        let bad = Study { x: Axis::Exposure, y: Axis::GrainSize, ..spec.clone() };
        assert!(bad.apply(&mut s, tiles[0]).is_err());
        assert_eq!(s, expect);
        let edge = Study { x: Axis::Wetness, step_x: 0.12, ..spec };
        let row = edge.tiles(&s)?;
        assert!(row[0].x == 0. && row[1].x > row[0].x && row[2].x > row[1].x);
        assert_eq!(edge.original(&s)?, 3);
        assert_eq!(spec.original(&s)?, 4);
        Ok(())
    }
}
