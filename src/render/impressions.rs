//! Sparse, world-locked height and pressure pages. A moving camera changes
//! the indirection table, never the texel grid or the original stroke data.
use super::{Gpu, Resources, world::DrawList};
use crate::{
    geometry::Bounds,
    scene::{Imprint, Scene},
    terrain::{
        Field,
        pressure::{Area, EXTENT, Stamp, bearing_patch, patch},
    },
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
    bearing: Option<(w::Texture, w::TextureView)>,
    layers: Vec<Option<(IVec2, Page)>>,
}

impl Cache {
    fn new(gpu: &Gpu, num: usize) -> Self {
        // Two rows of active tiles (8.4 MiB) let a stride sequence land
        // on new pages without reallocating the texture during the walk.
        let layers = num.next_power_of_two().clamp(2 * SIDE as usize, 255);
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
            usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST | w::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&w::TextureViewDescriptor {
            dimension: Some(w::TextureViewDimension::D2Array),
            ..Default::default()
        });
        Self { view, texture, bearing: None, layers: vec![None; layers] }
    }
    fn add_bearing(&mut self, gpu: &Gpu) {
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: Some("Rigid support planes"),
            size: self.texture.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Rg8Unorm,
            usage: self.texture.usage(),
            view_formats: &[],
        });
        let view = texture.create_view(&w::TextureViewDescriptor {
            dimension: Some(w::TextureViewDimension::D2Array),
            ..Default::default()
        });
        self.bearing = Some((texture, view));
    }
    /// Copy the existing array on growth. A new footprint must never
    /// rerasterize every other set of tracks in the neighbourhood.
    fn reserve(&mut self, gpu: &Gpu, count: usize) {
        if count <= self.layers.len() {
            return;
        }
        let mut expanded = Cache::new(gpu, count);
        let mut copy = gpu
            .device
            .create_command_encoder(&w::CommandEncoderDescriptor { label: Some("Keep pressure pages") });
        copy.copy_texture_to_texture(
            self.texture.as_image_copy(),
            expanded.texture.as_image_copy(),
            self.texture.size(),
        );
        if let Some((old, _)) = &self.bearing {
            expanded.add_bearing(gpu);
            let (new, _) = expanded.bearing.as_ref().unwrap();
            copy.copy_texture_to_texture(old.as_image_copy(), new.as_image_copy(), old.size());
        }
        gpu.queue.submit([copy.finish()]);
        for (src, dst) in self.layers.drain(..).zip(&mut expanded.layers) {
            *dst = src;
        }
        *self = expanded;
    }
    fn upload(&self, gpu: &Gpu, i: usize, area: Area, field: &Field) {
        let (key, marks) = self.layers[i].as_ref().unwrap();
        let pixels = if area == Area::FULL {
            // Fresh or reassigned layer. Avoid evaluating all the blank
            // pixels around a boot or a pad, but reset their storage.
            let mut page = vec![[128, 128, 128, 0]; EXTENT * EXTENT];
            if let Some(region) = Area::changes(*key, &[], marks) {
                let width = region.size().x as usize;
                let bytes = patch(*key, marks, region);
                for (row, source) in bytes.chunks_exact(width).enumerate() {
                    let start = (region.lo.y as usize + row) * EXTENT + region.lo.x as usize;
                    page[start..start + width].copy_from_slice(source);
                }
            }
            page
        } else {
            patch(*key, marks, area)
        };
        let size = area.size();
        if let Some((texture, _)) = &self.bearing {
            let layer = bearing_patch(*key, marks, area, field);
            gpu.queue.write_texture(
                w::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: w::Origin3d { x: area.lo.x, y: area.lo.y, z: i as u32 },
                    aspect: w::TextureAspect::All,
                },
                bytemuck::cast_slice(&layer),
                w::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.x * 2), rows_per_image: None },
                w::Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
            );
        }
        gpu.queue.write_texture(
            w::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: w::Origin3d { x: area.lo.x, y: area.lo.y, z: i as u32 },
                aspect: w::TextureAspect::All,
            },
            bytemuck::cast_slice(&pixels),
            w::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.x * 4), rows_per_image: None },
            w::Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
        );
    }
}
#[derive(Clone, Copy, Default)]
pub(super) enum Change {
    #[default]
    None,
    Local(Bounds),
    Global,
}
impl Change {
    fn marks(res: &Resources, scene: &Scene, field: &Field, old: &[Imprint], new: &[Imprint]) -> Self {
        match res.pressure_bounds(scene, field, old, new) {
            Some(region) if region.min.is_finite() => Self::Local(region),
            Some(_) => Self::None,
            None => Self::Global,
        }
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
    texels: u32,
}
fn visible_tile(p: IVec2) -> bool {
    // The outer four corners cannot affect the seven-metre shading radius,
    // even with the eye in the corner of the central tile.
    p.min_element() >= 0
        && p.max_element() < SIDE
        && (p.as_vec2() - Vec2::splat(8.)).length_squared() < 8.6 * 8.6
}
impl SoilCache {
    /// Changes to the page bindings alone do not invalidate cached shadows.
    pub fn update(
        &mut self,
        gpu: &Gpu,
        scene: &Scene,
        eye: glam::Vec3,
        res: &Resources,
        baking: bool,
        extra: &[Imprint],
    ) -> Change {
        self.uploads = 0;
        self.texels = 0;
        // Bring the atlas into residency while the scene loads. On some
        // drivers first binding clears all layers, even for a single pad.
        if !baking && scene.soil.footsteps && res.field.as_ref().is_some_and(|f| f.spec.detail.geometry) {
            self.cache.get_or_insert_with(|| Cache::new(gpu, 1));
        }
        let Some(field) = res.field.as_ref().filter(|f| f.spec.detail.geometry && !baking) else {
            let change = if self.used > 0 { Change::Global } else { Change::None };
            self.used = 0;
            self.last.clear();
            return change;
        };
        let depths = std::array::from_fn(|i| scene.soil.layers[i].sink);
        let origin = eye.xz().floor().as_ivec2() - IVec2::splat(SIDE / 2);
        let changed_surface = self.revision != res.terrain_revision;
        let global = changed_surface || self.depths != depths;
        let changed = !self.last.iter().eq(scene.impressions.iter().chain(extra));
        if !changed && !global && self.origin == origin {
            return Change::None;
        }
        let update = if changed {
            let mut marks = Vec::with_capacity(scene.impressions.len() + extra.len());
            marks.extend_from_slice(&scene.impressions);
            marks.extend_from_slice(extra);
            let update =
                if global { Change::Global } else { Change::marks(res, scene, field, &self.last, &marks) };
            self.last = marks;
            update
        } else if global && !self.last.is_empty() {
            Change::Global
        } else {
            Change::None
        };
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
            return update;
        }
        let cache = self.cache.get_or_insert_with(|| Cache::new(gpu, wanted.len()));
        cache.reserve(gpu, wanted.len());
        if cache.bearing.is_none() && self.last.iter().any(|m| m.bearing.is_some()) {
            cache.add_bearing(gpu);
            cache.layers.fill(None);
        }
        if changed_surface && cache.bearing.is_some() {
            // Targets are relative to the control field. Reproject them after sculpting.
            cache.layers.fill(None);
        }
        let set = |table: &mut [[u32; 4]; 16], key: IVec2, i: usize| {
            let p = (key - origin).as_uvec2();
            table[p.y as usize][(p.x / 4) as usize] |= (i as u32 + 1) << ((p.x % 4) * 8);
        };
        let mut free = vec![];
        let mut dirty = vec![];
        for (i, slot) in cache.layers.iter_mut().enumerate() {
            if let Some((key, old)) = slot
                && let Some(marks) = wanted.remove(key)
            {
                set(&mut self.table, *key, i);
                if let Some(area) = Area::changes(*key, old, &marks) {
                    dirty.push((i, area));
                }
                *old = marks;
            } else {
                // Inactive layers remain valid until reused. Panning back
                // to the same tile can restore its binding for free.
                free.push(i);
            }
        }
        for (key, marks) in wanted {
            let i = free.pop().expect("The cache must fit the visible neighbourhood");
            set(&mut self.table, key, i);
            cache.layers[i] = Some((key, marks));
            dirty.push((i, Area::FULL));
        }
        self.uploads = dirty.len() as u32;
        self.texels = dirty.iter().map(|&(_, area)| area.size().element_product()).sum();
        if self.texels < 100_000 {
            for (i, area) in dirty {
                cache.upload(gpu, i, area, field);
            }
        } else {
            dirty.par_iter().for_each(|&(i, area)| cache.upload(gpu, i, area, field));
        }
        update
    }
    pub fn submit(&self, queue: &mut DrawList) {
        if let Some(cache) = &self.cache {
            queue.stats.soil_bytes = cache.layers.len() as u64 * PAGE_BYTES;
            if let Some((_, view)) = &cache.bearing {
                queue.stats.soil_bytes += cache.layers.len() as u64 * PAGE_BYTES / 2;
                queue.bearing = Some(view.clone());
            }
            if queue.ground.is_some() {
                queue.impressions = Some((cache.view.clone(), self.origin, self.table));
                queue.stats.soil_pages = self.used;
                queue.stats.soil_uploads = self.uploads;
                queue.stats.soil_texels = self.texels;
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
