//! A sparse, multi-resolution table of contact stains. Only cells touched by
//! a stain have entries, so a large scene has no fixed texture resolution.
use super::*;
use glam::IVec3;

const HEADER: usize = 513;
const MAX_MARKS: usize = 1_400_000;
const STRIDE: usize = 8;

#[derive(Default)]
pub(super) struct Atlas {
    active: Vec<Id>,
    pub buffer: Option<w::Buffer>,
}

struct Mark {
    center: Vec3,
    radius: f32,
    owner: Id,
    instance: u32,
    pigment: u32,
    properties: u32,
}

fn hash(cell: IVec3, owner: Id, level: u32) -> u32 {
    let v = cell.as_uvec3();
    let h = v.x.wrapping_mul(0x8da6b343)
        ^ v.y.wrapping_mul(0xd8163841)
        ^ v.z.wrapping_mul(0xcb1ab31f)
        ^ owner.wrapping_mul(0x9e3779b9)
        ^ level.wrapping_mul(0x85ebca6b);
    h ^ (h >> 16)
}

impl Mark {
    fn level(&self) -> u32 {
        ((self.radius * 32.).log2().ceil() as i32).clamp(0, 7) as u32
    }
    fn buckets(&self, mask: u32, mut add: impl FnMut(usize)) {
        let level = self.level();
        let scale = 16. / (1 << level) as f32;
        let mut lo = ((self.center - self.radius) * scale).floor().as_ivec3();
        let mut hi = ((self.center + self.radius) * scale).floor().as_ivec3();
        // A height field only has one surface at each horizontal coordinate.
        if self.owner == 0 {
            lo.y = 0;
            hi.y = 0;
        }
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    add(HEADER + (hash(IVec3::new(x, y, z), self.owner, level) & mask) as usize);
                }
            }
        }
    }
}

fn pack(v: Vec4) -> u32 {
    u32::from_le_bytes(v.to_array().map(|v| (v * 255.).round() as u8))
}
fn build(records: &[Mark]) -> Vec<u32> {
    let buckets = (records.len() * 4).max(16).next_power_of_two();
    let mask = buckets as u32 - 1;
    let first = HEADER + buckets + 1;
    let mut table = vec![0u32; first];
    table[0] = mask;
    for entry in records {
        table[1 + (entry.owner as usize & 511)] |= 1 << entry.level();
        entry.buckets(mask, |i| table[i] += 1);
    }
    let mut total = first as u32;
    for n in &mut table[HEADER..] {
        total += *n;
        *n = total;
    }
    table.reserve(total as usize - first + records.len() * STRIDE);
    table.resize(total as usize, 0);
    for r in records {
        let offset = table.len() as u32;
        table.extend([
            r.center.x.to_bits(),
            r.center.y.to_bits(),
            r.center.z.to_bits(),
            (1. / r.radius.powi(2)).to_bits(),
            r.owner,
            r.instance,
            r.pigment,
            r.properties,
        ]);
        r.buckets(mask, |i| {
            table[i] -= 1;
            let at = table[i] as usize;
            table[at] = offset;
        });
    }
    table
}
impl Atlas {
    pub(super) fn sync(
        &mut self,
        gpu: &Gpu,
        scene: &Scene,
        poses: &HashMap<Id, Pose>,
        placed: &HashMap<Id, Placed>,
        dirty: bool,
    ) -> Result<()> {
        let visible = scene.entities.iter().filter(|e| {
            e.mesh.is_some()
                && e.scatter.as_ref().is_some_and(|s| s.stain.as_ref().is_some_and(|t| t.strength > 0.))
                && poses.get(&e.id).is_some_and(|p| p.active && p.visible)
        });
        if !dirty && self.active.iter().copied().eq(visible.clone().map(|e| e.id)) {
            return Ok(());
        }
        let mut records = Vec::new();
        let mut active = Vec::new();
        for e in visible {
            active.push(e.id);
            let Some(layer) = placed.get(&e.id) else { continue };
            let Some(mark) = &layer.settings.stain else { continue };
            let owner = if layer.surface.is_some() { e.parent } else { 0 };
            let hosts: HashMap<_, _> = placed
                .get(&owner)
                .into_iter()
                .flat_map(|p| &p.points)
                .enumerate()
                .map(|(i, p)| ([p.site.seed, p.site.key], i as u32 + 2))
                .collect();
            let pigment = pack(mark.tint.map(f32::sqrt).extend(mark.strength));
            let properties = pack(Vec4::new(mark.roughness, mark.relief, mark.feather, 0.));
            ensure!(
                records.len() + layer.points.len() <= MAX_MARKS,
                "The scene exceeds {MAX_MARKS} contact stains. Reduce density or disable tint on {}",
                e.name
            );
            for p in &layer.points {
                let mut center = p.model.w_axis.truncate();
                if owner == 0 {
                    center.y = 0.;
                }
                let instance = p.site.support.and_then(|key| hosts.get(&key)).copied().unwrap_or(0);
                let radius = (mark.radius * p.model.x_axis.truncate().length()).clamp(0.001, 4.);
                records.push(Mark { center, radius, owner, instance, pigment, properties });
            }
        }
        self.buffer = if records.is_empty() {
            None
        } else {
            let data = build(&records);
            ensure!(
                data.len() * 4 <= gpu.device.limits().max_storage_buffer_binding_size as usize,
                "Contact stains exceed the graphics device storage limit"
            );
            Some(gpu.buffer("Contact stains", w::BufferUsages::STORAGE, &data))
        };
        self.active = active;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_cells_address_their_records_including_negative_coordinates() {
        let records: Vec<_> = (0..1234)
            .map(|i| Mark {
                center: Vec3::new(i as f32 * 0.03 - 10., (i % 7) as f32 * 0.13, -(i as f32) * 0.011),
                owner: i % 4,
                instance: 0,
                radius: 0.007 + (i % 84) as f32 * 0.009,
                pigment: i,
                properties: 0,
            })
            .collect();
        let table = build(&records);
        for (i, r) in records.iter().enumerate() {
            assert_ne!(table[1 + (r.owner & 511) as usize] & (1 << r.level()), 0);
            let mut n = 0;
            r.buckets(table[0], |k| {
                let items = &table[table[k] as usize..table[k + 1] as usize];
                assert!(items.iter().any(|v| table[*v as usize + 6] == i as u32));
                n += 1;
            });
            assert!((1..=8).contains(&n));
        }
    }
}
