//! Deterministic decoration on rigid meshes and terrain-conforming trunks. Build an area distribution once per mesh
//! variant. A stand of a thousand rocks shares that work, even for dense scanned assets.
use super::{Field, Placement, Rng, hash, noise, path_distance};
use crate::{assets::Model, scene::*};
use glam::{Mat3, Mat4, Quat, Vec3, Vec3Swizzles};
use std::collections::{HashMap, HashSet};

const BUDGET: u32 = 1_400_000;

pub struct Host<'a> {
    pub mesh: &'a Mesh,
    pub pose: Mat4,
    pub model: &'a Model,
    /// Generated hosts have uniform scale in their world-space placement.
    pub stand: Option<(&'a Scatter, &'a [Placement])>,
}
#[derive(Default)]
pub struct ResultSet {
    pub points: Vec<Placement>,
    pub area: f64,
    pub tested: u32,
    pub capped: bool,
}

struct Face {
    end: f64,
    part: usize,
    first: usize,
}
struct Part<'a> {
    mesh: &'a crate::geometry::Geometry,
    matrix: Mat4,
    normal: Mat3,
    bark: bool,
}
#[derive(Default)]
struct Distribution<'a> {
    parts: Vec<Part<'a>>,
    faces: Vec<Face>,
    area: f64,
}
impl<'a> Distribution<'a> {
    fn build(asset: &'a Model, variant: i32, base: Mat4, slot: &str) -> Self {
        let mut dist = Self::default();
        for part in asset.parts_for(variant) {
            let m = &part.material;
            // Cutout cards don't coincide with their opaque pixels.
            if part.skin.is_some() || m.blend || m.cutoff > 0. || (!slot.is_empty() && &*m.slot != slot) {
                continue;
            }
            let matrix = if variant < 0 { base * asset.rest[part.node] } else { base };
            let linear = Mat3::from_mat4(matrix);
            if linear.determinant().abs() < 1e-15 {
                continue;
            }
            let mesh = &part.geometry;
            let index = dist.parts.len();
            dist.parts.push(Part {
                mesh,
                matrix,
                normal: linear.inverse().transpose(),
                bark: m.bark.is_some(),
            });
            for (i, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                let point = |j: usize| mesh.vertices[tri[j] as usize].p();
                let a = point(0);
                let area = (linear * (point(1) - a)).cross(linear * (point(2) - a)).length() * 0.5;
                if area.is_finite() && area > 1.0e-14 {
                    dist.area += area as f64;
                    dist.faces.push(Face { end: dist.area, part: index, first: i * 3 });
                }
            }
        }
        dist
    }
    fn pick(&self, rng: &mut Rng, matrix: Mat4, terrain: Option<&Field>) -> (Vec3, Vec3) {
        let distance = rng.unit() as f64 * self.area;
        let face = &self.faces[self.faces.partition_point(|f| f.end <= distance)];
        let part = &self.parts[face.part];
        let mesh = part.mesh;
        let at = |i: usize| mesh.vertices[mesh.indices[face.first + i] as usize];
        let [a, b, c] = [at(0), at(1), at(2)];
        // Fold a unit square across the diagonal. Both halves have constant density.
        let (mut u, mut v) = (rng.unit(), rng.unit());
        if u + v > 1. {
            u = 1. - u;
            v = 1. - v;
        }
        let p = a.p() + u * (b.p() - a.p()) + v * (c.p() - a.p());
        let n = (1. - u - v) * Vec3::from(a.normal) + u * Vec3::from(b.normal) + v * Vec3::from(c.normal);
        let n = if n.length_squared() < 1e-10 { (b.p() - a.p()).cross(c.p() - a.p()) } else { n };
        let n = matrix.transform_vector3(part.normal * n).normalize_or_zero();
        if part.bark
            && let Some(field) = terrain
        {
            let model = matrix * part.matrix;
            let base = model.w_axis.truncate();
            let reach = (4.85 * model.y_axis.truncate().length()).max(0.5);
            let floor = field.height(base.xz());
            // Keep the site on the rasterized triangle. Interpolating before the
            // warp would put a shelf in the air over a convex root on a bank.
            let bend = |q: Vec3| {
                let mut p = model.transform_point3(q);
                if p.y < base.y + reach {
                    let falloff = 1. - super::smooth(0., reach, p.y - base.y);
                    p.y += falloff * (field.height(p.xz()) - floor).min(reach * 0.54);
                }
                p
            };
            let [p0, p1, p2] = [a, b, c].map(|q| bend(q.p()));
            let p = p0 + u * (p1 - p0) + v * (p2 - p0);
            // Transport the smooth normal through the same change of face.
            let face = |ab: Vec3, ac: Vec3| ab.cross(ac).normalize_or_zero();
            let original = face(model.transform_vector3(b.p() - a.p()), model.transform_vector3(c.p() - a.p()));
            let seated = face(p1 - p0, p2 - p0);
            let n = if original.is_normalized() && seated.is_normalized() {
                Quat::from_rotation_arc(original, seated) * n
            } else {
                n
            };
            return (p, n);
        }
        (matrix.transform_point3(part.matrix.transform_point3(p)), n)
    }
}

struct Support {
    variant: i32,
    matrix: Mat4,
    site: Option<[u32; 2]>,
    area: f64,
}
fn rotation(rule: &Scatter, normal: Vec3, radial: Vec3, turn: f32, field: Option<&Field>, p: Vec3) -> Quat {
    let axis = Quat::IDENTITY.slerp(Quat::from_rotation_arc(Vec3::Y, normal), rule.align);
    let b = &rule.bearing;
    if b.direction == Heading::Random {
        return axis * Quat::from_rotation_y(turn * std::f32::consts::TAU);
    }
    let dir = match b.direction {
        Heading::Fixed | Heading::Random => Vec3::X,
        Heading::Radial => radial,
        Heading::Anchor | Heading::MaskEdge => {
            let v = super::mask_direction(rule, field, p.xz());
            Vec3::new(v.x, 0., v.y)
        }
        Heading::Downhill => normal * normal.y - Vec3::Y,
        Heading::Contour => normal.cross(Vec3::Y),
    };
    let local = (axis.conjugate() * dir).xz();
    let base = if local.length_squared() < 1e-10 { 0. } else { (-local.y).atan2(local.x) };
    axis * Quat::from_rotation_y(base + (b.yaw + b.spread * (2. * turn - 1.)).to_radians())
}

pub fn scatter(rule: &Scatter, transform: Mat4, field: Option<&Field>, host: Host<'_>) -> ResultSet {
    let mut result = ResultSet::default();
    let Some(surface) = &rule.on_mesh else { return result };
    if rule.biome != 0 && field.is_none_or(|f| f.mask(rule.biome).is_none()) {
        return result;
    }
    let contact = host.stand.map_or(host.mesh.contact, |(scatter, _)| scatter.contact);
    let rooted = field.filter(|_| matches!(contact, Contact::Rooted | Contact::Embed));
    let mut tables = HashMap::new();
    let mut supports = Vec::new();
    if let Some((parents, stand)) = host.stand {
        for p in stand {
            let variant = if parents.variants > 1 { p.variant as i32 } else { host.mesh.part };
            let d = tables
                .entry(variant)
                .or_insert_with(|| Distribution::build(host.model, variant, Mat4::IDENTITY, &surface.slot));
            let area = d.area * p.model.x_axis.truncate().length_squared() as f64;
            if area > 0. {
                result.area += area;
                supports.push(Support {
                    variant,
                    matrix: p.model,
                    site: Some([p.site.seed, p.site.key]),
                    area,
                });
            }
        }
    } else {
        let variant = host.mesh.part;
        let d = Distribution::build(host.model, variant, host.pose, &surface.slot);
        result.area = d.area;
        supports.push(Support { variant, matrix: Mat4::IDENTITY, site: None, area: d.area });
        tables.insert(variant, d);
    }
    if result.area <= 0. {
        return result;
    }
    let density = rule.density > 0.;
    let expected = if density { result.area * rule.density as f64 } else { rule.count as f64 };
    let rate = expected.min(BUDGET as f64) / result.area;
    result.capped = expected > BUDGET as f64;
    let min_up = rule.slope.to_radians().cos();
    let max_up = surface.min_slope.to_radians().cos();
    let (sin, cos) = surface.aspect.to_radians().sin_cos();
    let preferred = Vec3::new(sin, 0., -cos);
    let center = transform.w_axis.truncate();
    let clearings = super::Clearings::for_rule(field, rule);
    let exclusions: HashSet<_> = rule.excluded.iter().copied().collect();
    let mut grid = HashMap::<glam::IVec3, Vec<Vec3>>::new();
    let mut cumulative = 0.;
    let mut previous = 0u32;
    for support in supports {
        let table = &tables[&support.variant];
        let seed = rule.seed ^ support.site.map_or(0, |[seed, key]| hash(key ^ hash(seed)));
        let target = if density {
            // Independent rounding keeps all later stands stable across omissions.
            (support.area * rate + f64::from(Rng(seed ^ 0xf733dc1a).unit())).floor() as u32
        } else {
            cumulative += support.area;
            let through = (cumulative * rate).round() as u32;
            let n = through.saturating_sub(previous);
            previous = through;
            n
        };
        let trials = if density { target } else { target.saturating_mul(10) };
        let mut accepted = 0;
        for key in 0..trials {
            if accepted >= target {
                break;
            }
            if result.tested >= BUDGET {
                result.capped = true;
                return result;
            }
            result.tested += 1;
            let mut rng = Rng(hash(seed ^ key.wrapping_mul(0x71c78153)));
            let (p, n) = table.pick(&mut rng, support.matrix, rooted);
            if n.length_squared() < 0.9
                || n.y < min_up - 1e-6
                || n.y > max_up + 1e-6
                || p.y < rule.elevation.x
                || p.y > rule.elevation.y
            {
                continue;
            }
            if surface.limited {
                let d = p.distance_squared(center);
                if d > rule.radius.powi(2) || d < rule.inner.powi(2) {
                    continue;
                }
            }
            let mut suitability = 1.;
            let mut ground = Vec3::ONE;
            let mut coverage = 1.;
            if let Some(f) = field.filter(|f| f.contains(p.xz())) {
                let sample = f.sample(p.xz());
                let h = p.y - sample.height;
                if h < surface.height.x
                    || h > surface.height.y
                    || path_distance(&f.spec, p.xz()) < rule.avoid_path
                {
                    continue;
                }
                if rule.biome != 0 {
                    let v = f.coverage(rule.biome, p.xz());
                    suitability = if rule.invert { 1. - v } else { v };
                    coverage = (suitability * rule.influence).clamp(0., 1.);
                }
                coverage *= 1. - clearings.as_ref().map_or(sample.excluded, |c| c.at(p.xz()));
                ground = ground.lerp(sample.tint, rule.ground_tint);
            } else if rule.biome != 0 {
                continue;
            }
            if surface.bias > 0. {
                coverage *= 1. - surface.bias * (0.5 - 0.5 * n.dot(preferred));
            }
            if rule.clumping > 0. {
                let q = p / surface.patch;
                let value = noise(q.xz() + q.y * glam::Vec2::new(0.65, 0.82), seed) * 0.72
                    + noise(q.xy() * 2.39 + q.z, seed ^ 0x9cde1451) * 0.28;
                coverage *= super::smooth(0.65 * rule.clumping - 0.11, 0.65 * rule.clumping + 0.14, value);
            }
            // Use separate random draws for rejection and appearance.
            if rng.unit() >= coverage {
                continue;
            }
            if rule.spacing > 0. {
                let cell = (p / rule.spacing.max(0.001)).floor().as_ivec3();
                let mut blocked = false;
                'near: for z in -1..=1 {
                    for y in -1..=1 {
                        for x in -1..=1 {
                            let k = cell.saturating_add(glam::IVec3::new(x, y, z));
                            if grid.get(&k).is_some_and(|set| {
                                set.iter().any(|q| p.distance_squared(*q) < rule.spacing.powi(2))
                            }) {
                                blocked = true;
                                break 'near;
                            }
                        }
                    }
                }
                if blocked {
                    continue;
                }
                grid.entry(cell).or_default().push(p);
            }
            accepted += 1;
            let site = Site { seed: rule.seed, key, support: support.site };
            if exclusions.contains(&site) {
                continue;
            }
            let rot = rotation(rule, n, p - center, rng.unit(), field, p);
            let scale =
                rng.range(rule.scale.x, rule.scale.y) * (1. - rule.growth * (1. - suitability)).max(0.03);
            let v = rng.range(-rule.tint_variance, rule.tint_variance);
            result.points.push(Placement {
                site,
                model: Mat4::from_scale_rotation_translation(Vec3::splat(scale), rot, p + n * rule.offset),
                tint: ground * Vec3::new(1. + v, 1. + 0.68 * v, 1. + 0.47 * v),
                variant: (rng.unit() * rule.variants as f32) as u32,
            });
        }
    }
    result
}

/// Build one layer without a GPU for standalone tools and headless simulation.
pub fn cook(
    scene: &Scene,
    root: &std::path::Path,
    field: Option<&Field>,
    layer: &Entity,
) -> anyhow::Result<Vec<Placement>> {
    use anyhow::Context;
    let parent = scene.get(layer.parent).context("Missing surface host")?;
    let mesh = parent.mesh.as_ref().context("Missing surface mesh")?;
    let source = crate::assets::load(root, &mesh.source)?;
    let poses = scene.poses();
    let pose = poses.get(&parent.id).context("Missing host transform")?.model;
    let parent_points = parent.scatter.as_ref().map(|s| super::scatter(s, pose, field));
    let host =
        Host { mesh, pose, model: &source, stand: parent.scatter.as_ref().zip(parent_points.as_deref()) };
    let transform = poses.get(&layer.id).context("Missing layer transform")?.model;
    Ok(scatter(layer.scatter.as_ref().context("Missing surface settings")?, transform, field, host).points)
}
