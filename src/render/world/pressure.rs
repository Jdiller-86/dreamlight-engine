//! Bound changes to shadow casters after a soil edit in world space.
//! Any sun direction can project the same volume into the map.
use super::*;
use crate::terrain::pressure::Stamp;
use glam::{Vec2, Vec3Swizzles};

/// Adjacent stamp lists normally differ by one footfall. Prefix and suffix
/// comparisons also cover scrubbing backwards, undo and erasing a middle row.
fn edits<'a>(old: &'a [Imprint], new: &'a [Imprint]) -> impl Iterator<Item = &'a Imprint> {
    let first = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (a, b) = (&old[first..], &new[first..]);
    let same = a.iter().rev().zip(b.iter().rev()).take_while(|(a, b)| a == b).count();
    a[..a.len() - same].iter().chain(&b[..b.len() - same])
}

impl Resources {
    /// None requests the full conservative path for dynamically transformed
    /// contact geometry for which the resident spatial index is incomplete.
    pub(in crate::render) fn pressure_bounds(
        &self,
        scene: &Scene,
        field: &Field,
        old: &[Imprint],
        new: &[Imprint],
    ) -> Option<Bounds> {
        let mut lo = Vec2::splat(f32::INFINITY);
        let mut hi = Vec2::splat(f32::NEG_INFINITY);
        for m in edits(old, new) {
            if !field.contains(m.center) {
                continue;
            }
            let r = Vec2::splat(Stamp::extent(m));
            lo = lo.min(m.center - r);
            hi = hi.max(m.center + r);
        }
        let mut region = Bounds::default();
        if !lo.is_finite() {
            return Some(region);
        }
        // Each displaced vertex moves the adjacent coarse triangles too.
        // During LOD transitions an edge can cross two control intervals.
        let width = field.step * 2.;
        let end = Vec2::splat((field.stride - 1) as f32);
        let start = field.coord(lo - width).floor().clamp(Vec2::ZERO, end).as_uvec2();
        let stop = field.coord(hi + width).ceil().clamp(Vec2::ZERO, end).as_uvec2();
        if (stop.x - start.x + 1) as u64 * (stop.y - start.y + 1) as u64 > 4096 {
            return None;
        }
        for j in start.y..=stop.y {
            for i in start.x..=stop.x {
                region.add(field.point(i as usize, j as usize));
            }
        }
        let relief = field.spec.relief * field.spec.detail.height.iter().copied().fold(0., f32::max)
            + field.spec.detail.clods.iter().copied().fold(0., f32::max);
        // Hermite rounding and the pressure page's signed height range.
        let pad = relief + 0.054 * field.spec.detail.rounding + 0.046;
        region.min.y -= pad;
        region.max.y += pad;
        let (low, high) = (region.min.y, region.max.y);
        for e in &scene.entities {
            let Some(mesh) = e.mesh.as_ref().filter(|m| m.cast_shadows) else { continue };
            let Some(s) = e.scatter.as_ref() else {
                if matches!(mesh.contact, Contact::Drape | Contact::Settle) {
                    return None;
                }
                continue;
            };
            // Embedded roots omit the pressure lookup.
            if !matches!(s.contact, Contact::Drape | Contact::Settle) {
                continue;
            }
            let population = self.residents.sets.get(&e.id)?;
            if population.parts.is_empty() && self.placements.get(&e.id).is_some_and(|p| !p.points.is_empty()) {
                return None;
            }
            for part in &population.parts {
                let lean = if part.flexible { 0.42 } else { 0. };
                for cell in &part.clusters {
                    let b = cell.bounds;
                    if (b.max.xz() + lean).cmplt(lo).any() || (b.min.xz() - lean).cmpgt(hi).any() {
                        continue;
                    }
                    for (i, b) in part.bounds[cell.range.clone()].iter().enumerate() {
                        let inst = &self.residents.data[part.first as usize + cell.range.start + i];
                        let a = Vec4::from(inst.model[3]).truncate();
                        let (center, half) = if s.contact == Contact::Settle {
                            (a.xz(), Vec2::ZERO)
                        } else {
                            (b.center.xz(), b.half.xz())
                        };
                        if (center + half).cmplt(lo).any() || (center - half).cmpgt(hi).any() {
                            continue;
                        }
                        let d = b.half + Vec3::splat(lean);
                        region.add(b.center - d - Vec3::Y * pad);
                        region.add(b.center + d + Vec3::Y * pad);
                        if s.contact == Contact::Drape {
                            // A draped vertex samples at its own XZ. Its
                            // height is relative to the sampled hillside.
                            let span = ((b.center - a).abs() + d).length();
                            region.min.y = region.min.y.min(low + inst.detail[3] - span);
                            region.max.y = region.max.y.max(high + inst.detail[3] + span);
                        } else {
                            // A planted stem can flatten towards its base.
                            region.add(a - Vec3::Y * pad);
                            region.add(a + Vec3::Y * pad);
                        }
                    }
                }
            }
        }
        Some(region)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_and_new_locations_are_both_invalidated() {
        let make = |v: &[i32]| {
            v.iter()
                .map(|i| Imprint { center: Vec2::splat(*i as f32), ..Default::default() })
                .collect::<Vec<_>>()
        };
        for (a, b, c) in [
            (vec![1, 2], vec![1, 2, 3], vec![3]),
            (vec![1, 2, 3, 4], vec![1, 4], vec![2, 3]),
            (vec![1, 2, 3, 4], vec![1, 5, 3, 4], vec![2, 5]),
            (vec![1, 2, 2], vec![1, 2, 2], vec![]),
            (vec![1, 2, 3], vec![], vec![1, 2, 3]),
        ] {
            assert!(edits(&make(&a), &make(&b)).eq(make(&c).iter()));
        }
    }
}
