//! One R16F polar atlas per scene. Lamps share measurements even when
//! instances have different colors, peak output and mounting angles.
use super::*;
use crate::photometry::Profile;
use half::f16;
use std::collections::BTreeSet;
use wgpu::util::DeviceExt;

// Include both poles, and a duplicate C0 row at 360 degrees for bilinear
// filtering across the seam with an ordinary clamping sampler.
const WIDTH: u32 = 257;
const HEIGHT: u32 = 513;
const BYTES: u64 = (WIDTH * HEIGHT * 2) as u64;

#[derive(Default)]
pub(super) struct Webs {
    profiles: BTreeMap<String, (u32, Arc<Profile>)>,
    samples: Option<w::TextureView>,
    beams: Vec<Beam>,
}
impl Webs {
    pub(super) fn sync(&mut self, gpu: &Gpu, root: &Path, scene: &Scene) -> Result<()> {
        let paths: BTreeSet<_> = scene
            .entities
            .iter()
            .filter_map(|e| e.light.as_ref())
            .map(|l| l.profile.as_str())
            .filter(|s| !s.is_empty())
            .collect();
        if self.profiles.keys().map(String::as_str).eq(paths.iter().copied()) {
            return Ok(());
        }
        if paths.is_empty() {
            *self = Self::default();
            return Ok(());
        }
        ensure!(paths.len() <= crate::photometry::MAX_PROFILES, "Too many unique light profiles");
        let mut profiles = BTreeMap::new();
        for (layer, path) in paths.iter().enumerate() {
            let data = if let Some((_, data)) = self.profiles.get(*path) {
                data.clone()
            } else {
                Arc::new(Profile::load(&resolve(root, path)?)?)
            };
            profiles.insert((*path).to_owned(), (layer as u32, data));
        }
        let mut values = vec![f16::ZERO; (WIDTH * HEIGHT) as usize * paths.len()];
        let rows: Vec<_> = profiles.values().map(|(_, p)| p).collect();
        values.par_chunks_mut(WIDTH as usize).enumerate().for_each(|(row, pixels)| {
            let profile = rows[row / HEIGHT as usize];
            let a = (row as u32 % HEIGHT) as f32 * (360. / (HEIGHT - 1) as f32);
            for (i, x) in pixels.iter_mut().enumerate() {
                let v = i as f32 * (180. / (WIDTH - 1) as f32);
                *x = f16::from_f32(profile.candela(v, a) / profile.peak);
            }
        });
        let samples = gpu
            .device
            .create_texture_with_data(
                &gpu.queue,
                &w::TextureDescriptor {
                    label: Some("IES profiles"),
                    size: w::Extent3d {
                        width: WIDTH,
                        height: HEIGHT,
                        depth_or_array_layers: paths.len() as u32,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: w::TextureDimension::D2,
                    format: w::TextureFormat::R16Float,
                    usage: w::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                w::util::TextureDataOrder::LayerMajor,
                bytemuck::cast_slice(&values),
            )
            .create_view(&w::TextureViewDescriptor {
                dimension: Some(w::TextureViewDimension::D2Array),
                ..Default::default()
            });
        self.beams = values.par_chunks_exact((WIDTH * HEIGHT) as usize).map(Beam::new).collect();
        self.samples = Some(samples);
        self.profiles = profiles;
        Ok(())
    }
    pub(super) fn bind(&self, list: &mut DrawList) {
        list.profiles.clone_from(&self.samples);
        list.stats.textures += self.profiles.len() as u64 * BYTES;
    }
    pub(super) fn bounds(&self, layer: f32, tangent: f32) -> [f32; 8] {
        if layer < 0. { [tangent; 8] } else { self.beams[layer as usize].bounds(tangent) }
    }
    pub(super) fn layer(&self, key: &str) -> f32 {
        self.profiles.get(key).map_or(-1., |(i, _)| *i as f32)
    }
}

impl Resources {
    pub fn profile(&self, key: &str) -> Option<&Profile> {
        self.webs.profiles.get(key).map(|(_, p)| p.as_ref())
    }
}

use glam::Vec2;
use std::f32::consts::{FRAC_1_SQRT_2 as D, PI, TAU};

pub(super) const AXES: [Vec2; 8] = [
    Vec2::X,
    Vec2::Y,
    Vec2::NEG_X,
    Vec2::NEG_Y,
    Vec2::new(D, D),
    Vec2::new(-D, D),
    Vec2::new(-D, -D),
    Vec2::new(D, -D),
];

// Project all nonzero texels onto eight directions in the lamp plane.
// Integrate out to each possible spot cutoff once when the profile is
// loaded. Editing the outer angle or rolling a lamp needs no new texture.
struct Beam(Vec<[f32; 8]>);

const D_THETA: f32 = PI / (WIDTH - 1) as f32;
const D_PHI: f32 = TAU / (HEIGHT - 1) as f32;
const EPS: f32 = 0.0015;

impl Beam {
    fn new(values: &[f16]) -> Self {
        let mut rings = vec![[0_f32; 8]; WIDTH.div_ceil(2) as usize];
        for (j, row) in values.as_chunks::<{ WIDTH as usize }>().0.iter().enumerate() {
            let direction = Vec2::from_angle(j as f32 * D_PHI);
            // Both dimensions may read a texel one step away. An angular
            // displacement bounds its projection onto every unit vector,
            // including along C0 where adjacent rows wrap at the seam.
            let extent = AXES.map(|v| (v.dot(direction) + D_PHI + EPS).min(1.));
            for (ring, &value) in rings.iter_mut().zip(row) {
                if value > f16::ZERO {
                    for (out, e) in ring.iter_mut().zip(extent) {
                        *out = out.max(e);
                    }
                }
            }
        }
        let mut support = [0_f32; 8];
        for (i, ring) in rings.iter_mut().enumerate() {
            let tan = (((i + 1) as f32 * D_THETA + EPS).min(PI * 0.5 - 0.001)).tan();
            for (s, e) in support.iter_mut().zip(*ring) {
                *s = s.max(e * tan);
            }
            *ring = support;
        }
        Self(rings)
    }
    fn bounds(&self, tangent: f32) -> [f32; 8] {
        let i = ((tangent.atan() + EPS) / D_THETA).ceil() as usize;
        self.0[i.min(self.0.len() - 1)].map(|s| s.min(tangent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bilinear_neighbors_fit_clipped_beam_including_polar_and_azimuth_seams() {
        let mut values = vec![f16::ZERO; (WIDTH * HEIGHT) as usize];
        let active = [(0, 0), (8, 512), (31, 324), (86, 0), (53, 51), (96, 216), (124, 193)];
        for (i, j) in active {
            values[(j * WIDTH + i) as usize] = f16::from_bits(1);
        }
        let beam = Beam::new(&values);
        assert!(beam.bounds(1.)[1] < 0.6);
        for (i, j) in active {
            for v in -4..=4 {
                let theta = ((i as f32 + 0.25 * v as f32) * D_THETA).max(0.);
                let limits = beam.bounds(theta.tan());
                for h in -4..=4 {
                    let ray = Vec2::from_angle((j as f32 + 0.25 * h as f32) * D_PHI) * theta.tan();
                    for (axis, limit) in AXES.into_iter().zip(limits) {
                        assert!(axis.dot(ray) <= limit + 1e-5);
                    }
                }
            }
        }
    }
}
