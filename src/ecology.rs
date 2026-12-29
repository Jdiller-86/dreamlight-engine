//! Non-destructive terrain layers. The editor, renderer and physics cook the
//! same masks in the same order. Painting writes signed dabs, never instances.
use crate::{
    scene::*,
    terrain::{Field, noise, path_distance, smooth},
};
use anyhow::{Result, ensure};
use glam::{Vec2, Vec3Swizzles, Vec4};
use rayon::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub fn validate(t: &Terrain) -> Result<()> {
    let mut ids = HashSet::new();
    ensure!(
        (t.resolution as u64 + 1).pow(2) * t.biomes.len() as u64 <= 134_217_728,
        "The terrain mask stack exceeds 128 million samples"
    );
    for b in &t.biomes {
        ensure!(b.input == 0 || ids.contains(&b.input), "{} needs an earlier mask as its input", b.name);
        ensure!(b.id != 0 && ids.insert(b.id), "Duplicate or empty mask id on {}", b.name);
        ensure!(
            b.material.is_none_or(|n| n < 4) && b.material_filter.is_none_or(|n| n < 4),
            "Invalid terrain material on {}",
            b.name
        );
        ensure!(
            b.drainage.flow.x >= 0.
                && b.drainage.flow.y >= b.drainage.flow.x
                && b.drainage.flow.is_finite()
                && (0.01..=5000.).contains(&b.drainage.travel),
            "Invalid runoff range on {}",
            b.name
        );
        let p = &b.cover.projection;
        ensure!(
            p.drift.is_finite()
                && p.drift.abs().max_element() <= 8.
                && (0.0..=4.).contains(&p.spread)
                && (0.0..=2000.).contains(&p.above)
                && (0.001..=200.).contains(&b.cover.response)
                && b.cover.levels.is_finite()
                && b.cover.levels.x >= 0.
                && b.cover.levels.y <= 1.
                && b.cover.levels.x <= b.cover.levels.y,
            "Invalid projection on {}",
            b.name
        );
        let storm = &b.rainfall;
        ensure!(
            (0.0..=5000.).contains(&storm.rain_mm)
                && storm.absorption.iter().all(|v| (0.0..=1.).contains(v))
                && storm.depth.is_finite()
                && storm.depth.x >= 0.
                && storm.depth.y >= storm.depth.x,
            "Invalid rainfall on {}",
            b.name
        );
        let e = &b.erosion;
        ensure!(
            (1..=64).contains(&e.cycles)
                && (0.0..=150.).contains(&e.rain_mm)
                && (0.0..=4.).contains(&e.carry)
                && (0.0..=10.).contains(&e.depth)
                && (0.0..=10.).contains(&e.fill)
                && (0.0..=1.).contains(&e.infiltration)
                && e.hardness.iter().all(|v| (0.0..=1.).contains(v))
                && b.sediment.x >= 0.
                && b.sediment.y >= b.sediment.x
                && b.sediment.is_finite(),
            "Invalid erosion profile on {}",
            b.name
        );
        ensure!(
            (0.005..=100.).contains(&b.terrace.interval)
                && (0.01..=1.).contains(&b.terrace.riser)
                && (0.0..=2.).contains(&b.terrace.warp),
            "Invalid terrace profile on {}",
            b.name
        );
        ensure!(
            (0.0..=1000.).contains(&b.footprint.tolerance)
                && b.band.x >= 0.
                && b.band.y >= b.band.x
                && b.feather >= 0.
                && b.wavelength > 0.
                && b.span > 0.
                && b.elevation.y >= b.elevation.x
                && b.slope.y >= b.slope.x
                && b.paint.iter().all(|p| p.radius > 0.)
                && b.points.iter().all(|p| p.is_finite())
                && b.tint.is_finite(),
            "Invalid mask range or paint on {}",
            b.name
        );
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stamp {
    pub source: Id,
    pub center: Vec2,
    pub scale: f32,
    pub mesh: Option<crate::terrain::footprint::Source>,
}
/// Only explicitly referenced actors are dependencies. A moving unrelated
/// vehicle must never recook the forest.
pub fn anchors(t: &Terrain, scene: &Scene, poses: &HashMap<Id, Pose>) -> Vec<Stamp> {
    let mut stamps = vec![];
    for b in t.biomes.iter().filter(|b| b.enabled && b.domain == Domain::Anchors && b.anchor != 0) {
        if stamps.iter().any(|s: &Stamp| s.source == b.anchor) {
            continue;
        }
        let capture = t.biomes.iter().any(|other| {
            other.enabled
                && other.domain == Domain::Anchors
                && other.anchor == b.anchor
                && other.footprint.shape != AnchorShape::Pivot
        });
        let ids = scene.descendants(b.anchor);
        for e in &scene.entities {
            if !ids.contains(&e.id)
                || (e.id == b.anchor && e.mesh.is_none() && ids.len() > 1)
                || (e.id != b.anchor && (e.mesh.is_none() || e.scatter.is_some()))
            {
                continue;
            }
            let Some(p) = poses.get(&e.id).filter(|p| p.active) else { continue };
            stamps.push(Stamp {
                source: b.anchor,
                mesh: if capture && e.scatter.is_none() && e.animation.is_none() {
                    e.mesh.as_ref().filter(|m| m.fragment.is_none()).map(|m| {
                        crate::terrain::footprint::Source {
                            key: m.source.clone(),
                            part: m.part,
                            model: p.model,
                        }
                    })
                } else {
                    None
                },
                center: p.position().xz(),
                scale: ((p.model.x_axis.length() + p.model.z_axis.length()) * 0.5).max(0.001),
            });
        }
    }
    stamps
}

#[derive(Clone)]
pub struct Mask {
    pub id: Id,
    pub data: Vec<f32>,
    pub mean: f32,
    pub transport: Option<crate::terrain::erosion::Transport>,
    pub water: Option<crate::terrain::retention::Balance>,
}
impl Mask {
    pub fn save(&self, path: &Path, stride: usize) -> Result<()> {
        ensure!(self.data.len() == stride * stride, "Incorrect terrain dimensions");
        let img = image::ImageBuffer::from_fn(stride as u32, stride as u32, |x, y| {
            let v = self.data[y as usize * stride + x as usize];
            image::Luma([(v * 65535.).round() as u16])
        });
        img.save(path)?;
        Ok(())
    }
}

fn band(v: f32, range: Vec2, feather: f32, low: bool, high: bool) -> f32 {
    let ramp = feather.max(0.0001);
    let enter = if low { smooth(range.x - ramp, range.x, v) } else { 1. };
    let leave = if high { 1. - smooth(range.y, range.y + ramp, v) } else { 1. };
    enter * leave
}

pub fn spline(points: &[Vec2]) -> Vec<Vec2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut line = vec![points[0]];
    for i in 0..points.len() - 1 {
        let a = points[i.saturating_sub(1)];
        let b = points[i];
        let c = points[i + 1];
        let d = points[(i + 2).min(points.len() - 1)];
        let steps = ((c.distance(b) * 1.5).ceil() as usize).clamp(6, 48);
        for j in 1..=steps {
            let t = j as f32 / steps as f32;
            line.push(
                b + 0.5 * t * ((c - a) + t * ((2. * a - 5. * b + 4. * c - d) + t * (3. * (b - c) + d - a))),
            );
        }
    }
    line
}

impl Field {
    pub fn mask(&self, id: Id) -> Option<&Mask> {
        self.masks.iter().find(|m| m.id == id)
    }
    pub fn coverage(&self, id: Id, p: Vec2) -> f32 {
        if id == 0 {
            return 1.;
        }
        let Some(m) = self.mask(id) else {
            return 0.;
        };
        let (a, b, c, u, v) = self.triangle(p);
        m.data[a] * (1. - u - v) + m.data[b] * u + m.data[c] * v
    }
    // Restrict each segment and dab to a tight rectangle. Many short, curved
    // paths can coexist without scanning every control point at every texel.
    fn visit(&self, min: Vec2, max: Vec2, mut f: impl FnMut(usize, Vec2)) {
        let extent = (self.stride - 1) as f32;
        let lo = self.coord(min).floor().clamp(Vec2::ZERO, Vec2::splat(extent));
        let hi = self.coord(max).ceil().clamp(Vec2::ZERO, Vec2::splat(extent));
        for z in lo.y as usize..=hi.y as usize {
            for x in lo.x as usize..=hi.x as usize {
                f(z * self.stride + x, self.point(x, z).xz());
            }
        }
    }
    fn proximity(&self, b: &Biome) -> Vec<f32> {
        if !matches!(b.domain, Domain::Corridor | Domain::Anchors) {
            return vec![];
        }
        if b.domain == Domain::Anchors && b.footprint.shape != AnchorShape::Pivot {
            if let Some(cache) = &self.projection
                && self.checkpoint.as_ref().is_some_and(|c| c.count == self.masks.len())
                && cache.matches(self, b)
            {
                return cache.distances.clone();
            }
            return self.footprint(b, b.band.y + b.feather + b.warp.abs());
        }
        let mut distances = vec![f32::INFINITY; self.cells.len()];
        let mut segment = |from: Vec2, to: Vec2, scale: f32| {
            let v = to - from;
            let size = Vec2::splat(scale * (b.band.y + b.feather + b.warp.abs() + self.step));
            let inv = 1. / v.length_squared().max(0.0000001);
            self.visit(from.min(to) - size, from.max(to) + size, |i, p| {
                let q = p - from;
                let d = (q - v * (q.dot(v) * inv).clamp(0., 1.)).length() / scale;
                distances[i] = distances[i].min(d);
            });
        };
        if b.domain == Domain::Anchors {
            for s in self.anchors.iter().filter(|s| s.source == b.anchor) {
                segment(s.center, s.center, s.scale);
            }
        } else {
            let path = spline(&b.points);
            if path.len() == 1 {
                segment(path[0], path[0], 1.);
            }
            for pair in path.windows(2) {
                segment(pair[0], pair[1], 1.);
            }
        }
        distances
    }
    fn rasterize(&self, b: &Biome) -> Mask {
        let mut data = vec![0.; self.cells.len()];
        if !b.enabled || b.opacity <= 0. {
            return Mask { id: b.id, data, water: None, transport: None, mean: 0. };
        }
        let input = self.mask(b.input);
        let image = self.images.get(&b.cover.image);
        let distances =
            if b.domain == Domain::Runoff { self.runoff(b.drainage.travel) } else { self.proximity(b) };
        let filtered = b.slope.x > 0. || b.slope.y < 90.;
        let span = (b.span / self.step).round().max(1.) as usize;
        let n = self.stride - 1;
        data.par_iter_mut().enumerate().for_each(|(i, out)| {
            let x = i % self.stride;
            let z = i / self.stride;
            let pos = self.point(x, z);
            let p = pos.xz();
            let mut k = match b.domain {
                Domain::Painted => 0.,
                Domain::Canopy | Domain::Image => {
                    if let Some(data) = image {
                        let mut value = data[i];
                        if b.domain == Domain::Canopy {
                            // Decode projected leaf area per ground area before
                            // applying the artist's optical density response.
                            let mass = value / (1. - value).max(1. / 65535.);
                            value = 1. - (-mass * b.cover.response).exp();
                        }
                        let range = b.cover.levels;
                        let v = ((value - range.x) / (range.y - range.x).max(1. / 65535.)).clamp(0., 1.);
                        if b.outside { 1. - v } else { v }
                    } else {
                        0.
                    }
                }
                Domain::Terrain => 1.,
                Domain::WaterDepth => {
                    let d = self.water.as_ref().map_or(0., |v| v.depths[i]);
                    let mm = b.rainfall.depth;
                    let v = smooth(mm.x, mm.y.max(mm.x + 1e-6), d);
                    if b.outside { 1. - v } else { v }
                }
                Domain::Scour | Domain::Deposits => {
                    let signal = if b.domain == Domain::Scour {
                        -self.cells[i].sediment
                    } else {
                        self.cells[i].sediment
                    };
                    let k = smooth(b.sediment.x, b.sediment.y.max(b.sediment.x + 0.00001), signal);
                    if b.outside { 1. - k } else { k }
                }
                Domain::Runoff => {
                    let range = b.drainage.flow;
                    let k = smooth(range.x, range.y.max(range.x + 0.00001), distances[i]);
                    if b.outside { 1. - k } else { k }
                }
                Domain::Anchors | Domain::Corridor | Domain::Trail => {
                    let mut d =
                        if b.domain == Domain::Trail { path_distance(&self.spec, p) } else { distances[i] };
                    if b.warp != 0. && d.is_finite() {
                        let q = p / b.wavelength.max(0.001);
                        d += b.warp * (noise(q, b.seed ^ 1021) * 1.4 + 0.6 * noise(q * 3.21, b.seed ^ 61) - 1.);
                    }
                    let k = band(d, b.band, b.feather, b.band.x > 0., true);
                    if b.outside { 1. - k } else { k }
                }
            };
            if k > 0. {
                k *= band(pos.y, b.elevation, b.falloff, true, true);
                if filtered {
                    let slope = self.normal_at(x, z).y.clamp(0., 1.).acos().to_degrees();
                    k *= band(slope, b.slope, b.transition, b.slope.x > 0., b.slope.y < 90.);
                }
                if b.curvature != 0. {
                    let mean = (self.point(x.saturating_sub(span), z).y
                        + self.point((x + span).min(n), z).y
                        + self.point(x, z.saturating_sub(span)).y
                        + self.point(x, (z + span).min(n)).y)
                        * 0.25;
                    let concavity = (mean - pos.y) / (span as f32 * self.step);
                    k *=
                        1. - b.curvature.abs() * (1. - smooth(-0.078, 0.098, b.curvature.signum() * concavity));
                }
                if let Some(m) = b.material_filter {
                    k *= self.cells[i].weights[m.min(3) as usize];
                }
                if b.noise > 0. {
                    let q = p / b.wavelength.max(0.001);
                    let value = noise(q, b.seed) * 0.57
                        + noise(q * 2.23, b.seed ^ 359) * 0.27
                        + noise(q * 5.3, b.seed ^ 1403) * 0.16;
                    let t = b.contrast.max(0.001);
                    k *= 1. - b.noise * (1. - smooth(b.threshold - t, b.threshold + t, value));
                }
            }
            if let Some(m) = input {
                let a = m.data[i];
                k = match b.combine {
                    Combine::Multiply => a * k,
                    Combine::Union => a.max(k),
                    Combine::Subtract => k * (1. - a),
                    Combine::Difference => (a - k).abs(),
                };
            }
            *out = k;
        });
        for d in &b.paint {
            let r = Vec2::splat(d.radius);
            self.visit(d.center - r, d.center + r, |i, p| {
                let w =
                    1. - smooth(d.hardness.clamp(0., 0.999), 1., p.distance(d.center) / d.radius.max(0.0001));
                let target = if d.amount > 0. { 1. } else { 0. };
                data[i] += (target - data[i]) * d.amount.abs().min(1.) * w;
            });
        }
        let mut total = 0f64;
        for k in &mut data {
            *k = (*k * b.opacity).clamp(0., 1.);
            total += *k as f64;
        }
        Mask { id: b.id, mean: (total / data.len() as f64) as f32, data, water: None, transport: None }
    }
    /// Reuse the finished mask and its incoming paint. No later layer
    /// can sample the changed weights, and scatter only reads tint,
    /// heights, exclusions and masks. Water is unchanged by a repaint.
    pub(super) fn repaint_last(&mut self, t: &Terrain) -> bool {
        let Some((b, prior)) = t.biomes.split_last() else { return false };
        let Some((old, previous)) = self.spec.biomes.split_last() else { return false };
        if !b.enabled || t.strokes != self.spec.strokes || prior != previous {
            return false;
        }
        let mut test = old.clone();
        test.material = b.material;
        test.wetness = b.wetness;
        test.coverage = b.coverage;
        if test != *b {
            return false;
        }
        let base = if prior.is_empty() {
            &self.bare
        } else if let Some(c) = self.checkpoint.as_ref().filter(|c| c.count == prior.len()) {
            &c.cells
        } else {
            return false;
        };
        let mask = self.masks.last().unwrap();
        self.cells.par_iter_mut().zip(base).zip(&mask.data).for_each(|((c, start), &k)| {
            if k > 0. {
                c.weights = start.weights;
                c.wetness = start.wetness;
                b.paint_surface(c, k);
            }
        });
        self.spec = t.clone();
        true
    }
    pub(super) fn compose(&mut self, capture: Option<usize>) {
        let start = self.masks.len();
        for (i, b) in self.spec.biomes.iter().enumerate().skip(start) {
            if capture == Some(i) && i > 0 && self.checkpoint.as_ref().is_none_or(|c| c.count != i) {
                self.checkpoint = Some(std::sync::Arc::new(crate::terrain::Checkpoint {
                    cells: self.cells.clone(),
                    count: i,
                    water: self.water.clone(),
                }));
            }
            if capture == Some(i)
                && i > 0
                && b.enabled
                && b.domain == Domain::Anchors
                && b.footprint.shape != AnchorShape::Pivot
                && self.projection.as_ref().is_none_or(|c| !c.matches(self, b))
            {
                self.projection =
                    Some(std::sync::Arc::new(crate::terrain::footprint::Projection::new(self, b)));
            }
            let mut mask = self.rasterize(b);
            if b.enabled {
                // The inputs include material resistance before this operation's
                // repaint. Erosion already accounts for the mask in the flux.
                if b.relief == Relief::Pool {
                    let water = self.retain(&mask.data, &b.rainfall);
                    mask.water = Some(water.balance);
                    self.water = Some(std::sync::Arc::new(water));
                }
                let moved = if b.relief == Relief::Erode {
                    let (changes, report) = self.erode(&mask.data, &b.erosion);
                    mask.transport = Some(report);
                    changes
                } else {
                    Vec::new()
                };
                let stride = self.stride;
                let step = self.step;
                self.cells.par_iter_mut().zip(&mask.data).enumerate().for_each(|(i, (c, &k))| {
                    if k == 0. {
                        return;
                    }
                    b.paint_surface(c, k);
                    c.tint = c.tint.lerp(b.tint * c.tint, k);
                    c.excluded += (1. - c.excluded) * (b.clear * k).clamp(0., 1.);
                    let delta = match b.relief {
                        Relief::Pool => 0.,
                        Relief::Erode => {
                            c.sediment += moved[i];
                            moved[i]
                        }
                        // Avoid leaving sub-micron pits on an exact plane.
                        Relief::Level if k == 1. => {
                            c.height = b.height;
                            return;
                        }
                        Relief::Level => k * (b.height - c.height),
                        Relief::Offset => k * b.height,
                        Relief::Terrace => {
                            let p = Vec2::new((i % stride) as f32, (i / stride) as f32) * step
                                - Vec2::splat(self.spec.size * 0.5);
                            let q = p / b.wavelength;
                            let phase = b.terrace.warp
                                * (noise(q, b.seed) - 0.5 + 0.425 * (noise(q * 3.1, b.seed ^ 9963) - 0.5));
                            let u = ((c.height - b.height) / b.terrace.interval + phase).rem_euclid(1.);
                            let ramp = 0.5 * b.terrace.riser;
                            k * ((smooth(0.5 - ramp, 0.5 + ramp, u) - u) * b.terrace.interval)
                        }
                    };
                    c.height += delta;
                });
                // A sculpt or erosion below the rain layer can breach a pond.
                // Route the stored column again on the changed terrain.
                if self.water.is_some()
                    && !matches!(b.relief, Relief::Pool)
                    && (b.relief != Relief::Offset || b.height != 0.)
                {
                    self.water = Some(std::sync::Arc::new(self.retain(&[], &b.rainfall)));
                }
            }
            self.masks.push(mask);
        }
    }
}

impl Biome {
    fn paint_surface(&self, c: &mut crate::terrain::Sample, k: f32) {
        if let Some(m) = self.material {
            let mut target = Vec4::ZERO;
            target[m.min(3) as usize] = 1.;
            c.weights = c.weights.lerp(target, (k * self.coverage).clamp(0., 1.));
        }
        c.wetness = (c.wetness + k * self.wetness).clamp(0., 1.);
    }
}
