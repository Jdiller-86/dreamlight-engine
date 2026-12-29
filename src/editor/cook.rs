//! Material residency and asynchronous building of optional BC7 textures.
use super::{theme::*, *};
use crate::render::{self, Progress};
use std::sync::{
    atomic::Ordering,
    mpsc::{self, Receiver, TryRecvError},
};

pub(super) struct Job {
    progress: Progress,
    quality: Quality,
    result: Receiver<Result<Summary>>,
}
pub(super) struct Summary {
    quality: Quality,
    written: u32,
    count: usize,
    saved: u64,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

impl Editor {
    pub fn start_cook(&mut self) -> Result<()> {
        ensure!(self.cook_job.is_none(), "Material compression is already in progress");
        // Keep the editable document and undo history intact. Give the worker
        // an immutable input with the same relative references as the project.
        let snapshot = tempfile::Builder::new().prefix(".cook-").suffix(".dream").tempfile_in(self.root())?;
        fs::write(snapshot.path(), self.scene.encode()?)?;
        let quality = self.options.quality;
        let (send, result) = mpsc::channel();
        let progress = Progress::default();
        let state = progress.clone();
        std::thread::Builder::new().name("Dreamlight material cook".into()).spawn(move || {
            // Leave interactive editing, simulation and rendering some CPU headroom.
            let threads = std::thread::available_parallelism().map_or(2, usize::from).div_ceil(2);
            let answer = (|| -> Result<_> {
                let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build()?;
                let report = pool.install(|| render::cook_progress(snapshot.path(), quality, &state))?;
                Ok(Summary {
                    quality,
                    written: report.written,
                    count: report.files.len(),
                    saved: report.original.saturating_sub(report.encoded),
                })
            })();
            let _ = send.send(answer);
        })?;
        self.cook_job = Some(Job { progress, quality, result });
        self.cooked = None;
        self.log(format!("Preparing {quality:?} textures"));
        Ok(())
    }
    pub fn cook_progress(&self) -> Option<usize> {
        self.cook_job.as_ref().map(|j| j.progress.current())
    }
    pub fn cancel_cook(&self) {
        if let Some(j) = &self.cook_job {
            j.progress.stop()
        }
    }
    pub(super) fn poll_cook(&mut self) {
        let Some(job) = &self.cook_job else { return };
        let answer = match job.result.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Texture worker stopped")),
        };
        let stopped = job.progress.cancel.load(Ordering::Relaxed);
        self.cook_job = None;
        if stopped {
            self.log("Stopped texture compression");
            return;
        }
        match answer {
            Err(e) => self.error(e),
            Ok(summary) => {
                self.log(format!(
                    "{:?} textures ready · {} new, {} reused · reload to apply",
                    summary.quality,
                    summary.written,
                    summary.count.saturating_sub(summary.written as usize)
                ));
                self.cooked = Some(summary);
            }
        }
    }
    pub(super) fn texture_costs(&mut self, ui: &mut eg::Ui, r: &Renderer) {
        let supported = r.gpu.device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let mut rows: Vec<_> = r.resources.texture_costs.iter().collect();
        rows.sort_by_key(|t| std::cmp::Reverse(t.bytes));
        let saved = rows.iter().map(|t| t.original.saturating_sub(t.bytes)).sum::<u64>();
        let bc = rows.iter().filter(|t| t.compressed).count();
        let mib = |n: u64| n as f64 / 1048576.;
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("{:.1} MiB", mib(r.stats.textures)))
                .on_hover_text("Material textures including mip levels and array slices");
            quiet(ui, format!("{bc} BC7 arrays   ·   {:.1} MiB saved", mib(saved)));
            ui.separator();
            if let Some(job) = &self.cook_job {
                ui.spinner();
                quiet(ui, format!("{:?}   ·   {} ready", job.quality, job.progress.current()));
                if flat(ui, "Cancel", false).clicked() {
                    self.cancel_cook();
                }
            } else {
                let cook = primary(ui, format!("Cook {:?}", self.options.quality), MINT)
                    .on_hover_text("Reuse unchanged textures and keep all source files.");
                if cook.clicked()
                    && let Err(e) = self.start_cook()
                {
                    self.error(e);
                }
                if let Some(s) = &self.cooked {
                    quiet(ui, format!("{:?} ready   ·   {:.1} MiB smaller", s.quality, mib(s.saved)));
                }
            }
            if supported {
                let mut blocks = r.resources.use_blocks;
                let check = ui
                    .checkbox(&mut blocks, "Use BC7")
                    .on_hover_text("Reload with available BC7 arrays or original images");
                if check.changed() {
                    self.request(Command::UseBlocks(blocks));
                } else if flat(ui, "Reload", false).on_hover_text("Apply new arrays").clicked() {
                    self.request(Command::Reload);
                }
            } else {
                quiet(ui, "This GPU uses source images");
            }
        });
        if rows.is_empty() {
            quiet(ui, "No material images in this view");
            return;
        }
        let peak = rows.iter().map(|r| r.original).max().unwrap_or(1).max(1) as f32;
        let size = (ui.available_width() - 715.).clamp(260., 880.);
        eg::ScrollArea::both().id_salt("resident textures").show(ui, |ui| {
            eg::Grid::new("material rows").striped(true).spacing(eg::vec2(17., 5.)).show(ui, |ui| {
                for title in ["Map", "Pixels", "Layers", "Mips", "Format", "Memory", "Before / after", "Source"]
                {
                    quiet(ui, title);
                }
                ui.end_row();
                for row in rows {
                    ui.label(row.kind);
                    ui.monospace(format!("{} × {}", row.size[0], row.size[1]));
                    ui.monospace(row.layers.to_string());
                    ui.monospace(row.levels.to_string());
                    if row.compressed {
                        ui.colored_label(MINT, "BC7");
                    } else {
                        quiet(ui, "RGBA8");
                    }
                    ui.colored_label(SKY, format!("{:.2} MiB", mib(row.bytes)));
                    ui.horizontal(|ui| {
                        let (rect, reply) = ui.allocate_exact_size(eg::vec2(121., 8.), eg::Sense::hover());
                        let width = |total: u64| {
                            Rect::from_min_size(
                                rect.min,
                                eg::vec2(rect.width() * total as f32 / peak, rect.height()),
                            )
                        };
                        ui.painter().rect_filled(rect, 2., FIELD);
                        ui.painter().rect_filled(width(row.original), 2., EDGE);
                        ui.painter().rect_filled(width(row.bytes), 2., if row.compressed { MINT } else { SKY });
                        reply.on_hover_text(format!("RGBA8  {:.2} MiB", mib(row.original)));
                        quiet(
                            ui,
                            format!("{}%", (100. * row.bytes as f64 / row.original as f64).round() as u32),
                        );
                    });
                    let label = row.source.replace("assets/", "");
                    ui.allocate_ui_with_layout(
                        eg::vec2(size, 17.),
                        eg::Layout::left_to_right(eg::Align::Center),
                        |ui| {
                            ui.add(eg::Label::new(label).truncate()).on_hover_text(&row.source);
                        },
                    );
                    ui.end_row();
                }
            });
        });
    }
}
