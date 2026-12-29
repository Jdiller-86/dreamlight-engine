//! Preview and publication share a single GPU baker. Keep at most one job in
//! flight, coalescing edits made while the driver compiles a new pipeline.
use super::*;
use crate::{
    material::{Baker, Images},
    render::Gpu,
};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};

enum Product {
    Image(Images),
    Saved(Graph),
}
struct Reply {
    baker: Option<Baker>,
    result: Result<Product>,
    millis: f32,
}
#[derive(Default)]
pub(super) struct Preview {
    baker: Option<Baker>,
    task: Option<Receiver<Reply>>,
    bake: bool,
    images: Option<Images>,
    pub(super) tiles: HashMap<Id, eg::TextureHandle>,
    pub(super) image: Option<eg::TextureHandle>,
    pub(super) millis: f32,
    pub(super) error: Option<String>,
    pub(super) changed: bool,
}
fn upload(ctx: &eg::Context, label: &str, img: &image::RgbaImage) -> eg::TextureHandle {
    let size = [img.width() as usize, img.height() as usize];
    let pixels = eg::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    ctx.load_texture(label, pixels, eg::TextureOptions::LINEAR)
}
impl Preview {
    pub(super) fn idle(&self) -> bool {
        self.task.is_none() && !self.changed
    }
    pub(super) fn saving(&self) -> bool {
        self.bake
    }
    pub(super) fn relight(&mut self, ctx: &eg::Context, mode: Display, angle: f32, repeat: f32) {
        if let Some(data) = &self.images {
            self.image = Some(upload(ctx, "Surface review", &data.display(mode, angle, repeat)));
        }
    }
    fn poll(&mut self, ctx: &eg::Context) -> Option<Product> {
        let reply = match self.task.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                Reply { baker: None, result: Err(anyhow::anyhow!("Material worker stopped")), millis: 0. }
            }
        };
        self.task = None;
        self.baker = reply.baker;
        self.bake = false;
        self.millis = reply.millis;
        if self.changed && !matches!(reply.result, Ok(Product::Saved(_))) {
            return None;
        }
        self.error = None;
        match reply.result {
            Ok(Product::Image(mut maps)) => {
                self.tiles = maps
                    .nodes
                    .drain(..)
                    .map(|(id, pixels)| (id, upload(ctx, "Node sample", &pixels)))
                    .collect();
                Some(Product::Image(maps))
            }
            Ok(other) => Some(other),
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                None
            }
        }
    }
}

impl Workspace {
    pub(super) fn update(&mut self, ctx: &eg::Context, gpu: &Gpu, root: &Path) -> Option<Intent> {
        let publishing = self.preview.saving();
        let result = self.preview.poll(ctx);
        if publishing && !self.preview.saving() && self.preview.error.is_some() {
            self.after = None;
        }
        match result {
            Some(Product::Saved(graph)) => {
                self.saved = Some(graph);
                self.wrote = true;
                self.notice =
                    format!("Baked {} × {} in {:.0} ms", self.graph.side, self.graph.side, self.preview.millis);
                self.preview.changed = true;
                if self.after.is_some() {
                    return self.after.take();
                }
            }
            Some(Product::Image(image)) => {
                self.preview.images = Some(image);
                self.preview.relight(ctx, self.mode, self.angle, self.repeat);
            }
            None => {}
        }
        if self.preview.task.is_none() && (self.publish || self.preview.changed) {
            let graph = self.graph.clone();
            let root = root.to_path_buf();
            let key = self.key.clone();
            let bake = std::mem::take(&mut self.publish);
            let solo = self.solo;
            let side = graph.side.min(self.resolution);
            let mut baker = self.preview.baker.take();
            let gpu = gpu.clone();
            let (tx, rx) = mpsc::channel();
            let wake = ctx.clone();
            let worker = std::thread::Builder::new().name("Surface baker".into()).spawn(move || {
                let start = Instant::now();
                let result = (|| {
                    let b = match &mut baker {
                        Some(b) => b,
                        None => baker.insert(Baker::new(&gpu)?),
                    };
                    if bake {
                        Document::publish(b, &root, &key, &graph)?;
                        Ok(Product::Saved(graph))
                    } else {
                        Ok(Product::Image(b.inspect(&root, &key, &graph, solo, side)?))
                    }
                })();
                let millis = start.elapsed().as_secs_f32() * 1000.;
                let _ = tx.send(Reply { baker, result, millis });
                wake.request_repaint();
            });
            self.preview.changed = false;
            match worker {
                Ok(_) => {
                    self.preview.task = Some(rx);
                    self.preview.bake = bake;
                }
                Err(e) => {
                    self.preview.error = Some(e.to_string());
                    self.after = None;
                }
            }
        }
        None
    }
}
