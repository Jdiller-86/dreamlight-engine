//! Studio export jobs snapshot the current edit, including unsaved changes.
use super::{theme::*, *};
use crate::capture::{self, Progress, Settings};
use eg::{DragValue, Ui};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct MoviePanel {
    pub open: bool,
    settings: Settings,
    stills: bool,
    partial: bool,
    job: Option<Job>,
    saved: Option<PathBuf>,
}
struct Job {
    total: u32,
    progress: Progress,
    output: PathBuf,
    result: Receiver<Result<u32>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.progress.stop();
    }
}

impl Editor {
    pub fn record(&mut self, settings: Settings) -> Result<()> {
        ensure!(self.movie.job.is_none(), "A sequence is already being recorded");
        self.scene.validate()?;
        let total = settings.frames(&self.scene)?;
        let output = settings.output.clone();
        let world = self.scene.clone();
        let root = self.root().to_owned();
        let (send, result) = mpsc::channel();
        let progress = Progress::default();
        let work = progress.clone();
        std::thread::Builder::new().name("Dreamlight recorder".into()).spawn(move || {
            let _ = send.send(capture::record(&world, &root, &settings, &work));
        })?;
        self.movie.job = Some(Job { total, output, progress, result });
        self.movie.saved = None;
        self.log(format!("Recording {total} frames"));
        Ok(())
    }
    pub fn recording_progress(&self) -> Option<(u32, u32)> {
        self.movie.job.as_ref().map(|job| (job.progress.current(), job.total))
    }
    pub fn cancel_recording(&self) {
        if let Some(job) = &self.movie.job {
            job.progress.stop();
        }
    }
    pub(super) fn poll_movie(&mut self, ui: &mut Ui) {
        let Some(job) = &self.movie.job else { return };
        let res = match job.result.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Movie renderer stopped")),
            Err(TryRecvError::Empty) => {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(80));
                return;
            }
        };
        let job = self.movie.job.take().unwrap();
        match res {
            Ok(count) => {
                self.log(format!("Saved {count} frames to {}", job.output.display()));
                self.movie.saved = Some(job.output.clone());
            }
            Err(_) if job.progress.cancelled() => self.log("Movie export cancelled"),
            Err(e) => self.error(e),
        }
    }
    pub(super) fn movie_panel(&mut self, ui: &mut Ui) {
        if !self.movie.open {
            return;
        }
        let active = self.recording_progress();
        let s = &mut self.movie.settings;
        let mut queue = None;
        eg::Window::new("Export movie")
            .open(&mut self.movie.open)
            .resizable(false)
            .collapsible(false)
            .default_width(356.)
            .anchor(eg::Align2::CENTER_CENTER, eg::Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                if let Some((i, total)) = active {
                    let job = self.movie.job.as_ref().unwrap();
                    heading(ui, "Recording in the background");
                    quiet(ui, job.output.display().to_string());
                    let status = if job.progress.cancelled() {
                        "Cancelling…".to_owned()
                    } else if i == total {
                        "Finishing…".to_owned()
                    } else {
                        format!("{i} of {total} frames")
                    };
                    ui.add(eg::ProgressBar::new(i as f32 / total as f32).text(status));
                    if ui.button("Cancel recording").clicked() {
                        job.progress.stop();
                    }
                    return;
                }
                s.sequence = self.sequencer.index;
                let Some(seq) = self.scene.sequences.get(s.sequence) else {
                    quiet(ui, "Select a sequence to export.");
                    return;
                };
                ui.horizontal(|ui| {
                    heading(ui, &seq.name);
                    quiet(ui, format!("   {:.2} s", seq.duration));
                });
                line(ui);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.movie.stills, false, "H.264 + AAC");
                    ui.selectable_value(&mut self.movie.stills, true, "PNG + WAV");
                });
                quiet(
                    ui,
                    if self.movie.stills {
                        "Numbered frames in a new folder."
                    } else {
                        "MP4 encoding uses FFmpeg on your PATH."
                    },
                );
                ui.add_space(5.);
                ui.horizontal(|ui| {
                    for (label, size) in [
                        ("720p", [1280, 720]),
                        ("1080p", [1920, 1080]),
                        ("1440p", [2560, 1440]),
                        ("4K", [3840, 2160]),
                    ] {
                        ui.selectable_value(&mut s.size, size, label);
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(DragValue::new(&mut s.size[0]).range(8..=8192).speed(2.));
                    quiet(ui, "×");
                    ui.add(DragValue::new(&mut s.size[1]).range(8..=8192).speed(2.));
                    ui.add(DragValue::new(&mut s.fps).range(1..=240).suffix(" fps"));
                });
                combo(ui, "Quality", &mut s.quality, Quality::ALL);
                ui.horizontal(|ui| {
                    quiet(ui, "Temporal samples");
                    ui.add(DragValue::new(&mut s.samples).range(1..=64));
                    if !self.movie.stills {
                        quiet(ui, "CRF");
                        ui.add(DragValue::new(&mut s.crf).range(0..=51))
                            .on_hover_text("Lower values retain more detail");
                    }
                });
                ui.checkbox(&mut s.audio, "Mix ambience and sound markers");
                ui.checkbox(&mut self.movie.partial, "Use a subrange");
                if self.movie.partial {
                    ui.horizontal(|ui| {
                        let upper = seq.duration;
                        ui.add(DragValue::new(&mut s.start).speed(0.01).range(0.0..=upper).suffix(" s"));
                        quiet(ui, "to");
                        ui.add(
                            DragValue::new(s.end.get_or_insert(upper))
                                .speed(0.01)
                                .range(0.0..=upper)
                                .suffix(" s"),
                        );
                    });
                } else {
                    s.start = 0.;
                    s.end = None;
                }
                line(ui);
                if let Some(p) = &self.movie.saved {
                    ui.colored_label(MINT, "Saved");
                    quiet(ui, p.display().to_string());
                }
                if primary(ui, "Choose destination…", MINT).clicked() {
                    let name = seq.name.replace(|c: char| !c.is_alphanumeric() && c != '-' && c != ' ', "_");
                    let dialog = rfd::FileDialog::new().set_title("Save sequence");
                    let path = if self.movie.stills {
                        dialog.set_file_name(&name).save_file()
                    } else {
                        dialog.set_file_name(format!("{name}.mp4")).add_filter("MP4", &["mp4"]).save_file()
                    };
                    if let Some(path) = path {
                        s.output = path;
                        queue = Some(s.clone());
                    }
                }
            });
        if let Some(job) = queue
            && let Err(e) = self.record(job)
        {
            self.error(e);
        }
    }
}

impl Editor {
    pub fn seek(&mut self, index: usize, time: f32) -> Result<()> {
        let seq = self.scene.sequences.get(index).context("Select an existing sequence")?;
        self.sequencer =
            Sequencer { index, time: time.clamp(0., seq.duration), scrub: true, ..Default::default() };
        self.open_drawer(Drawer::Timeline);
        Ok(())
    }
    pub fn show_recording(&mut self) {
        self.movie.open = true;
    }
}
