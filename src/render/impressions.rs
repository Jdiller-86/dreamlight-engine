//! Sparse, world-locked height and pressure pages. A moving camera changes
//! the indirection table, never the texel grid or the original stroke data.
use super::{Gpu, Resources, world::DrawList};
use crate::{
    scene::{Imprint, Scene},
    terrain::pressure::{EXTENT, Stamp, raster},
};
use glam::{IVec2, Vec2, Vec3Swizzles};
use rayon::prelude::*;
use std::collections::HashMap;
use wgpu as w;

const SIDE: i32 = 16;
const PAGE_BYTES: u64 = (EXTENT * EXTENT * 4) as u64;
type Page = Vec<Stamp>;
struct Cache {
    texture: w::Texture,
    view: w::TextureView,
    layers: Vec<Option<(IVec2, Page)>>,
}

impl Cache {
    fn new(gpu: &Gpu, num: usize) -> Self {
        let layers = num.next_power_of_two().clamp(8, 255);
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: Some("Local ground response"),
            size: w::Extent3d {
                width: EXTENT as u32,
                height: EXTENT as u32,
                depth_or_array_layers: layers as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Rgba8Unorm,
            usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&w::TextureViewDescriptor {
            dimension: Some(w::TextureViewDimension::D2Array),
            ..Default::default()
        });
        Self { view, texture, layers: vec![None; layers] }
    }
    fn upload(&self, gpu: &Gpu, i: usize) {
        let (key, marks) = self.layers[i].as_ref().unwrap();
        let pixels = raster(*key, marks);
        gpu.queue.write_texture(
            w::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: w::Origin3d { x: 0, y: 0, z: i as u32 },
                aspect: w::TextureAspect::All,
            },
            bytemuck::cast_slice(&pixels),
            w::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(EXTENT as u32 * 4),
                rows_per_image: None,
            },
            w::Extent3d { width: EXTENT as u32, height: EXTENT as u32, depth_or_array_layers: 1 },
        );
    }
}
#[derive(Default)]
pub(super) struct SoilCache {
    cache: Option<Cache>,
    origin: IVec2,
    revision: u64,
    last: Vec<Imprint>,
    depths: [f32; 4],
    table: [[u32; 4]; 16],
    used: u32,
    uploads: u32,
}
fn visible_tile(p: IVec2) -> bool {
    // The outer four corners cannot affect the seven-metre shading radius,
    // even with the eye in the corner of the central tile.
    p.min_element() >= 0
        && p.max_element() < SIDE
        && (p.as_vec2() - Vec2::splat(8.)).length_squared() < 8.6 * 8.6
}
impl SoilCache {
    /// Returns true only when the deformation has changed. A small camera
    /// translation updates page bindings without invalidating static shadows.
    pub fn update(
        &mut self,
        gpu: &Gpu,
        scene: &Scene,
        eye: glam::Vec3,
        res: &Resources,
        baking: bool,
        extra: &[Imprint],
    ) -> bool {
        self.uploads = 0;
        let Some(field) = res.field.as_ref().filter(|f| {
            f.spec.detail.geometry && !baking && (!scene.impressions.is_empty() || !extra.is_empty())
        }) else {
            let changed = self.used > 0;
            self.used = 0;
            self.last.clear();
            return changed;
        };
        let depths = std::array::from_fn(|i| scene.soil.layers[i].sink);
        let origin = eye.xz().floor().as_ivec2() - IVec2::splat(SIDE / 2);
        let changed = !self.last.iter().eq(scene.impressions.iter().chain(extra))
            || self.revision != res.terrain_revision
            || self.depths != depths;
        if !changed && self.origin == origin {
            return false;
        }
        self.last.clone_from(&scene.impressions);
        self.last.extend_from_slice(extra);
        self.depths = depths;
        self.origin = origin;
        self.revision = res.terrain_revision;
        self.table = Default::default();
        let mut wanted = HashMap::<IVec2, Page>::new();
        for mark in &self.last {
            if (mark.center - origin.as_vec2() - Vec2::splat(8.)).abs().max_element() > 9.5 {
                continue;
            }
            let Some(stamp) = Stamp::on(mark, field, &scene.soil) else { continue };
            let low = (mark.center - stamp.radius()).floor().as_ivec2();
            let high = (mark.center + stamp.radius()).floor().as_ivec2();
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let k = IVec2::new(x, y);
                    if visible_tile(k - origin) {
                        wanted.entry(k).or_default().push(stamp.clone());
                    }
                }
            }
        }
        self.used = wanted.len() as u32;
        if self.used == 0 {
            return changed;
        }
        if self.cache.as_ref().is_none_or(|c| c.layers.len() < wanted.len()) {
            self.cache = Some(Cache::new(gpu, wanted.len()));
        }
        let cache = self.cache.as_mut().unwrap();
        let set = |table: &mut [[u32; 4]; 16], key: IVec2, i: usize| {
            let p = (key - origin).as_uvec2();
            table[p.y as usize][(p.x / 4) as usize] |= (i as u32 + 1) << ((p.x % 4) * 8);
        };
        let mut free = vec![];
        for (i, slot) in cache.layers.iter_mut().enumerate() {
            if let Some((key, old)) = slot
                && wanted.get(key) == Some(old)
            {
                set(&mut self.table, *key, i);
                wanted.remove(key);
            } else {
                *slot = None;
                free.push(i);
            }
        }
        let mut dirty = vec![];
        for (key, marks) in wanted {
            let i = free.pop().expect("The cache must fit the visible neighbourhood");
            set(&mut self.table, key, i);
            cache.layers[i] = Some((key, marks));
            dirty.push(i);
        }
        self.uploads = dirty.len() as u32;
        dirty.par_iter().for_each(|&i| cache.upload(gpu, i));
        changed
    }
    pub fn submit(&self, queue: &mut DrawList) {
        if let Some(cache) = &self.cache {
            queue.stats.soil_bytes = cache.layers.len() as u64 * PAGE_BYTES;
            if self.used > 0 && queue.ground.is_some() {
                queue.impressions = Some((cache.view.clone(), self.origin, self.table));
                queue.stats.soil_pages = self.used;
                queue.stats.soil_uploads = self.uploads;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_visible_tile_has_a_nonzero_representable_page_number() {
        let mut n = 0;
        for z in -2..=17 {
            for x in -2..=17 {
                let q = IVec2::new(x, z);
                if visible_tile(q) {
                    n += 1;
                }
                let d = (q.as_vec2() - Vec2::splat(8.)).abs();
                if (d - Vec2::ONE).max(Vec2::ZERO).length() < 7. {
                    assert!(visible_tile(q));
                }
            }
        }
        assert!(n <= 255);
    }
}
