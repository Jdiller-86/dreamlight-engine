//! Optional GPU-ready material arrays. The key covers only the source images
//! used by this channel, their order, and the current quality preset. Cached
//! blocks are disposable accelerators, never the source of editable assets.
use super::{Channel, ImageBank, Prepared};
use crate::render::Progress;
use crate::{
    assets::{self, Maps},
    project::{self, Dependencies, root_of},
    scene::{Quality, Scene, resolve},
};
use anyhow::{Context, Result, ensure};
use block_compression::{BC7Settings, CompressionVariant, encode::compress_rgba8};
use rayon::prelude::*;
use std::sync::atomic::Ordering;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use wgpu::TextureFormat;

const CACHE: &str = ".dreamlight/blocks";
const VERSION: &[u8; 8] = b"DLBC7001";
const HEADER: u64 = 8 + 32 + 4 + 4;
const DIGEST: u64 = 32;
pub(super) const CHANNELS: [Channel; 5] =
    [Channel::Base, Channel::Normal, Channel::Surface, Channel::Emissive, Channel::Transmission];

#[derive(Default)]
pub struct CookReport {
    pub(crate) files: BTreeSet<String>,
    pub written: u32,
    pub original: u64,
    pub encoded: u64,
}

#[derive(Clone, Copy)]
struct Key(blake3::Hash);
impl Key {
    fn name(self) -> String {
        format!("{CACHE}/{}.dltex", self.0.to_hex())
    }
    fn for_array(bank: &ImageBank<'_>, maps: &[Maps], ch: Channel) -> Result<Option<Self>> {
        // A one-code error in a height map can move a relief intersection
        // by several screen pixels. Retain the uncompressed displacement
        // and the corresponding normals on blended, displaced terrain.
        if maps.iter().any(|m| !m.height.is_empty())
            && (matches!(ch, Channel::Surface) || (maps.len() > 1 && matches!(ch, Channel::Normal)))
        {
            return Ok(None);
        }
        let mut hash = blake3::Hasher::new();
        hash.update(VERSION);
        if matches!(ch, Channel::Base) {
            hash.update(b"alpha-area-1");
        }
        if matches!(ch, Channel::Transmission)
            && maps.iter().all(|m| m.translucency.is_empty() && m.transmission_mask.is_empty())
        {
            return Ok(None);
        }
        let masked = matches!(ch, Channel::Normal | Channel::Surface | Channel::Transmission)
            && maps.iter().any(|m| !m.opacity.is_empty());
        if masked {
            hash.update(b"masked-v1");
        }
        hash.update(&bank.max_edge.to_le_bytes());
        hash.update(&[ch as u8]);
        hash.update(&(maps.len() as u32).to_le_bytes());
        let mut any = false;
        for m in maps {
            let source = ch.source(m);
            // Each image occupies a fixed-size digest slot, even when absent.
            let companions: &[&str] = match ch {
                Channel::Base => &[&m.opacity],
                Channel::Normal if masked => &[&m.opacity],
                Channel::Transmission if masked => &[&m.transmission_mask, &m.opacity],
                Channel::Transmission => &[&m.transmission_mask],
                Channel::Surface => {
                    hash.update(&[m.occlusion_lift]);
                    if !masked { &[&m.ao, &m.height] } else { &[&m.ao, &m.height, &m.opacity] }
                }
                _ => &[],
            };
            for name in std::iter::once(source).chain(companions.iter().copied()) {
                if name.is_empty() {
                    hash.update(&[0; 32]);
                    continue;
                }
                any = true;
                let value = if let Some(data) = bank.embedded.get(name) {
                    blake3::hash(data)
                } else {
                    let mut image = blake3::Hasher::new();
                    image.update_reader(File::open(resolve(bank.root, name)?)?)?;
                    image.finalize()
                };
                hash.update(value.as_bytes());
            }
        }
        Ok(any.then(|| Self(hash.finalize())))
    }
}
fn block_len([w, h]: [u32; 2]) -> usize {
    (w.div_ceil(4) * h.div_ceil(4) * 16) as usize
}
pub(super) fn total_bytes(size: [u32; 2], channels: u32) -> usize {
    (0..=size[0].max(size[1]).ilog2())
        .map(|l| {
            let mip = size.map(|v| (v >> l).max(1));
            if channels == 0 { block_len(mip) } else { (mip[0] * mip[1] * channels) as usize }
        })
        .sum()
}
fn eligible(size: [u32; 2], max: u32) -> bool {
    size.iter().all(|&n| n > 0 && n <= max && n.is_multiple_of(4)) && size[0] * size[1] >= 4096
}
fn read(bank: &ImageBank<'_>, key: Key, layers: usize, ch: Channel) -> Result<Prepared> {
    let mut file = File::open(resolve(bank.root, &key.name())?)?;
    let mut header = [0; HEADER as usize];
    file.read_exact(&mut header)?;
    ensure!(&header[..8] == VERSION && &header[8..40] == key.0.as_bytes(), "Outdated material");
    let size = [40, 44].map(|i| u32::from_le_bytes(header[i..i + 4].try_into().unwrap()));
    ensure!(eligible(size, bank.max_edge), "Invalid material dimensions");
    let bytes = total_bytes(size, 0);
    ensure!(file.metadata()?.len() == HEADER + bytes as u64 * layers as u64 + DIGEST, "Unexpected block count");
    let mut hash = blake3::Hasher::new();
    hash.update(&header);
    let mut chunks = Vec::with_capacity(layers);
    for _ in 0..layers {
        let mut data = vec![0; bytes];
        file.read_exact(&mut data)?;
        hash.update(&data);
        chunks.push(data);
    }
    let mut expected = [0; 32];
    file.read_exact(&mut expected)?;
    ensure!(hash.finalize().as_bytes() == &expected, "Damaged BC7 data");
    Ok(Prepared {
        size,
        levels: size[0].max(size[1]).ilog2() + 1,
        format: if ch.srgb() { TextureFormat::Bc7RgbaUnormSrgb } else { TextureFormat::Bc7RgbaUnorm },
        chunks,
    })
}
pub(super) fn exists(root: &Path) -> bool {
    root.join(CACHE).is_dir()
}
pub(super) fn get(bank: &ImageBank<'_>, maps: &[Maps], ch: Channel) -> Option<Prepared> {
    let key = Key::for_array(bank, maps, ch).ok()??;
    read(bank, key, maps.len(), ch).ok()
}

// The last one- and two-pixel mip levels still occupy at least one complete
// 4x4 block. Repeat edge texels for the encoder, including rectangular chains.
fn encode_layer(size: [u32; 2], mut pixels: &[u8], progress: &Progress) -> Result<Vec<u8>> {
    let mut out = vec![0; total_bytes(size, 0)];
    let mut blocks = out.as_mut_slice();
    for l in 0..=size[0].max(size[1]).ilog2() {
        let [w, h] = size.map(|v| (v >> l).max(1));
        let [pw, ph] = [w, h].map(|n| n.next_multiple_of(4));
        let (mip, rest) = pixels.split_at((w * h * 4) as usize);
        pixels = rest;
        let (dst, tail) = blocks.split_at_mut((pw * ph) as usize);
        blocks = tail;
        let scratch;
        let src = if w == pw && h == ph {
            mip
        } else {
            let mut pad = vec![0; (pw * ph * 4) as usize];
            for y in 0..ph {
                for x in 0..pw {
                    let i = ((y.min(h - 1) * w + x.min(w - 1)) * 4) as usize;
                    let j = ((y * pw + x) * 4) as usize;
                    pad[j..j + 4].copy_from_slice(&mip[i..i + 4]);
                }
            }
            scratch = pad;
            &scratch[..]
        };
        let opaque = mip.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        let settings = if opaque { BC7Settings::opaque_basic() } else { BC7Settings::alpha_basic() };
        let format = CompressionVariant::BC7(settings);
        // A row of blocks takes width * 4 bytes. Limit work per worker to
        // keep large, sparse leaf atlases well balanced across the pool.
        let row = pw as usize * 4;
        dst.par_chunks_mut(row * 4).enumerate().try_for_each(|(i, chunk)| -> Result<()> {
            ensure!(!progress.cancel.load(Ordering::Relaxed), "Cancelled compression");
            let j = i * row * 16;
            compress_rgba8(format, &src[j..j + chunk.len() * 4], chunk, pw, chunk.len() as u32 / pw, pw * 4);
            Ok(())
        })?;
    }
    Ok(out)
}
fn write(bank: &ImageBank<'_>, key: Key, data: &Prepared, progress: &Progress) -> Result<()> {
    let dest = bank.root.join(key.name());
    let folder = dest.parent().unwrap();
    let base = bank.root.canonicalize()?;
    for d in [folder.parent().unwrap(), folder] {
        if !d.exists() {
            match fs::create_dir(d) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
                _ => {}
            }
        }
        ensure!(d.canonicalize()?.starts_with(&base), "External cache folder");
    }
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    let mut hash = blake3::Hasher::new();
    let mut append = |bytes: &[u8]| -> Result<()> {
        hash.update(bytes);
        file.write_all(bytes)?;
        Ok(())
    };
    append(VERSION)?;
    append(key.0.as_bytes())?;
    for length in data.size {
        append(&length.to_le_bytes())?;
    }
    for layer in &data.chunks {
        append(&encode_layer(data.size, layer, progress)?)?;
    }
    file.write_all(hash.finalize().as_bytes())?;
    file.persist(dest)?;
    Ok(())
}
impl CookReport {
    pub fn files(&self) -> &BTreeSet<String> {
        &self.files
    }
    fn add(&mut self, bank: &ImageBank<'_>, maps: &[Maps], progress: &Progress) -> Result<()> {
        for ch in CHANNELS {
            ensure!(!progress.cancel.load(Ordering::Relaxed), "Cancelled compression");
            let Some(key) = Key::for_array(bank, maps, ch)? else { continue };
            let name = key.name();
            if self.files.contains(&name) {
                continue;
            }
            let size = if let Ok(cached) = read(bank, key, maps.len(), ch) {
                cached.size
            } else {
                let data = bank.prepare_array(maps, ch)?;
                if !eligible(data.size, bank.max_edge) {
                    continue;
                }
                write(bank, key, &data, progress)?;
                self.written += 1;
                data.size
            };
            self.files.insert(name);
            progress.done.store(self.files.len(), Ordering::Relaxed);
            self.original += total_bytes(size, 4) as u64 * maps.len() as u64;
            self.encoded += total_bytes(size, 0) as u64 * maps.len() as u64;
        }
        Ok(())
    }
}
/// Precompute the exact array groupings used by the renderer without a GPU.
/// Source images remain available on adapters without hardware BC support.
pub fn cook(entry: &Path, quality: Quality) -> Result<CookReport> {
    cook_progress(entry, quality, &Progress::default())
}
pub fn cook_progress(entry: &Path, quality: Quality, progress: &Progress) -> Result<CookReport> {
    let deps = Dependencies::gather(entry)?;
    let root = root_of(entry);
    let embedded = HashMap::new();
    let bank = ImageBank { root, embedded: &embedded, max_edge: quality.texture_size() };
    let mut report = CookReport::default();
    let mut models = HashSet::new();
    let mut done = HashSet::new();
    for k in deps.files.iter().filter(|s| project::ext(s) == "dream") {
        let scene = Scene::load(&resolve(root, k)?)?;
        if let Some(t) = &scene.terrain {
            let maps = t.layers.iter().map(|p| Maps::from_path(root, p)).collect::<Result<Vec<_>>>()?;
            report.add(&bank, &maps, progress)?;
        }
        for d in scene.entities.iter().filter_map(|e| e.decal.as_ref()).filter(|d| !d.maps.is_empty()) {
            if scene.terrain.as_ref().is_some_and(|t| t.layers.contains(&d.maps)) {
                continue;
            }
            let maps = Maps::from_path(root, &d.maps)?;
            if done.insert(maps.clone()) {
                report.add(&bank, &[maps], progress)?;
            }
        }
        for mesh in scene.entities.iter().filter_map(|e| e.mesh.as_ref()) {
            for (link, local) in std::iter::once((&mesh.material, &mesh.surface))
                .chain(mesh.slots.values().map(|slot| (&slot.material, &slot.surface)))
            {
                let path = assets::read_binding(root, link, local)?.maps;
                if !path.is_empty() {
                    let maps = Maps::from_path(root, &path)?;
                    if done.insert(maps.clone()) {
                        report.add(&bank, &[maps], progress)?;
                    }
                }
            }
            if models.insert(mesh.source.clone()) {
                let model = assets::load(root, &mesh.source)?;
                let bank = ImageBank { embedded: &model.embedded, ..bank };
                for part in &model.parts {
                    let maps = &part.material.maps;
                    if done.insert(maps.clone()) {
                        report
                            .add(&bank, std::slice::from_ref(maps), progress)
                            .with_context(|| format!("Cooking {}", mesh.source))?;
                    }
                }
            }
        }
    }
    Ok(report)
}
