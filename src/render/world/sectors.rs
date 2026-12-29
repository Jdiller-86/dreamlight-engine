//! Coarse spatial clusters inside large rigid cutouts. Place triangles
//! on one side of each split by centroid, but use their complete bounds
//! for culling. Whole and partial draws use the same ordered buffer so
//! overlapping leaf cards stay in the same depth-tie order across frames.
use super::*;
use glam::Mat3;

const MIN_TRIANGLES: usize = 16_384;
const BLOCK: usize = 3_072;
const MAX_LEAVES: usize = 64;

#[derive(Clone, Debug)]
struct Cluster {
    center: Vec3,
    half: Vec3,
    indices: Range<u32>,
}

#[derive(Clone, Default)]
pub(super) struct Sectors {
    levels: [Vec<Cluster>; 3],
    weight: f32,
}

fn partition(
    ids: &mut [usize],
    midpoints: &[Vec3],
    points: &[geometry::Vertex],
    triangles: &[[u32; 3]],
    indices: &mut Vec<u32>,
    groups: &mut Vec<Cluster>,
    depth: u32,
) {
    let mut bounds = Bounds::default();
    if depth == 0 || ids.len() <= BLOCK {
        // Preserve order within the group for vertex-cache locality and
        // adjoining pairs of triangles that share one leaf.
        ids.sort_unstable();
        let start = indices.len() as u32;
        for &j in ids.iter() {
            let tri = triangles[j];
            for v in tri {
                bounds.add(points[v as usize].p());
            }
            indices.extend(tri);
        }
        groups.push(Cluster {
            center: bounds.center(),
            half: bounds.half(),
            indices: start..indices.len() as u32,
        });
        return;
    }
    for &i in ids.iter() {
        bounds.add(midpoints[i]);
    }
    let length = bounds.max - bounds.min;
    let axis =
        if length.y >= length.x && length.y >= length.z { 1 } else { usize::from(length.z > length.x) * 2 };
    let split = ids.len() / 2;
    ids.select_nth_unstable_by(split, |&i, &j| {
        midpoints[i][axis].total_cmp(&midpoints[j][axis]).then_with(|| i.cmp(&j))
    });
    let (left, right) = ids.split_at_mut(split);
    partition(left, midpoints, points, triangles, indices, groups, depth - 1);
    partition(right, midpoints, points, triangles, indices, groups, depth - 1);
}

impl Sectors {
    pub fn build(g: &Geometry, indices: &mut [u32], ranges: &[Range<u32>; 3]) -> Option<Box<Self>> {
        if g.indices.len() / 3 < MIN_TRIANGLES {
            return None;
        }
        let mut tree = Box::<Self>::default();
        tree.weight = g.vertices.iter().map(|v| -v.color[3] - 1.).fold(1., f32::max);
        for (i, range) in ranges.iter().enumerate() {
            if range.len() / 3 < MIN_TRIANGLES {
                continue;
            }
            if i > 0 && *range == ranges[i - 1] {
                tree.levels[i] = tree.levels[i - 1].clone();
                continue;
            }
            let source = if range == &ranges[0] {
                &g.indices
            } else if range == &ranges[1] {
                &g.lods[0]
            } else {
                &g.lods[1]
            };
            let tri = source.as_chunks::<3>().0;
            let mut ids = (0..tri.len()).collect::<Vec<_>>();
            let centers = tri
                .iter()
                .map(|t| t.iter().map(|&j| g.vertices[j as usize].p()).sum::<Vec3>())
                .collect::<Vec<_>>();
            let mut sorted = Vec::with_capacity(source.len());
            partition(
                &mut ids,
                &centers,
                &g.vertices,
                tri,
                &mut sorted,
                &mut tree.levels[i],
                MAX_LEAVES.ilog2(),
            );
            for part in &mut tree.levels[i] {
                part.indices.start += range.start;
                part.indices.end += range.start;
            }
            indices[range.start as usize..range.end as usize].copy_from_slice(&sorted);
        }
        Some(tree)
    }

    // One bit per spatial leaf. Adjacent survivors can be submitted in a
    // single indexed draw. No compute dispatch or per-frame GPU copy.
    fn mask(&self, groups: &[Cluster], instance: &Instance, frustum: &Frustum, wind: f32, jitter: f32) -> u64 {
        let m = &instance.model;
        let col = |i: usize| Vec4::from(m[i]).truncate();
        let axis = Mat3::from_cols(col(0), col(1), col(2));
        let abs = axis.abs();
        let lean = if instance.flexible() { 0.42 } else { 0. };
        let gust = wind.abs() * 0.24 * instance.detail[2].max(0.) * self.weight;
        let envelope = Vec3::new(1., 0.06, 0.55) * gust + Vec3::splat(lean + 0.002 + jitter);
        let mut mask = 0;
        for (i, group) in groups.iter().enumerate() {
            if frustum.contains(axis * group.center + col(3), abs * group.half + envelope) {
                mask |= 1 << i;
            }
        }
        mask
    }
}

impl Submission {
    pub(in crate::render) fn cutouts(
        &mut self,
        res: &Resources,
        list: &mut DrawList,
        options: &super::super::Options,
        cam: &Camera,
        wind: f32,
    ) {
        if !options.spatial_cutouts || options.capture || options.baking || options.preview_lods.is_some() {
            return;
        }
        let mut scratch = vec![];
        for (i, batches) in self.batches.iter_mut().enumerate() {
            // The optional depth compactor owns the camera instance ranges.
            // A range shared by multiple cluster draws must remain read-only.
            if batches.is_empty() || (i == 0 && options.occlusion) {
                continue;
            }
            let path = if i == 0 { 5 } else { 2 };
            let frustum = &list.frusta[i];
            let jitter = if i == 0 {
                1.6 * (0.5 * cam.fov.to_radians()).tan() / list.stats.size[1].max(1) as f32
            } else {
                0.
            };
            for batch in batches.drain(..) {
                let mesh = &res.meshes[batch.geo];
                let Some(tree) =
                    mesh.sectors.as_deref().filter(|t| batch.path == path && !t.levels[batch.lod].is_empty())
                else {
                    scratch.push(batch);
                    continue;
                };
                let groups = &tree.levels[batch.lod];
                let all = u64::MAX >> (64 - groups.len());
                let range = mesh.ranges[batch.lod].clone();
                let tris = (range.len() / 3) as u64;
                let mut begin = batch.instances.start;
                let before = scratch.len();
                let mut saved = 0;
                for k in batch.instances.clone() {
                    let id = self.indices[k as usize] as usize;
                    let inst = list.resident.get(id).unwrap_or_else(|| &list.dynamic[id - list.resident.len()]);
                    let mut m = Mat4::from_cols_array_2d(&inst.model);
                    m.x_axis.w = 0.;
                    m.y_axis.w = 0.;
                    m.z_axis.w = 0.;
                    let bounds = mesh.bounds.transform(m);
                    let eps = jitter * (bounds.center().distance(cam.position) + bounds.radius());
                    let mut mask = tree.mask(groups, inst, frustum, wind, eps);
                    if mask == all {
                        continue;
                    }
                    if k > begin {
                        scratch.push(Batch { instances: begin..k, ..batch.clone() });
                    }
                    begin = k + 1;
                    let mut first = true;
                    let mut visible = 0;
                    while mask != 0 {
                        let a = mask.trailing_zeros() as usize;
                        let b = a + (mask >> a).trailing_ones() as usize;
                        let indices = groups[a].indices.start..groups[b - 1].indices.end;
                        visible += (indices.len() / 3) as u64;
                        scratch.push(Batch {
                            instances: k..k + 1,
                            range: Some(indices),
                            continuation: !first,
                            ..batch.clone()
                        });
                        first = false;
                        mask = if b == 64 { 0 } else { mask & (u64::MAX << b) };
                    }
                    saved += tris - visible;
                    if i == 0 && first {
                        list.stats.visible -= 1;
                        list.stats.objects[batch.lod] -= 1;
                    }
                }
                if begin < batch.instances.end {
                    scratch.push(Batch { instances: begin..batch.instances.end, ..batch });
                }
                let added = (scratch.len() - before) as u32;
                let stats = &mut list.stats;
                stats.sector_triangles += saved;
                if i == 0 {
                    stats.triangles -= saved;
                    stats.draws = stats.draws + added - 1;
                } else {
                    stats.shadow_triangles -= saved;
                    if i >= 4 {
                        stats.local_triangles -= saved;
                    }
                    stats.shadow_draws = stats.shadow_draws + added - 1;
                }
            }
            std::mem::swap(batches, &mut scratch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cutout_leaves_cover_each_whole_triangle_and_both_lods() {
        let mut g = Geometry::default();
        for j in 0..(2 * MIN_TRIANGLES + 37) {
            let a = g.vertices.len() as u32;
            let v = Vec3::new((j % 130) as f32, (j / 130) as f32, 0.);
            for point in [v, v + Vec3::X * 1.7, v + Vec3::Y * 0.5] {
                g.vertices.push(geometry::Vertex::new(point, Vec3::Z, glam::Vec2::ZERO));
            }
            g.indices.extend([a + 2, a, a + 1]);
        }
        g.lods[0].extend_from_slice(&g.indices[..MIN_TRIANGLES * 3]);
        let mut indices = g.indices.clone();
        indices.extend_from_slice(&g.lods[0]);
        let cuts = g.indices.len() as u32..indices.len() as u32;
        let levels = [0..cuts.start, cuts.clone(), cuts.clone()];
        let canonical = indices.clone();
        let s = Sectors::build(&g, &mut indices, &levels).unwrap();
        for (groups, original) in s.levels.iter().zip(&levels) {
            assert!(groups.len() >= 4 && groups.len() <= MAX_LEAVES);
            let mut triangles = vec![];
            for area in groups {
                for tri in indices[area.indices.start as usize..area.indices.end as usize].as_chunks::<3>().0 {
                    triangles.push(*tri);
                    for &idx in tri {
                        let delta = (g.vertices[idx as usize].p() - area.center).abs();
                        assert!(delta.cmple(area.half + Vec3::splat(0.0001)).all());
                    }
                }
            }
            triangles.sort_unstable();
            assert_eq!(
                triangles.as_slice(),
                canonical[original.start as usize..original.end as usize].as_chunks::<3>().0
            );
        }
        assert_eq!(s.levels[1][0].indices, s.levels[2][0].indices);
    }
}
