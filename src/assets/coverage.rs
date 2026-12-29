//! Project a triangle mesh's texture coordinates onto a coverage map. This
//! keeps the silhouette of small parts when they become a few triangles in
//! a distant model. Repeated UV islands accumulate by union, never by sum.
use super::*;
use glam::Vec2;
use std::collections::HashSet;

pub fn silhouette(file: &Path, slot: &str, channel: u32, size: u32) -> Result<image::GrayImage> {
    ensure!((16..=8192).contains(&size), "Choose a mask size between 16 and 8192");
    let root = crate::project::root_of(file);
    let name = file.file_name().and_then(|x| x.to_str()).context("Expected a model file")?;
    let (document, buffers) = gltf_buffers(root, name)?;
    let mut raster = Raster::new(size);
    let mut matched = false;
    for primitive in document.meshes().flat_map(|mesh| mesh.primitives()) {
        if !slot.is_empty() && primitive.material().name() != Some(slot) {
            continue;
        }
        ensure!(primitive.mode() == gltf::mesh::Mode::Triangles, "Only triangle meshes can be projected");
        let reader = primitive.reader(|b| Some(&buffers[b.index()]));
        let uvs = reader
            .read_tex_coords(channel)
            .with_context(|| format!("Missing TEXCOORD_{channel}"))?
            .into_f32()
            .map(Vec2::from)
            .collect::<Vec<_>>();
        ensure!(uvs.iter().all(|p| p.is_finite()), "Invalid texture coordinates");
        let indices: Vec<_> = reader
            .read_indices()
            .map(|i| i.into_u32().collect())
            .unwrap_or_else(|| (0..uvs.len() as u32).collect());
        ensure!(
            indices.len().is_multiple_of(3) && indices.iter().all(|&i| (i as usize) < uvs.len()),
            "Invalid texture triangle"
        );
        matched = true;
        for t in indices.as_chunks::<3>().0 {
            raster.triangle(t.map(|i| uvs[i as usize]));
        }
    }
    ensure!(matched, "No primitives matched material {slot:?}");
    let out = raster.resolve();
    ensure!(out.iter().any(|&p| p > 0), "No texture coordinates covered a sample inside the 0 to 1 tile");
    Ok(out)
}

const SAMPLES: [f32; 4] = [0.125, 0.375, 0.625, 0.875];

struct Raster {
    size: u32,
    samples: Vec<u16>,
    seen: HashSet<[[u32; 2]; 3]>,
}
impl Raster {
    fn new(size: u32) -> Self {
        Self { size, samples: vec![0; (size * size) as usize], seen: HashSet::new() }
    }
    fn triangle(&mut self, uv: [Vec2; 3]) {
        let [a, b, c] = uv.map(|v| v * self.size as f32);
        let area = (b - a).perp_dot(c - a);
        if !area.is_finite() || area.abs() < 1e-7 {
            return;
        }
        let start = a.min(b.min(c)).floor().clamp(Vec2::ZERO, Vec2::splat(self.size as f32)).as_uvec2();
        let end = a.max(b.max(c)).ceil().clamp(Vec2::ZERO, Vec2::splat(self.size as f32)).as_uvec2();
        // Texture patches on repeated twigs often share exact coordinates.
        // Bound the scratch set even on meshes with millions of unique faces.
        if self.seen.len() < 131072 && !self.seen.insert(uv.map(|v| [v.x.to_bits(), v.y.to_bits()])) {
            return;
        }
        let sign = area.signum();
        for y in start.y..end.y {
            for x in start.x..end.x {
                let pixel = &mut self.samples[(x + y * self.size) as usize];
                if *pixel == u16::MAX {
                    continue;
                }
                let mut mask = 0u16;
                for dy in SAMPLES {
                    for dx in SAMPLES {
                        let p = Vec2::new(x as f32 + dx, y as f32 + dy);
                        let inside = (b - a).perp_dot(p - a) * sign >= 0.
                            && (c - b).perp_dot(p - b) * sign >= 0.
                            && (a - c).perp_dot(p - c) * sign >= 0.;
                        mask = mask << 1 | u16::from(inside);
                    }
                }
                *pixel |= mask;
            }
        }
    }
    fn resolve(self) -> image::GrayImage {
        image::GrayImage::from_fn(self.size, self.size, |x, y| {
            let hit = self.samples[(x + y * self.size) as usize].count_ones();
            image::Luma([((hit * 255 + 8) / 16) as u8])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_edges_repeated_islands_and_reversed_winding() {
        let mut r = Raster::new(16);
        let half = [Vec2::ZERO, Vec2::X, Vec2::Y];
        r.triangle(half);
        r.triangle(half);
        let first = r.samples.clone();
        r.triangle([Vec2::X, Vec2::ZERO, Vec2::Y]);
        assert_eq!(r.samples, first);
        assert_eq!(first[15].count_ones(), 10);
        r.triangle([Vec2::Y, Vec2::ONE, Vec2::X]);
        assert!(r.resolve().iter().all(|&v| v == 255));
    }
    #[test]
    fn fractional_coverage_clips_to_the_first_tile() {
        let mut r = Raster::new(8);
        for tri in [
            [Vec2::new(-2., -1.), Vec2::new(0.5625, -1.), Vec2::new(0.5625, 3.)],
            [Vec2::new(-2., -1.), Vec2::new(-2., 3.), Vec2::new(0.5625, 3.)],
            [Vec2::splat(0.9); 3],
        ] {
            r.triangle(tri);
        }
        let image = r.resolve();
        assert_eq!(&image.as_raw()[..8], &[255, 255, 255, 255, 128, 0, 0, 0]);
    }
}
