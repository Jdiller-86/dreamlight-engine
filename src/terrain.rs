//! Deterministic terrain and ecological placement. All systems query the same triangle surface.
pub mod calibration;
mod crust;
mod drainage;
pub(crate) mod drops;
pub mod erosion;
pub mod footprint;
pub mod pressure;
pub mod retention;
pub mod surface;
use crate::scene::*;
use anyhow::Result;
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles, Vec4, Vec4Swizzles};
use rayon::prelude::*;
use std::{collections::HashMap, path::Path};

pub fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}
pub struct Rng(pub u32);
impl Rng {
    pub fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e3779b9);
        (hash(self.0) >> 8) as f32 / 16777216.
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }
    pub fn circle(&mut self) -> Vec2 {
        let (s, c) = self.range(0., std::f32::consts::TAU).sin_cos();
        Vec2::new(s, c)
    }
    pub fn sphere(&mut self) -> Vec3 {
        let y = self.range(-1., 1.);
        let xy = self.circle() * (1. - y * y).sqrt();
        Vec3::new(xy.x, y, xy.y)
    }
}
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn noise(p: Vec2, seed: u32) -> f32 {
    let i = p.floor().as_ivec2().as_uvec2();
    let t = p - p.floor();
    let f = t * t * (3. - 2. * t);
    let v = |x: u32, y: u32| {
        let h =
            i.x.wrapping_add(x).wrapping_mul(0x45d9f3b) ^ i.y.wrapping_add(y).wrapping_mul(0xcc9e2d51) ^ seed;
        hash(h) as f32 / u32::MAX as f32
    };
    let a = v(0, 0) * (1. - f.x) + v(1, 0) * f.x;
    let b = v(0, 1) * (1. - f.x) + v(1, 1) * f.x;
    a * (1. - f.y) + b * f.y
}
fn fractal(mut p: Vec2, seed: u32, octaves: u32) -> f32 {
    let mut sum = 0.;
    let mut weight = 0.54;
    for i in 0..octaves {
        sum += (noise(p, seed.wrapping_add(i)) * 2. - 1.) * weight;
        weight *= 0.50;
        p = Vec2::new(p.x * 1.71 - p.y * 1.14, p.y * 1.71 + p.x * 1.14);
    }
    sum
}
pub fn river(z: f32) -> f32 {
    1.3 + 2.65 * (z * 0.144 + 0.45).sin() + 0.82 * (z * 0.32 - 0.3).cos()
}
pub fn trail(z: f32) -> f32 {
    river(z) - 4.65 - 0.82 * (z * 0.19 - 1.4).sin()
}
pub fn ridge_trail(z: f32) -> f32 {
    0.8 + 2.22 * (z * 0.163 + 0.21).sin() + 0.53 * (z * 0.32 - 0.2).sin() - 0.032 * z
}
pub fn path_distance(t: &Terrain, p: Vec2) -> f32 {
    let p = p * t.frequency;
    match t.shape {
        Landform::Ravine => (p.x - trail(p.y)).abs(),
        Landform::Ridge => (p.x - ridge_trail(p.y)).abs(),
        Landform::Spur => spur_distance(p),
        _ => f32::INFINITY,
    }
}
// A forested spur has a finite walking shelf. Past its ends the soil
// masks must round off with it instead of drawing a trail to the horizon.
fn spur_distance(p: Vec2) -> f32 {
    let z = p.y.clamp(-21.5, 5.8);
    p.distance(Vec2::new(ridge_trail(z), z))
}

// Long, offset ribs of rock exposed through an older, folded hillside.
// Keep the crown of the spur intact for the trail. In the catchments,
// larger drainage features replace the repeated, metre-sized hummocks.
fn spur(t: &Terrain, p: Vec2, shelf: f32, undulations: f32) -> f32 {
    let shoulder = p.distance(p.clamp(Vec2::new(-7., -22.), Vec2::new(10., 3.)));
    let outer = smooth(0.75, 16., shoulder);
    if outer == 0. {
        return shelf + undulations;
    }
    let seed = t.seed ^ 0x39bd;
    let warp = fractal(p * 0.032, seed, 3);
    let along = p.x * 0.93 + p.y * 0.37;
    let across = p.y * 0.93 - p.x * 0.37;
    let axis = Vec2::new(along + 4.2 * warp, across);
    let fold = fractal(axis * Vec2::new(0.057, 0.023), seed ^ 759, 4);
    let band = fractal(axis * Vec2::new(0.193, 0.052), seed ^ 45, 3);
    let ledges = 0.48 * smooth(-0.12, 0.42, band) + 0.17 * band;
    let bank = smooth(4.5, 21., p.y + 3.1 * warp);
    let rim = (p.x.powi(4) + p.y.powi(4)).sqrt().sqrt() + 7. * warp;
    let rise = smooth(24., 68., rim);
    let fold_height = (0.12 + rise * 0.27) * fold;
    let divide = rise * (0.77 + 0.22 * warp) + 0.24 * bank;
    let hill = t.amplitude * (divide + fold_height) + rise * (p.x * 0.145 + p.y.max(0.) * 0.053);
    let debris = fractal(p * 0.66, seed ^ 743, 3) * 0.22;
    shelf + undulations * (1. - outer) + (hill + ledges + debris) * outer
}
fn generated_height(t: &Terrain, p: Vec2) -> f32 {
    let p = p * t.frequency;
    let a = t.amplitude;
    let h = match t.shape {
        Landform::Flat => 0.,
        Landform::Hills => fractal(p * 0.035, t.seed, 6) * a,
        Landform::Mountains => {
            let ridges = 1. - fractal(p * 0.018, t.seed, 7).abs();
            let island = smooth(0., t.size * 0.4, p.length());
            a * (ridges * ridges * island + 0.16 * fractal(p * 0.033, t.seed, 4))
        }
        Landform::Ridge | Landform::Spur => {
            // A traversable shelf runs along a ridge with a steep trough on its eastern side.
            let d = -p.y;
            let across = p.x - ridge_trail(p.y);
            let path = if t.shape == Landform::Spur { spur_distance(p) } else { across.abs() };
            let edge = smooth(0.65, 2.1, path);
            let bed = 0.145 * d.clamp(-12., 18.) + 0.046 * d.min(24.) - 0.108 * p.x;
            let shelf = 0.18 * edge - 0.18 * (1. - smooth(0., 1.4, path));
            let bank = 0.83 * smooth(0.4, 5., -across) + 1.33 * smooth(1.9, 11., -across);
            let cut = 3.85 * smooth(2., 13., across) + 4.05 * smooth(18., 40., d);
            let ridge = smooth(20., 75., p.length());
            let hills = (fractal(p * 0.042, t.seed, 6) + 0.36) * a * ridge;
            let rock = fractal(p * 0.208, t.seed ^ 713, 5) * (0.3 + edge * 1.3);
            let grit = fractal(p * 1.1, t.seed.wrapping_add(19), 4) * (0.105 + edge * 0.18);
            let roots =
                0.12 * (0.5 + 0.5 * (p.y * 3.07 - p.x * 1.4 + 4. * noise(p * 0.71, t.seed)).sin()).powi(4);
            let base = bed + shelf + bank - cut;
            if t.shape == Landform::Spur {
                spur(t, p, base, hills + rock + grit + roots)
            } else {
                base + hills + rock + grit + roots
            }
        }
        Landform::Ravine => {
            let side = (p.x - river(p.y)).abs();
            let road = 1. - smooth(0.6, 1.5, (p.x - trail(p.y)).abs());
            let rock = fractal(p * 0.13, t.seed, 5);
            let bank = smooth(0.3, 3.9, side + rock * 0.65);
            let hills = fractal(p * 0.035, t.seed, 6);
            let rise = smooth(4., 35., side + 3. * hills) + smooth(30., 63., -p.y);
            let bed = -0.88 + 1.76 * bank;
            let relief = (0.64 + hills * 0.92).max(0.1) * rise * a;
            bed + relief + rock * (0.7 - 0.53 * road) + fractal(p * 1.16, t.seed, 3) * 0.07 - 0.14 * road
        }
    };
    h + t.base
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub height: f32,
    pub weights: Vec4,
    pub excluded: f32,
    pub tint: Vec3,
    pub wetness: f32,
    /// Net sediment gain (positive) or scour (negative) in metres.
    pub sediment: f32,
}
impl Sample {
    // Negative values are reserved for lit mode. The same field carries
    // a nonnegative artist mask during the density overlay.
    pub(crate) fn display_data(self, preview: Option<f32>) -> f32 {
        preview.unwrap_or_else(|| -1. + (self.sediment * 20.).clamp(-0.998, 0.998))
    }
}
/// A single restart point before the active layer. Do not retain a copy
/// per layer, especially on terrains that carry many erosion masks.
pub(super) struct Checkpoint {
    pub count: usize,
    pub cells: Vec<Sample>,
    pub water: Option<std::sync::Arc<retention::Water>>,
}
#[derive(Clone)]
pub struct Field {
    pub spec: Terrain,
    pub cells: Vec<Sample>,
    pub stride: usize,
    pub step: f32,
    pub masks: Vec<crate::ecology::Mask>,
    pub water: Option<std::sync::Arc<retention::Water>>,
    pub anchors: Vec<crate::ecology::Stamp>,
    pub(crate) footprints: footprint::Library,
    pub(super) bare: Vec<Sample>,
    pub(super) checkpoint: Option<std::sync::Arc<Checkpoint>>,
    pub(super) projection: Option<std::sync::Arc<footprint::Projection>>,
    pub(crate) images: HashMap<String, std::sync::Arc<Vec<f32>>>,
}
impl Field {
    pub fn load(t: &Terrain, root: &Path) -> Result<Self> {
        Self::build(t, root, Vec::new())
    }
    pub fn build(t: &Terrain, root: &Path, anchors: Vec<crate::ecology::Stamp>) -> Result<Self> {
        let footprints = footprint::Library::default().resolve(root, &anchors, |_| None)?;
        Self::build_resolved(t, root, anchors, footprints)
    }
    pub(crate) fn build_resolved(
        t: &Terrain,
        root: &Path,
        anchors: Vec<crate::ecology::Stamp>,
        footprints: footprint::Library,
    ) -> Result<Self> {
        crate::ecology::validate(t)?;
        let n = t.resolution as usize;
        let stride = n + 1;
        let step = t.size / n as f32;
        let image = if t.heightmap.is_empty() {
            None
        } else {
            let data = image::open(resolve(root, &t.heightmap)?)?.to_luma16();
            Some(image::imageops::resize(
                &data,
                stride as u32,
                stride as u32,
                image::imageops::FilterType::Triangle,
            ))
        };
        let mut cells = vec![Sample::default(); stride * stride];
        cells.par_iter_mut().enumerate().for_each(|(i, v)| {
            let x = i % stride;
            let z = i / stride;
            let p = Vec2::new(x as f32, z as f32) * step - Vec2::splat(t.size * 0.5);
            v.tint = Vec3::ONE;
            v.height = if let Some(ref data) = image {
                t.base + t.amplitude * data.get_pixel(x as u32, z as u32)[0] as f32 / 65535.
            } else {
                generated_height(t, p)
            };
        });
        let images = crate::canopy::read_maps(t, root)?;
        let mut f = Self {
            spec: t.clone(),
            cells,
            stride,
            step,
            anchors,
            footprints,
            masks: vec![],
            water: None,
            bare: vec![],
            checkpoint: None,
            projection: None,
            images,
        };
        f.spec.strokes.clear();
        f.relayer(0, n, 0, n);
        for s in &t.strokes {
            f.apply(s);
        }
        if !t.biomes.is_empty() {
            f.bare = f.cells.clone();
        }
        f.compose(None);
        Ok(f)
    }
    pub fn contains(&self, p: Vec2) -> bool {
        p.abs().max_element() <= self.spec.size * 0.5
    }
    pub fn point(&self, x: usize, z: usize) -> Vec3 {
        let origin = self.spec.size * 0.5;
        Vec3::new(
            x as f32 * self.step - origin,
            self.cells[z * self.stride + x].height,
            z as f32 * self.step - origin,
        )
    }
    pub fn normal_at(&self, x: usize, z: usize) -> Vec3 {
        let end = self.stride - 1;
        let dx = self.point((x + 1).min(end), z) - self.point(x.saturating_sub(1), z);
        let dz = self.point(x, (z + 1).min(end)) - self.point(x, z.saturating_sub(1));
        dz.cross(dx).normalize_or_zero()
    }
    pub(crate) fn coord(&self, p: Vec2) -> Vec2 {
        (p + Vec2::splat(self.spec.size * 0.5)) / self.step
    }
    pub(crate) fn triangle(&self, p: Vec2) -> (usize, usize, usize, f32, f32) {
        let uv = self.coord(p).clamp(Vec2::ZERO, Vec2::splat((self.stride - 1) as f32));
        let x = (uv.x as usize).min(self.stride - 2);
        let z = (uv.y as usize).min(self.stride - 2);
        let i = z * self.stride + x;
        let f = uv - Vec2::new(x as f32, z as f32);
        if f.x + f.y <= 1. {
            (i, i + 1, i + self.stride, f.x, f.y)
        } else {
            (i + self.stride + 1, i + self.stride, i + 1, 1. - f.x, 1. - f.y)
        }
    }
    pub fn sample(&self, p: Vec2) -> Sample {
        let (a, b, c, fx, fz) = self.triangle(p);
        let (a, b, c) = (self.cells[a], self.cells[b], self.cells[c]);
        let w = 1. - fx - fz;
        Sample {
            height: a.height * w + b.height * fx + c.height * fz,
            weights: a.weights * w + b.weights * fx + c.weights * fz,
            excluded: a.excluded * w + b.excluded * fx + c.excluded * fz,
            tint: a.tint * w + b.tint * fx + c.tint * fz,
            wetness: a.wetness * w + b.wetness * fx + c.wetness * fz,
            sediment: a.sediment * w + b.sediment * fx + c.sediment * fz,
        }
    }
    pub fn height(&self, p: Vec2) -> f32 {
        self.sample(p).height
    }
    pub fn normal(&self, p: Vec2) -> Vec3 {
        let e = self.step * 0.65;
        Vec3::new(
            self.height(p - Vec2::X * e) - self.height(p + Vec2::X * e),
            2. * e,
            self.height(p - Vec2::Y * e) - self.height(p + Vec2::Y * e),
        )
        .normalize()
    }
    fn natural_layers(&self, x: usize, z: usize) -> Vec4 {
        let t = &self.spec;
        let p = self.point(x, z);
        let h = p.y - t.base;
        let slope = 1. - self.normal_at(x, z).y;
        let variation = noise(p.xz() * 0.68, t.seed) * 0.5 + noise(p.xz() * 0.18, t.seed) * 0.5;
        let stone = smooth(0.085, 0.38, slope + variation * 0.084);
        if matches!(t.shape, Landform::Ridge | Landform::Spur) {
            let path = 1. - smooth(0.46, 1.64, path_distance(t, p.xz()) + variation * 0.75 - 0.23);
            let moss = smooth(0.32, 0.68, variation + 0.12 * noise(p.xz() * 4., t.seed));
            return Vec4::X.lerp(Vec4::Z, moss * 0.94).lerp(Vec4::Y, path).lerp(Vec4::W, stone);
        }
        let path = if t.shape == Landform::Ravine {
            1. - smooth(0.46, 1.32, (p.x - trail(p.z)).abs() + variation * 0.42 - 0.14)
        } else {
            0.
        };
        let mud = (smooth(0.44, 0.80, variation) * 0.50).max(path);
        let shore =
            if t.shape == Landform::Ravine { 1. - smooth(0.10, 0.56, h + variation * 0.28 - 0.16) } else { 0. };
        Vec4::X.lerp(Vec4::Y, mud).lerp(Vec4::Z, shore).lerp(Vec4::W, stone)
    }
    fn relayer(&mut self, x0: usize, x1: usize, z0: usize, z1: usize) {
        for z in z0..=z1 {
            for x in x0..=x1 {
                self.cells[z * self.stride + x].weights = self.natural_layers(x, z);
            }
        }
    }
    pub fn apply(&mut self, s: &Stroke) {
        self.checkpoint = None;
        self.projection = None;
        if self.bare.is_empty() {
            self.stroke(s);
            return;
        }
        self.cells.clone_from(&self.bare);
        self.stroke(s);
        self.bare.clone_from(&self.cells);
        self.masks.clear();
        self.water = None;
        self.compose(None);
    }
    pub(crate) fn recompose(
        &mut self,
        t: &Terrain,
        anchors: Vec<crate::ecology::Stamp>,
        footprints: footprint::Library,
    ) -> bool {
        if self.anchors == anchors && self.repaint_last(t) {
            return false;
        }
        // A group may back several layers. Moving an actor invalidates the
        // first dependent layer, even when the actor's pivot hasn't moved.
        let same = |b: &Biome| {
            if !b.enabled || b.domain != Domain::Anchors {
                return true;
            }
            let uses = |s: &&crate::ecology::Stamp| s.source == b.anchor;
            let a = self.anchors.iter().filter(uses);
            let z = anchors.iter().filter(uses);
            if b.footprint.shape == AnchorShape::Pivot {
                a.map(|s| (s.center, s.scale)).eq(z.map(|s| (s.center, s.scale)))
            } else {
                a.eq(z)
            }
        };
        let prefix = if t.strokes == self.spec.strokes {
            self.spec.biomes.iter().zip(&t.biomes).take_while(|(a, b)| a == b && same(a)).count()
        } else {
            0
        };
        // A stored projection depends on all the layers that fed its height field.
        if self.checkpoint.as_ref().is_none_or(|c| c.count != prefix) {
            self.projection = None;
        }
        self.footprints = footprints;
        self.anchors = anchors;
        // Appending a layer can start from the current composite. Otherwise
        // resume at the latest valid checkpoint, or the painted base.
        if prefix > 0 && prefix == self.masks.len() {
            // Existing masks and water remain valid.
        } else if let Some(c) = self.checkpoint.as_ref().filter(|c| c.count <= prefix) {
            self.cells.clone_from(&c.cells);
            self.water = c.water.clone();
            self.masks.truncate(c.count);
        } else {
            self.checkpoint = None;
            self.masks.clear();
            self.water = None;
            if !self.bare.is_empty() {
                self.cells.clone_from(&self.bare);
            }
            let painted = t.strokes.len() > self.spec.strokes.len();
            for s in &t.strokes[self.spec.strokes.len()..] {
                self.stroke(s);
            }
            if t.biomes.is_empty() {
                self.bare.clear();
            } else if self.bare.is_empty() || painted {
                self.bare.clone_from(&self.cells);
            }
        }
        self.spec = t.clone();
        self.compose(Some(prefix));
        true
    }
    fn stroke(&mut self, s: &Stroke) {
        let extent = self.stride - 1;
        let low = self.coord(s.center - Vec2::splat(s.radius)).floor().as_uvec2();
        let high = self.coord(s.center + Vec2::splat(s.radius)).ceil().as_uvec2();
        let (x0, z0, x1, z1) =
            (low.x as usize, low.y as usize, (high.x as usize).min(extent), (high.y as usize).min(extent));
        let mut changes = Vec::new();
        for z in z0..=z1 {
            for x in x0..=x1 {
                let i = z * self.stride + x;
                let p = self.point(x, z).xz();
                let weight =
                    1. - smooth(s.hardness.clamp(0., 0.999), 1., p.distance(s.center) / s.radius.max(0.001));
                if weight <= 0. {
                    continue;
                }
                let strength = weight * s.amount;
                let blend = strength.clamp(0., 1.);
                let mut v = self.cells[i];
                match s.tool {
                    Brush::Raise => v.height += strength,
                    Brush::Lower => v.height -= strength,
                    Brush::Flatten => v.height += (s.height - v.height) * blend,
                    Brush::Smooth => {
                        let mut mean = 0.;
                        let mut count = 0.;
                        for j in z.saturating_sub(1)..=(z + 1).min(extent) {
                            for k in x.saturating_sub(1)..=(x + 1).min(extent) {
                                mean += self.cells[j * self.stride + k].height;
                                count += 1.;
                            }
                        }
                        v.height += (mean / count - v.height) * blend;
                    }
                    Brush::Paint => {
                        let mut to = Vec4::ZERO;
                        to[s.layer.min(3) as usize] = 1.;
                        v.weights = v.weights.lerp(to, blend);
                    }
                    Brush::Erase => v.weights = v.weights.lerp(self.natural_layers(x, z), blend),
                    Brush::Exclude => v.excluded += (1. - v.excluded) * blend,
                    Brush::Restore => v.excluded *= 1. - blend,
                }
                changes.push((i, v));
            }
        }
        for (i, v) in changes {
            self.cells[i] = v;
        }
        self.spec.strokes.push(s.clone());
    }
    pub fn raycast(&self, origin: Vec3, direction: Vec3, limit: f32) -> Option<Vec3> {
        let mut d = 0.;
        let step = (self.step * 0.5).clamp(0.055, 1.5);
        while d < limit {
            let p = origin + direction * d;
            if self.contains(p.xz()) && self.height(p.xz()) >= p.y {
                let (mut lo, mut hi) = (d - step, d);
                for _ in 0..12 {
                    let m = (lo + hi) * 0.5;
                    let p = origin + direction * m;
                    if self.height(p.xz()) < p.y {
                        lo = m;
                    } else {
                        hi = m;
                    }
                }
                return Some(origin + direction * hi);
            }
            d += step;
        }
        None
    }
    pub fn export_heightmap(&self, path: &Path) -> Result<(f32, f32)> {
        let low = self.cells.iter().map(|c| c.height).fold(f32::INFINITY, f32::min);
        let high = self.cells.iter().map(|c| c.height).fold(f32::NEG_INFINITY, f32::max);
        let range = (high - low).max(0.0001);
        let img = image::ImageBuffer::from_fn(self.stride as u32, self.stride as u32, |x, y| {
            let h = self.cells[y as usize * self.stride + x as usize].height;
            image::Luma([((h - low) / range * 65535.).round() as u16])
        });
        img.save(path)?;
        Ok((low, range))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub site: Site,
    pub model: Mat4,
    pub tint: Vec3,
    pub variant: u32,
}
// A mask can be derived from an earlier footprint. Follow the input
// chain back to the group, then use the closest source in world metres.
fn mask_direction(rule: &Scatter, field: Option<&Field>, p: Vec2) -> Vec2 {
    let Some(f) = field else { return Vec2::ZERO };
    if rule.bearing.direction == Heading::MaskEdge {
        let d = rule.bearing.span;
        let at = |q: Vec2| f.coverage(rule.biome, q);
        let v = Vec2::new(at(p - Vec2::X * d) - at(p + Vec2::X * d), at(p - Vec2::Y * d) - at(p + Vec2::Y * d));
        if v.length_squared() > 1e-10 {
            return if rule.invert { -v } else { v };
        }
    }
    let mut id = rule.biome;
    for _ in 0..f.spec.biomes.len() {
        let Some(b) = f.spec.biomes.iter().find(|b| b.id == id) else { break };
        if b.domain == Domain::Anchors {
            return f
                .anchors
                .iter()
                .filter(|s| s.source == b.anchor)
                .filter(|s| b.footprint.shape == AnchorShape::Pivot || s.mesh.is_some())
                .map(|s| p - s.center)
                .min_by(|u, v| u.length_squared().total_cmp(&v.length_squared()))
                .unwrap_or_default();
        }
        if b.input == 0 {
            break;
        }
        id = b.input;
    }
    Vec2::ZERO
}
// Composite only the layers that clear this population. Re-evaluate the
// three vertex values before interpolation. A fully cleared area cannot
// be recovered by dividing the combined coverage by (1 - mask).
struct Clearings<'a> {
    field: &'a Field,
    layers: Vec<(f32, &'a [f32])>,
}
impl<'a> Clearings<'a> {
    fn for_rule(field: Option<&'a Field>, rule: &Scatter) -> Option<Self> {
        let f = field?;
        if rule.keep_in.is_empty() || f.bare.len() != f.cells.len() {
            return None;
        }
        let layers = f
            .spec
            .biomes
            .iter()
            .zip(&f.masks)
            .filter(|(b, _)| b.enabled && b.clear > 0. && !rule.keep_in.contains(&b.id))
            .map(|(b, m)| (b.clear, m.data.as_slice()))
            .collect();
        Some(Self { field: f, layers })
    }
    fn at(&self, p: Vec2) -> f32 {
        let (a, b, c, x, z) = self.field.triangle(p);
        let vertex = |i: usize| {
            let mut value = self.field.bare[i].excluded;
            for (strength, mask) in &self.layers {
                value += (1. - value) * (strength * mask[i]).clamp(0., 1.);
            }
            value
        };
        vertex(a) * (1. - x - z) + vertex(b) * x + vertex(c) * z
    }
}
pub fn scatter(s: &Scatter, model: Mat4, field: Option<&Field>) -> Vec<Placement> {
    if s.on_mesh.is_some() {
        // A missing host must never spill its population onto the ground.
        return Vec::new();
    }
    let clearings = Clearings::for_rule(field, s);
    let mut out = Vec::with_capacity(s.count.min(65536) as usize);
    let mut grid = HashMap::<(i32, i32), Vec<Vec2>>::new();
    let cell = s.spacing.max(0.05);
    let max_r = s.radius.max(s.inner);
    let min_r = s.inner.min(s.radius);
    let cos = s.slope.to_radians().cos();
    let excluded = if s.excluded.is_empty() {
        None
    } else {
        Some(s.excluded.iter().copied().collect::<std::collections::HashSet<Site>>())
    };
    let mut accepted = 0;
    // A positive density switches to stable, jittered world cells. Hash the
    // signed cell itself so resizing the footprint never moves a nearby tuft.
    let cells = s.density > 0.;
    let density_root = s.density.max(0.000001).sqrt();
    let half = (max_r * density_root).ceil().min(593.) as i32;
    let side = (half * 2) as u32;
    let candidates = if cells { side * side } else { s.count.saturating_mul(10) };
    for candidate in 0..candidates {
        if !cells && accepted >= s.count {
            break;
        }
        let key = if cells {
            let x = (candidate % side) as i32 - half;
            let z = (candidate / side) as i32 - half;
            hash(x as u32).wrapping_mul(0x62b82175) ^ hash((z as u32) ^ 0xa813b417)
        } else {
            candidate.wrapping_mul(0x71c78153)
        };
        let mut rng = Rng(hash(s.seed ^ key));
        let mut masked = false;
        let mut suitability = 1.;
        let mut ground = Vec3::ONE;
        let offset = if cells {
            let v = Vec2::new((candidate % side) as f32 + rng.unit(), (candidate / side) as f32 + rng.unit());
            let q = (v - Vec2::splat(half as f32)) / density_root;
            if q.length_squared() > max_r * max_r || q.length_squared() < min_r * min_r {
                continue;
            }
            q
        } else {
            let d = rng.range(min_r * min_r, max_r * max_r).sqrt();
            rng.circle() * d
        };
        let mut p = model.transform_point3(Vec3::new(offset.x, 0., offset.y));
        let xy = p.xz();
        let mut n = Vec3::Y;
        if let Some(f) = field {
            if !f.contains(xy) {
                continue;
            }
            let sample = f.sample(xy);
            if sample.height < s.elevation.x || sample.height > s.elevation.y {
                continue;
            }
            masked = clearings.as_ref().map_or(sample.excluded, |c| c.at(xy)) > rng.unit();
            if s.biome != 0 {
                if f.mask(s.biome).is_none() {
                    return Vec::new();
                }
                let m = f.coverage(s.biome, xy);
                suitability = if s.invert { 1. - m } else { m };
                let coverage = (suitability * s.influence).clamp(0., 1.);
                masked |= Rng(key ^ s.seed ^ 0xd148c9a1).unit() >= coverage;
            }
            // A masked density cell consumes neither a count quota nor
            // spacing when there is no exclusion radius. Skip the normal,
            // trail and clump queries. Each cell has its own random stream.
            if masked && cells && s.spacing == 0. {
                continue;
            }
            ground = ground.lerp(sample.tint, s.ground_tint);
            if path_distance(&f.spec, xy) < s.avoid_path {
                continue;
            }
            p.y += sample.height;
            n = f.normal(xy);
            if n.y < cos {
                continue;
            }
        }
        if s.clumping > 0. && noise(xy * 0.27, s.seed) < s.clumping * (0.5 + rng.unit() * 0.45) {
            continue;
        }
        if s.spacing > 0. {
            let k = (xy / cell).floor().as_ivec2();
            let mut close = false;
            for x in -1..=1 {
                for z in -1..=1 {
                    if let Some(set) = grid.get(&(k.x + x, k.y + z)) {
                        close |= set.iter().any(|q| xy.distance_squared(*q) < cell * cell);
                    }
                }
            }
            if close {
                continue;
            }
            grid.entry((k.x, k.y)).or_default().push(xy);
        }
        accepted += 1;
        if masked || (field.is_none() && s.biome != 0) {
            continue;
        }
        // Omit after reserving the candidate and its spacing. Otherwise a
        // removal would regenerate an unrelated replacement in another cell.
        let site = Site {
            seed: s.seed,
            support: None,
            key: if cells {
                let x = ((candidate % side) as i32 - half + 1024) as u32;
                let z = ((candidate / side) as i32 - half + 1024) as u32;
                0x80000000 | (x << 11) | z
            } else {
                candidate
            },
        };
        if excluded.as_ref().is_some_and(|omit| omit.contains(&site)) {
            continue;
        }
        p.y += s.offset;
        let axis = Vec3::Y.lerp(n, s.align).normalize_or_zero();
        // Consume the same random draw for every heading mode. Turning
        // existing plants must not change their variety, size, or tint.
        let turn = rng.unit();
        let bearing = &s.bearing;
        let yaw = if bearing.direction == Heading::Random {
            turn * std::f32::consts::TAU
        } else {
            let down = match bearing.direction {
                Heading::Contour | Heading::Downhill => field.map_or(Vec2::ZERO, |f| {
                    let e = bearing.span;
                    Vec2::new(
                        f.height(xy - Vec2::X * e) - f.height(xy + Vec2::X * e),
                        f.height(xy - Vec2::Y * e) - f.height(xy + Vec2::Y * e),
                    )
                }),
                Heading::Radial => xy - model.w_axis.xz(),
                Heading::Anchor | Heading::MaskEdge => mask_direction(s, field, xy),
                _ => Vec2::X,
            };
            // The local growth axis is +X. A contour runs perpendicular
            // to the downslope projection in the XZ plane.
            let v = if down.length_squared() < 1.0e-10 { Vec2::X } else { down };
            let angle = if bearing.direction == Heading::Contour { std::f32::consts::FRAC_PI_2 } else { 0. };
            (-v.y).atan2(v.x) + angle + (bearing.yaw + (turn * 2. - 1.) * bearing.spread).to_radians()
        };
        let q = Quat::from_rotation_arc(Vec3::Y, axis) * Quat::from_rotation_y(yaw);
        let scale = rng.range(s.scale.x, s.scale.y) * (1. - s.growth * (1. - suitability)).max(0.03);
        let v = rng.range(-s.tint_variance, s.tint_variance);
        let tint = Vec3::new(1. + v, 1. + v * 0.68, 1. + v * 0.47) * ground;
        out.push(Placement {
            site,
            model: Mat4::from_scale_rotation_translation(Vec3::splat(scale), q, p),
            tint,
            variant: (rng.unit() * s.variants as f32) as u32,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_history_and_collision_surface_agree() {
        let mut f =
            Field::load(&Terrain { size: 32., resolution: 32, ..Default::default() }, Path::new(".")).unwrap();
        f.apply(&Stroke { amount: 2., ..Default::default() });
        f.apply(&Stroke { tool: Brush::Paint, layer: 3, amount: 1., ..Default::default() });
        let g = Field::load(&f.spec, Path::new(".")).unwrap();
        assert_eq!(g.height(Vec2::ZERO), 2.);
        assert_eq!(g.sample(Vec2::ZERO).weights, Vec4::W);
        assert!((g.raycast(Vec3::Y * 10., -Vec3::Y, 12.).unwrap().y - 2.).abs() < 0.001);
        let dir = Vec2::new(0.3, 0.3);
        assert_eq!(g.height(dir), f.height(dir));
    }
    #[test]
    fn incremental_edits_match_a_clean_cook_including_water_and_paint() -> Result<()> {
        let bowl = Biome {
            id: 2,
            domain: Domain::Corridor,
            points: vec![Vec2::ZERO],
            height: -0.8,
            band: Vec2::new(0., 1.5),
            feather: 2.,
            ..Default::default()
        };
        let mut t = Terrain {
            size: 16.,
            resolution: 32,
            biomes: vec![
                bowl,
                Biome { id: 3, relief: Relief::Pool, ..Default::default() },
                Biome { id: 4, domain: Domain::WaterDepth, material: Some(2), ..Default::default() },
                Biome { id: 5, input: 4, tint: Vec3::splat(0.6), ..Default::default() },
            ],
            ..Default::default()
        };
        let mut f = Field::load(&t, Path::new("."))?;
        assert!(f.depth(Vec2::ZERO) > 0.);
        let edit = |f: &mut Field, t: &Terrain| -> Result<()> {
            f.recompose(t, vec![], Default::default());
            let g = Field::load(t, Path::new("."))?;
            assert_eq!(f.cells, g.cells);
            assert_eq!(f.bare, g.bare);
            assert_eq!(f.masks.len(), g.masks.len());
            for (a, b) in f.masks.iter().zip(&g.masks) {
                assert_eq!(a.id, b.id);
                assert_eq!(a.data, b.data);
            }
            assert_eq!(f.water.as_ref().map(|w| &w.levels), g.water.as_ref().map(|w| &w.levels));
            assert_eq!(f.water.as_ref().map(|w| &w.depths), g.water.as_ref().map(|w| &w.depths));
            Ok(())
        };
        t.biomes[3].wetness = 0.8;
        edit(&mut f, &t)?;
        let first = f.checkpoint.clone().unwrap();
        t.biomes[3].material = Some(1);
        t.biomes[3].coverage = 0.47;
        assert!(!f.recompose(&t, vec![], Default::default()));
        edit(&mut f, &t)?;
        t.biomes[3].height = 0.14;
        edit(&mut f, &t)?;
        assert!(std::sync::Arc::ptr_eq(f.checkpoint.as_ref().unwrap(), &first));
        t.biomes[2].paint.push(Dab { amount: -1., ..Default::default() });
        edit(&mut f, &t)?;
        t.biomes[0].height = -0.14;
        edit(&mut f, &t)?;
        t.biomes[1].rainfall.rain_mm = 45.;
        edit(&mut f, &t)?;
        t.biomes.push(Biome { id: 6, input: 5, clear: 0.82, ..Default::default() });
        edit(&mut f, &t)?;
        t.strokes.push(Stroke { amount: 0.75, ..Default::default() });
        edit(&mut f, &t)?;
        let undo = t.biomes.pop().unwrap();
        edit(&mut f, &t)?;
        t.biomes.push(undo);
        edit(&mut f, &t)?;
        f.apply(&Stroke { amount: 0.36, ..Default::default() });
        assert!(f.checkpoint.is_none());
        t = f.spec.clone();
        t.biomes.clear();
        edit(&mut f, &t)?;
        t.biomes.push(Biome { height: 0.008, ..Default::default() });
        edit(&mut f, &t)
    }
    #[test]
    fn reproducible_scatter_with_spacing() {
        let s = Scatter { spacing: 1., ..Default::default() };
        let a = scatter(&s, Mat4::IDENTITY, None);
        assert_eq!(a, scatter(&s, Mat4::IDENTITY, None));
        assert_eq!(a.len(), s.count as usize);
        for (i, p) in a.iter().enumerate() {
            for q in &a[..i] {
                assert!(p.model.w_axis.distance(q.model.w_axis) >= 1.);
            }
        }
    }
}
