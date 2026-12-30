//! Camera-adaptive terrain. One indexed grid per resolution covers every
//! landscape. Neighbouring tiles may refine independently. In the outer
//! band of a level, odd vertices collapse onto the next coarser lattice.
//! Base heights, masks and weights always come from the editable Field.
use super::*;
use crate::geometry::Vertex;
use glam::{Vec2, Vec3Swizzles};

const TILE: usize = 8;
const REGION: usize = 32;
const MAX_LEVEL: usize = 5;
// Split the finest tiles to keep each draw instance at most 64 x 64.
// Subpatch boundaries fall on whole height-field samples. They survive
// every level of odd-vertex collapse, including across a shadow map.
const PATCH_LEVEL: usize = 3;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct Control {
    y: f32,
    slope: u32,
    weights: u32,
    tint: u32,
    mask: f32,
}

fn rgba(v: Vec4) -> u32 {
    u32::from_le_bytes((v * 255.).to_array().map(|f| f.round() as u8))
}

fn control(f: &Field, i: usize, overlay: Option<&crate::ecology::Mask>) -> Control {
    let sample = f.cells[i];
    let n = f.normal_at(i % f.stride, i / f.stride);
    let snorm = |v: f32| (v * 32767.).round() as i16 as u16 as u32;
    Control {
        y: sample.height,
        slope: snorm(n.x) | (snorm(n.z) << 16),
        weights: rgba(sample.weights),
        tint: rgba((sample.tint * 0.5).extend(sample.wetness)),
        mask: sample.display_data(overlay.map(|m| m.data[i])),
    }
}

/// Retain the contact lattice around the closest loaded rig. A low setting
/// still needs several triangles across a tread. Limit the extra work to one
/// moving region and gradually hand tessellation back to the camera.
pub(super) fn support_focus(
    scene: &Scene,
    poses: &HashMap<Id, Pose>,
    walkers: &HashMap<Id, Vec<Mat4>>,
    mounts: &HashMap<Id, supports::Mounted>,
    eye: Vec3,
    step: f32,
) -> Vec4 {
    let mut best = 8.5;
    let mut focus = Vec4::ZERO;
    for e in &scene.entities {
        let Some(w) = &e.walker else { continue };
        if w.settlement <= 0.
            || w.pressure <= 0.
            || w.print != Print::Pad
            || !walkers.contains_key(&e.id)
            || !poses[&e.id].visible
        {
            continue;
        }
        let model = poses[&e.id].model;
        let point = model.w_axis.truncate();
        let distance = eye.distance(point);
        if distance >= best {
            continue;
        }
        best = distance;
        let reach = w.legs.iter().map(|l| l.plant.xz().length() + l.radius).fold(0., f32::max);
        let range = (model.x_axis.truncate().length() * (reach + 0.55 * w.stride * w.stance)).min(2.65);
        let weight = ((distance - 4.6) / 3.9).clamp(0., 1.);
        let span = (0.017 / step).clamp(0.020, 0.50);
        focus = Vec4::new(point.x, point.z, range, span + (1. - span) * weight * weight * (3. - 2. * weight));
    }
    // Stationary shoes also compress the surface. The camera-only
    // tessellation on Low can otherwise bridge a complete footprint.
    // Reuse the same local lattice, giving moving pads priority.
    if focus.z == 0. && !mounts.is_empty() {
        let mut nearest = 3.;
        for e in &scene.entities {
            let Some(mount) = mounts.get(&e.id) else { continue };
            let pose = poses[&e.id];
            if !pose.active || !pose.visible {
                continue;
            }
            let center = pose.position();
            let d = center.distance(eye);
            if d >= nearest {
                continue;
            }
            let reach = mount
                .fit
                .feet
                .iter()
                .filter(|f| f.mark.is_some())
                .map(|f| f.center.xz().distance(center.xz()) + f.radius)
                .fold(0., f32::max);
            if reach > 0. {
                nearest = d;
                let span = (0.013 / step).clamp(0.020, 0.50);
                let blend = crate::terrain::smooth(1.95, 3., d);
                focus = Vec4::new(center.x, center.z, reach.min(2.65), span + (1. - span) * blend);
            }
        }
    }
    focus
}

struct Tile {
    offset: Vec2,
    bounds: Bounds,
}
impl Tile {
    fn patch(field: &Field, x: usize, z: usize, size: usize) -> Self {
        let mut bounds = Bounds::default();
        for row in z..=z + size {
            for col in x..=x + size {
                bounds.add(field.point(col, row));
            }
        }
        Self { offset: Vec2::new(x as f32, z as f32), bounds }
    }
    fn distance(&self, p: Vec2) -> f32 {
        let lo = self.bounds.min.xz();
        let hi = self.bounds.max.xz();
        p.distance(p.clamp(lo, hi))
    }
}

struct Region {
    tile: Tile,
    children: Vec<Tile>,
}

#[derive(Default)]
pub(super) struct TerrainMesh {
    // Indexed by log2 of the edge length, up to the maximum patch size.
    grids: Vec<usize>,
    control: Option<w::Buffer>,
    regions: Vec<Region>,
    full_level: usize,
}

fn lattice(n: usize) -> Geometry {
    let mut mesh = Geometry::default();
    for z in 0..=n {
        for x in 0..=n {
            mesh.vertices.push(Vertex::new(Vec3::new(x as f32, 0., z as f32), Vec3::Y, Vec2::ZERO));
            if x < n && z < n {
                let a = (z * (n + 1) + x) as u32;
                let b = a + n as u32 + 1;
                mesh.indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }
    mesh
}

impl TerrainMesh {
    pub(super) fn sync(&mut self, gpu: &Gpu, meshes: &mut Vec<GpuMesh>, f: &Field, preview: Id) {
        if self.grids.is_empty() {
            for level in 0..=(TILE << PATCH_LEVEL).ilog2() {
                self.grids.push(meshes.len());
                meshes.push(GpuMesh::upload(gpu, &lattice(1 << level)));
            }
        }
        let overlay = f.mask(preview);
        let data: Vec<_> = (0..f.cells.len()).into_par_iter().map(|i| control(f, i, overlay)).collect();
        let bytes = bytemuck::cast_slice(&data);
        if let Some(buffer) = &self.control
            && buffer.size() == bytes.len() as u64
        {
            gpu.queue.write_buffer(buffer, 0, bytes);
        } else {
            self.control = Some(gpu.buffer(
                "Landscape samples",
                w::BufferUsages::STORAGE | w::BufferUsages::COPY_DST,
                &data,
            ));
        }
        let span = REGION.min(f.stride - 1);
        self.full_level = span.ilog2() as usize;
        let side = (f.stride - 1) / span;
        self.regions = (0..side * side)
            .into_par_iter()
            .map(|i| {
                let ox = i % side * span;
                let oz = i / side * span;
                let mut outer = Bounds::default();
                let mut children = Vec::new();
                for z in (oz..oz + span).step_by(TILE) {
                    for x in (ox..ox + span).step_by(TILE) {
                        let tile = Tile::patch(f, x, z, TILE);
                        outer.add(tile.bounds.min);
                        outer.add(tile.bounds.max);
                        children.push(tile);
                    }
                }
                Region { tile: Tile { offset: Vec2::new(ox as f32, oz as f32), bounds: outer }, children }
            })
            .collect();
    }
    pub(super) fn queue(&self, list: &mut DrawList, field: &Field, mat: usize) {
        let Some(control) = &self.control else { return };
        list.ground = Some(control.clone());
        list.stats.meshes += control.size();
        let t = &field.spec;
        let eye = list.eye.xz();
        let elevation = (list.eye.y - field.height(eye)).abs();
        let factor = match list.lod_scale {
            v if v < 0.4 => 0.,
            v if v < 0.65 => 22.,
            v if v < 0.95 => 123.,
            v if v < 1.3 => 238.,
            _ => 343.,
        };
        // Only the nearby ground is split into small tiles. A whole region
        // uses one base grid once its nearest point no longer needs refinement.
        let radius = (field.step * factor * t.detail.density * 0.5).min(64.);
        // A stable parameter record for all draped instances, even if no
        // terrain tile itself is visible in this pass.
        let mut surface = Instance::land(t);
        surface.model[0] = [0., 0., field.step, (field.stride - 1) as f32];
        surface.model[1] = [1., 0., radius, elevation];
        surface.flags[2] = 1;
        list.ground_index = (list.resident.len() + list.dynamic.len()) as u32;
        list.dynamic.push(surface);
        let focus = list.detail_focus;
        let distance_to = |tile: &Tile| {
            let dist = tile.distance(eye).hypot(elevation);
            if focus.z > 0. {
                let to = tile.distance(Vec2::new(focus.x, focus.y));
                return dist.min(radius * (focus.w + (to - focus.z).max(0.) * 0.41));
            }
            dist
        };
        let padding = Vec3::Y
            * (0.054 * t.detail.rounding
                + t.relief * t.detail.height.iter().copied().fold(0., f32::max)
                + t.detail.clods.iter().copied().fold(0., f32::max)
                + 0.001);
        let panels = |b: &Bounds| (b.center(), b.half() + padding);
        let tile_visible = |list: &DrawList, allowed: u32, c: Vec3, h: Vec3| -> u32 {
            let mut passes = 0;
            for pass in 0..list.views() {
                if allowed & (1 << pass) != 0 && list.visible_in(pass, c, h) {
                    passes |= 1 << pass;
                }
            }
            passes
        };
        // A far shadow texel can cover dozens of near-camera vertices. Cap
        // the maximum density independently for each light projection while
        // retaining the same shared-edge collapse function within each map.
        let limits = list.shadow_texel.map(|pitch| shadow_level(field.step, pitch));
        let emit = |tile: &Tile, level: usize, base: usize, list: &mut DrawList, passes: u32| {
            let mut previous = None;
            for pass in 0..list.views() {
                if passes & (1 << pass) == 0 {
                    continue;
                }
                let use_level = if pass == 0 || pass >= 4 { level } else { level.min(limits[pass - 1]) };
                let grid_level = base + use_level;
                let geometry = self.grids[grid_level];
                let idx = match previous {
                    Some((old, i)) if old == use_level => i,
                    _ => {
                        let step = 1. / (1 << use_level) as f32;
                        let threshold = if use_level == 0 { 0. } else { radius * step * 2. };
                        let mut item = Instance::land(t);
                        item.model[0] = [tile.offset.x, tile.offset.y, field.step, (field.stride - 1) as f32];
                        item.model[1] = [step, threshold, radius, elevation];
                        item.flags[2] = 1;
                        let i = (list.resident.len() + list.dynamic.len()) as u32;
                        list.dynamic.push(item);
                        previous = Some((use_level, i));
                        i
                    }
                };
                let triangles = 2_u64 << (2 * grid_level);
                if pass == 0 {
                    list.stats.visible += 1;
                    list.stats.objects[2 - level.min(2)] += 1;
                    list.stats.terrain_triangles += triangles;
                }
                let path = if pass == 0 { 0 } else { 3 };
                list.buckets[pass].push((path, mat, geometry), 0, idx);
            }
            list.stats.submitted += 1;
        };
        for region in &self.regions {
            let (center, half) = panels(&region.tile.bounds);
            let passes = tile_visible(list, list.active_passes.into(), center, half);
            if passes == 0 {
                continue;
            }
            let distance = distance_to(&region.tile);
            if distance >= radius {
                emit(&region.tile, 0, self.full_level, list, passes);
                continue;
            }
            for tile in &region.children {
                let (c, h) = panels(&tile.bounds);
                let passes = tile_visible(list, passes, c, h);
                if passes == 0 {
                    continue;
                }
                let level = level_at(distance_to(tile), radius);
                let split = level.saturating_sub(PATCH_LEVEL);
                let base = TILE.ilog2() as usize - split;
                if split == 0 {
                    emit(tile, level, base, list, passes);
                    continue;
                }
                // Some subpatches are outside the cone or already collapse
                // to the next lower level. Skip those empty triangles.
                let span = TILE >> split;
                let [ox, oz] = tile.offset.to_array().map(|v| v as usize);
                for z in (oz..oz + TILE).step_by(span) {
                    for x in (ox..ox + TILE).step_by(span) {
                        let patch = Tile::patch(field, x, z, span);
                        let (c, h) = panels(&patch.bounds);
                        let visible = tile_visible(list, passes, c, h);
                        if visible != 0 {
                            let level = level_at(distance_to(&patch), radius);
                            emit(&patch, level, base, list, visible);
                        }
                    }
                }
            }
        }
    }
}

fn shadow_level(step: f32, pitch: f32) -> usize {
    if pitch <= 0. {
        return MAX_LEVEL;
    }
    (step / pitch).log2().ceil().clamp(0., MAX_LEVEL as f32) as usize
}

fn level_at(distance: f32, radius: f32) -> usize {
    let mut level = 0;
    while level < MAX_LEVEL && distance * ((1 << level) as f32) < radius {
        level += 1;
    }
    level
}

impl Instance {
    pub(super) fn land(t: &Terrain) -> Self {
        let d = &t.detail;
        // Terrain vertices are already world-space. Reuse the two transform
        // slots for grid bounds and scan calibration.
        let mut model = Mat4::IDENTITY.to_cols_array_2d();
        model[2] = [d.transition, d.grain, d.shade, d.clod_size];
        model[3] = d.clods;
        // Land has no object flags. Share a single grain scan with an
        // independent weight for each of the four painted materials.
        let grain = &d.micro;
        let frequency = if grain.material.is_empty() { 0. } else { grain.size.recip() };
        let coverage = u32::from_le_bytes(grain.coverage.map(|x| (x * 255.).round() as u8));
        Self {
            model,
            previous: [d.neutral, d.height, d.normal, d.exposure],
            // Land has no emissive color, opacity or cutout. Carry the bank
            // material in those slots without allocating another GPU table.
            emission: [d.rounding, d.banks.strength, d.banks.slope.to_radians().cos()],
            transmission: 0,
            base: t.tint.extend(d.banks.layer as f32).into(),
            surface: [1., t.relief, frequency, d.banks.scale],
            detail: t.tile_size,
            flags: [0, 1, 0, coverage],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shadow_density_is_limited_by_the_cascade() {
        let step = 132. / 512.;
        assert_eq!([21.42, 71.4, 204.].map(|w| shadow_level(step, w / 2048.)), [5, 3, 2]);
        for i in 1..128 {
            let pitch = i as f32 * 0.003;
            let level = shadow_level(step, pitch);
            let ground = step / (1 << level) as f32;
            assert!(level == MAX_LEVEL || ground <= pitch);
            assert!(level == 0 || ground * 2. > pitch);
        }
    }

    // Reference for landscape_vertex. Compare actual post-collapse positions
    // on the shared edge, including the corners that cross several bands.
    fn boundary(level: usize, eye: Vec2, vertical: bool, band: f32, height: f32) -> Vec<Vec2> {
        let start = Vec2::new(256., 256.);
        let axis = if vertical { Vec2::Y } else { Vec2::X };
        let mut line = Vec::new();
        for i in 0..=(TILE << level) {
            let mut step = 1. / (1 << level) as f32;
            let mut p = start + axis * i as f32 * step;
            while step < 1. {
                let distance = p.distance(eye).hypot(height);
                let end = band * step * 2.;
                let morph = crate::terrain::smooth(0.69 * end, end, distance);
                let odd = (p / step).round().as_uvec2() & glam::UVec2::ONE;
                p -= odd.as_vec2() * step * morph;
                if distance < end {
                    break;
                }
                step *= 2.;
            }
            if line.last() != Some(&p) {
                line.push(p);
            }
        }
        line
    }
    #[test]
    fn independently_refined_neighbors_share_every_boundary_sample() {
        let mut seen = [[false; MAX_LEVEL + 1]; MAX_LEVEL + 1];
        for vertical in [false, true] {
            for sign in [-1., 1.] {
                let along = if vertical { Vec2::Y } else { Vec2::X };
                let across = if vertical { Vec2::X } else { Vec2::Y };
                for band in [0.125, 1., 1.71, 3., 5.98, 8., 12., 23., 41., 101., 168.] {
                    for i in 0..=56 {
                        let d = i as f32 * (band + 10.) / 56.;
                        for offset in [-2.08f32, 0., 3.25, 7.1, 9.7] {
                            let edge = offset - offset.clamp(0., TILE as f32);
                            for height in [0., 0.51, 3.2] {
                                let eye = Vec2::splat(256.) + along * offset + across * (sign * d);
                                let near = level_at((d - TILE as f32).max(0.).hypot(edge).hypot(height), band);
                                let far = level_at(d.hypot(edge).hypot(height), band);
                                if near == far {
                                    continue;
                                }
                                seen[near][far] = true;
                                let a = boundary(near, eye, vertical, band, height);
                                let b = boundary(far, eye, vertical, band, height);
                                assert_eq!(a, b, "Levels {near}, {far} at {eye:?} h={height} band={band}");
                                assert!(a.windows(2).all(|p| (p[1] - p[0]).dot(along) > 0.));
                            }
                        }
                    }
                }
            }
        }
        for (i, row) in seen.iter().enumerate().skip(1) {
            for (j, touched) in row.iter().take(i).enumerate() {
                assert!(touched, "missing {i} to {j}");
            }
        }
    }
}

// A single instanced draw for water at all elevations. Store complete rows
// as strips. On the shore keep the original diagonal so water cannot jump
// across a ridge into a separate pool on the other half of the quad.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(super) struct Strip {
    pub origin: [f32; 3],
    pub shape: [f32; 3],
}
pub(super) fn strips(field: &Field) -> Vec<Strip> {
    let Some(water) = &field.water else {
        return vec![];
    };
    let n = field.stride;
    let mut result = vec![];
    let rows = |i: usize| {
        let levels = &water.levels;
        let diagonal = levels[i + 1].max(levels[i + n]);
        let a = diagonal.max(levels[i]);
        let b = diagonal.max(levels[i + n + 1]);
        (a, b)
    };
    let step = field.step;
    let min = -0.5 * field.spec.size;
    for z in 0..n - 1 {
        let mut x = 0;
        while x < n - 1 {
            let (a, b) = rows(z * n + x);
            let origin_x = x as f32 * step + min;
            let origin_z = z as f32 * step + min;
            let mut emit = |y: f32, w: usize, triangle: f32| {
                if y.is_finite() {
                    result.push(Strip {
                        origin: [origin_x, y, origin_z],
                        shape: [step * w as f32, step, triangle],
                    });
                }
            };
            if a == b {
                let begin = x;
                x += 1;
                while x < n - 1 && rows(z * n + x) == (a, b) {
                    x += 1;
                }
                emit(a, x - begin, 0.);
            } else {
                emit(a, 1, 1.);
                emit(b, 1, 2.);
                x += 1;
            }
        }
    }
    result
}
