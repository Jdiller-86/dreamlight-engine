//! Estimate a physical displacement amplitude from paired scan channels.
//! A least-squares fit is an initial calibration. Artists retain the result
//! as ordinary scene data and can override individual layers.
use crate::{
    assets::Maps,
    scene::{Terrain, resolve},
};
use anyhow::{Context, Result, ensure};
use glam::{Vec2, Vec3};
use image::{GrayImage, RgbImage};
use std::path::Path;

#[derive(Clone, Copy, Debug)]
pub struct Calibration {
    pub neutral: f32,
    /// Estimated metres from black to white of the height channel.
    pub amplitude: f32,
    pub agreement: f32,
}

/// Coarsen to a common grid before fitting, so JPEG noise and texel phase
/// errors do not dominate the first derivative.
fn fit(heights: &GrayImage, normals: &RgbImage, tile: f32) -> Result<Calibration> {
    let (width, height) = heights.dimensions();
    ensure!(
        (width, height) == normals.dimensions() && width >= 16 && height >= 16,
        "Expected aligned normal and height scans of at least 16 pixels"
    );
    let block = (width.min(height) / 512).max(1);
    let (w, h) = ((width / block) as usize, (height / block) as usize);
    let mut bins = [0u32; 256];
    let mut q = vec![(0., Vec3::ZERO); w * h];
    for y in 0..h {
        for x in 0..w {
            let mut z = 0.;
            let mut n = Vec3::ZERO;
            for v in y as u32 * block..(y as u32 + 1) * block {
                for u in x as u32 * block..(x as u32 + 1) * block {
                    let value = heights.get_pixel(u, v).0[0];
                    bins[value as usize] += 1;
                    z += value as f32;
                    n += Vec3::from_array(normals.get_pixel(u, v).0.map(|v| v as f32 - 127.5));
                }
            }
            q[y * w + x] = (z / (255. * (block * block) as f32), n.normalize_or_zero());
        }
    }
    let mut sum = 0;
    let median = (w * h) as u32 * block * block / 2;
    let neutral = bins
        .into_iter()
        .position(|n| {
            sum += n;
            sum >= median
        })
        .unwrap_or(128) as f32
        / 255.;
    // For a height field the horizontal slope is -Nxy / Nz. OpenGL's
    // texture Y axis points up, while rows in the image run down.
    let metric = Vec2::new(width as f32, height as f32) / (2. * tile * block as f32);
    let (mut cross, mut power, mut target) = (0f64, 0f64, 0f64);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            let n = q[i].1;
            if n.z < 0.38 {
                continue;
            }
            let slope = Vec2::new(-n.x, n.y) / n.z;
            let g = Vec2::new(q[i + 1].0 - q[i - 1].0, q[i + w].0 - q[i - w].0) * metric;
            cross += slope.dot(g) as f64;
            power += g.length_squared() as f64;
            target += slope.length_squared() as f64;
        }
    }
    let agreement = (cross / (power * target).sqrt()) as f32;
    ensure!(agreement > 0.2, "Height and OpenGL normals do not describe a common slope");
    let amplitude = (cross / power) as f32;
    ensure!(amplitude.is_finite() && amplitude > 0., "Invalid displacement range");
    Ok(Calibration { amplitude, neutral, agreement })
}

pub fn measure(root: &Path, key: &str, tile: f32) -> Result<Option<Calibration>> {
    let maps = Maps::from_path(root, key)?;
    if maps.height.is_empty() || maps.normal.is_empty() {
        return Ok(None);
    }
    let h = image::open(resolve(root, &maps.height)?)?.into_luma8();
    let n = image::open(resolve(root, &maps.normal)?)?.into_rgb8();
    fit(&h, &n, tile).with_context(|| format!("Calibrating {key}")).map(Some)
}

pub fn calibrate(root: &Path, terrain: &mut Terrain) -> Result<usize> {
    let mut scans = [None; 4];
    // Limit peak decoded memory to a single pair, even for 8K assets.
    for (i, key) in terrain.layers.iter().enumerate() {
        if !key.is_empty() {
            scans[i] = measure(root, key, terrain.tile_size[i])?;
        }
    }
    let n = scans.iter().flatten().count();
    ensure!(n > 0, "No layers with both normal and height maps");
    let full = scans.iter().flatten().map(|s| s.amplitude).fold(0., f32::max).clamp(0.001, 0.2);
    terrain.relief = full;
    for (i, s) in scans.into_iter().enumerate() {
        terrain.detail.neutral[i] = s.map_or(0.5, |s| s.neutral);
        terrain.detail.height[i] = s.map_or(0., |s| (s.amplitude / full).min(4.));
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    #[test]
    fn fits_scan_and_scales_with_tile() {
        let height = GrayImage::from_fn(128, 128, |x, y| {
            let p = TAU / 128.;
            let z = 0.46 + 0.2 * (p * x as f32).sin() + 0.16 * (p * y as f32).sin();
            image::Luma([(z * 255.).round() as u8])
        });
        let normal = RgbImage::from_fn(128, 128, |x, y| {
            let p = TAU / 128.;
            let n = Vec3::new(
                -0.2 * TAU * (x as f32 * p).cos() * 0.09,
                0.16 * TAU * (y as f32 * p).cos() * 0.09,
                1.,
            )
            .normalize();
            image::Rgb(n.to_array().map(|n| ((n + 1.) * 127.5).round() as u8))
        });
        let a = fit(&height, &normal, 1.).unwrap();
        assert!((a.neutral - 0.46).abs() < 0.01);
        assert!((a.amplitude - 0.09).abs() < 0.007 && a.agreement > 0.91);
        assert!((fit(&height, &normal, 2.).unwrap().amplitude - a.amplitude * 2.).abs() < 0.0001);
        assert!(fit(&GrayImage::new(128, 128), &normal, 2.).is_err());
    }
}
