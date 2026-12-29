//! Inspect a sequencer track against visible static geometry, including
//! generated populations. This is an authoring diagnostic. It tests sampled
//! poses, not the continuous-time solver used for gameplay.
use crate::{
    geometry::{Bounds, Geometry},
    render::Resources,
    scene::*,
};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};
use rapier3d::{
    parry::{
        query::details::intersection_test_cuboid_triangle,
        shape::{Cuboid, Triangle},
    },
    prelude as r,
};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Serialize)]
pub struct Obstruction {
    pub time: f32,
    pub id: Id,
    pub name: String,
    pub instance: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<Site>,
    pub locked: bool,
    pub origin: Vec3,
}

struct Sample {
    time: f32,
    broad: Bounds,
    inverse: Mat4,
}
fn touches(a: &Bounds, b: &Bounds) -> bool {
    a.min.cmple(b.max).all() && a.max.cmpge(b.min).all()
}

fn intersects(shape: &Cuboid, mesh: &Geometry, inverse: Mat4) -> bool {
    let v = |i: u32| r::Vector::from_array(inverse.transform_point3(mesh.vertices[i as usize].p()).to_array());
    for tri in mesh.indices.as_chunks::<3>().0 {
        let a = v(tri[0]);
        let b = v(tri[1]);
        let c = v(tri[2]);
        let h = shape.half_extents;
        if a.min(b).min(c).cmpgt(h).any() || a.max(b).max(c).cmplt(-h).any() {
            continue;
        }
        if intersection_test_cuboid_triangle(&r::Pose::IDENTITY, shape, &Triangle::new(a, b, c)) {
            return true;
        }
    }
    false
}

/// First contact per placed mesh / scatter instance. Actors use their authored
/// collider envelope, falling back to local visual bounds. Cameras use near clip.
pub fn check(
    scene: &Scene,
    resources: &Resources,
    sequence: usize,
    track: usize,
    samples: usize,
    padding: f32,
) -> Result<Vec<Obstruction>> {
    ensure!(
        (2..=4096).contains(&samples) && (0.0..=100.).contains(&padding),
        "Expected 2–4096 samples and a non-negative clearance"
    );
    let seq = scene.sequences.get(sequence).context("No such sequence")?;
    let tr = seq.tracks.get(track).context("Select a track")?;
    ensure!(!tr.keys.is_empty(), "This track has no keyframes");
    let target = tr.target;
    let (center, half) = if target == 0 {
        (Vec3::ZERO, Vec3::splat(scene.camera.near * 1.26))
    } else {
        let actor = scene.get(target).context("Missing track target")?;
        if let Some(b) = &actor.body {
            (b.offset, b.extents)
        } else if let Some(b) = actor.mesh.as_ref().and_then(|m| resources.bounds(m)) {
            (b.center(), b.half())
        } else {
            (Vec3::ZERO, Vec3::splat(0.1))
        }
    };
    let half = half.max(Vec3::splat(0.001)) + Vec3::splat(padding);
    let cube = Cuboid::new(r::Vector::from_array(half.to_array()));
    let local = Bounds { min: -half, max: half };
    let mut working = scene.clone();
    let mut camera = scene.camera.clone();
    let mut poses = Vec::new();
    let mut sweep = Bounds::default();
    for i in 0..samples {
        let time = seq.duration * i as f32 / (samples - 1) as f32;
        seq.apply(time, &mut camera, &mut working.entities);
        let model = if target == 0 {
            Mat4::from_translation(camera.position)
        } else {
            working.poses().get(&target).context("Invalid track hierarchy")?.model
        };
        let model = model * Mat4::from_translation(center);
        let broad = local.transform(model);
        sweep.add(broad.min);
        sweep.add(broad.max);
        poses.push(Sample { time, broad, inverse: model.inverse() });
    }
    let mut animated = HashSet::new();
    for item in &seq.tracks {
        if item.target != 0 {
            animated.extend(scene.descendants(item.target));
        }
    }
    let rest = scene.poses();
    let mut hits: Vec<_> = scene
        .entities
        .par_iter()
        .flat_map_iter(|obj| {
            let mut out = Vec::new();
            if animated.contains(&obj.id) {
                return out;
            }
            let Some(mesh) = &obj.mesh else {
                return out;
            };
            let Some(pose) = rest.get(&obj.id).filter(|p| p.active && p.visible) else { return out };
            let Some(model) = resources.model(&mesh.source) else { return out };
            let parts: Vec<_> = model.parts.iter().map(|part| (part, part.geometry.bounds())).collect();
            let mut test = |world: Mat4, index: Option<usize>, variant: i32| {
                let mut first = f32::INFINITY;
                for (part, bounds) in &parts {
                    let selected = if model.variants { variant.max(0) } else { variant };
                    if selected >= 0 && part.mesh != selected as usize {
                        continue;
                    }
                    let model = if variant < 0 { world * model.rest[part.node] } else { world };
                    let bounds = bounds.transform(model);
                    if !touches(&sweep, &bounds) {
                        continue;
                    }
                    for sample in &poses {
                        if sample.time >= first {
                            break;
                        }
                        if touches(&sample.broad, &bounds)
                            && intersects(&cube, &part.geometry, sample.inverse * model)
                        {
                            first = sample.time;
                            break;
                        }
                    }
                }
                if first.is_finite() {
                    out.push(Obstruction {
                        time: first,
                        id: obj.id,
                        name: obj.name.clone(),
                        instance: index,
                        locked: obj.locked,
                        site: index.and_then(|i| resources.placements(obj.id)?.get(i).map(|p| p.site)),
                        origin: world.w_axis.truncate(),
                    });
                }
            };
            if let Some(s) = &obj.scatter {
                if let Some(pop) = resources.placements(obj.id) {
                    for (i, instance) in pop.iter().enumerate() {
                        let part = if s.variants > 1 { instance.variant as i32 } else { mesh.part };
                        test(instance.model, Some(i), part);
                    }
                }
            } else {
                test(pose.model, None, mesh.part);
            }
            out
        })
        .collect();
    hits.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.id.cmp(&b.id)));
    Ok(hits)
}

/// Remove only the colliding generated sites. Exclusion happens after
/// acceptance and spacing, so cutting a route never replenishes the gap.
/// Validate the whole batch before changing the first population.
pub fn exclude_generated(scene: &mut Scene, resources: &Resources, hits: &[Obstruction]) -> Result<usize> {
    let mut additions = BTreeMap::<Id, Vec<Site>>::new();
    let mut unique = HashSet::new();
    for hit in hits {
        let (Some(i), Some(site)) = (hit.instance, hit.site) else {
            continue;
        };
        let source = scene.get(hit.id).context("The source population was removed")?;
        if hit.locked || source.locked {
            continue;
        }
        let config = source.scatter.as_ref().context("The source population was removed")?;
        let placement = resources
            .placements(hit.id)
            .and_then(|p| p.get(i))
            .context("Check clearance again after editing the population")?;
        ensure!(
            config.seed == site.seed
                && placement.site == site
                && hit.origin == placement.model.w_axis.truncate(),
            "Placement changed. Check clearance again."
        );
        if unique.insert((hit.id, site)) {
            additions.entry(hit.id).or_default().push(site);
        }
    }
    let mut count = 0;
    for (id, sites) in additions {
        let excluded = &mut scene.get_mut(id).unwrap().scatter.as_mut().unwrap().excluded;
        let existing: HashSet<_> = excluded.iter().copied().collect();
        let old = excluded.len();
        excluded.extend(sites.into_iter().filter(|site| !existing.contains(site)));
        count += excluded.len() - old;
    }
    Ok(count)
}
