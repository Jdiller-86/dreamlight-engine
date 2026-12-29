//! Live render timings and offline replay analysis share the same timeline.
use super::{theme::*, *};
use crate::{
    render::GpuTimes,
    trace::{self, Clock, Frame},
};
use egui::{Align2, FontId, Key, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as ic;
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Instant,
};

#[derive(Default)]
pub(super) struct Capture {
    pub recording: bool,
    pub pending: bool,
    generation: u32,
    frames: Vec<Frame>,
    start: Option<Instant>,
    staged: Option<Frame>,
    mark: bool,
    marks: u32,
    focus: usize,
    target: u32,
    zoom: usize,
    grouped: bool,
    drag_span: Option<std::ops::Range<usize>>,
    origin: Option<Camera>,
    label: String,
    summary: Summary,
}

#[derive(Default)]
struct Summary {
    mean: f32,
    p95: f32,
    peak: usize,
    late: usize,
    marked: usize,
    gpu: usize,
}

impl Capture {
    fn start(&mut self) {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        self.generation = NEXT.fetch_add(1, Ordering::Relaxed);
        self.frames.clear();
        self.recording = true;
        self.staged = None;
        self.start = None;
        self.mark = false;
        self.marks = 0;
        self.zoom = 0;
        self.drag_span = None;
        self.focus = 0;
        self.label = "Studio".into();
        self.summary = Summary::default();
    }
    fn stop(&mut self) {
        self.recording = false;
        self.measure();
        self.focus = self.summary.peak;
    }
    fn measure(&mut self) {
        self.summary = Summary::default();
        if self.frames.is_empty() {
            return;
        }
        let times: Vec<_> = self.frames.iter().map(|f| f.ms).collect();
        let limit = self.limit();
        let s = &mut self.summary;
        s.mean = (times.iter().map(|t| *t as f64).sum::<f64>() / times.len() as f64) as f32;
        s.p95 = crate::benchmark::percentile(&times, 0.95);
        for (i, f) in self.frames.iter().enumerate() {
            s.late += usize::from(f.ms > limit);
            s.marked += usize::from(!f.checkpoint.is_empty());
            s.gpu += usize::from(f.gpu.is_some());
            if f.ms > times[s.peak] {
                s.peak = i;
            }
        }
    }
    fn limit(&self) -> f32 {
        1000. / self.target.max(1) as f32
    }
    pub fn needs_objects(&self) -> bool {
        self.recording && self.marks < 256 && (self.mark || self.frames.is_empty())
    }
    pub fn stage(&mut self, scene: &Scene, camera: &Camera, r: &Renderer, options: &Options) {
        if !self.recording {
            return;
        }
        let mut f = Frame::capture(&r.stats, &scene.name, options.quality, camera);
        f.marks = scene.impressions.len();
        f.tick = self.frames.len() as u64 + 1;
        f.clock = Clock::Live;
        if self.needs_objects() {
            f.checkpoint = if self.frames.is_empty() { "Start".into() } else { format!("Mark {}", self.marks) };
            f.attach_objects(r.geometry_costs.as_deref());
            self.mark = false;
            self.marks += 1;
        }
        self.staged = Some(f);
    }
    pub fn submit(&mut self, start: Instant) -> Option<u64> {
        let mut f = self.staged.take()?;
        f.submit = start.elapsed().as_secs_f32() * 1000.;
        f.ms = f.submit;
        let token = (u64::from(self.generation) << 32) | self.frames.len() as u64;
        self.frames.push(f);
        self.start = Some(start);
        Some(token)
    }
    pub fn advance(&mut self, now: Instant) {
        // The next begin is the first point at which we know how long
        // presentation and the event loop took. Never substitute game dt.
        if let (Some(start), Some(f)) = (self.start.take(), self.frames.last_mut()) {
            f.ms = now.duration_since(start).as_secs_f32() * 1000.;
            if self.frames.len() == trace::LIVE_LIMIT {
                self.stop();
            } else {
                self.focus = self.frames.len() - 1;
            }
        }
    }
    pub fn receive(&mut self, token: u64, t: GpuTimes) {
        if self.generation != 0
            && token >> 32 == u64::from(self.generation)
            && let Some(f) = self.frames.get_mut(token as u32 as usize)
            && f.gpu.replace(t).is_none()
        {
            self.summary.gpu += 1;
        }
    }
    fn seek(&mut self, back: bool, test: impl Fn(&Frame) -> bool) {
        let n = self.frames.len();
        for s in 1..=n {
            let i = (self.focus + if back { n - s } else { s }) % n;
            if test(&self.frames[i]) {
                self.focus = i;
                break;
            }
        }
    }
    fn visit(&mut self, camera: &mut Camera) -> Result<()> {
        let sample = self.frames.get(self.focus).context("No sample selected")?;
        let pose = sample.camera.as_ref().context("This frame has no camera")?;
        self.origin.get_or_insert_with(|| camera.clone());
        camera.clone_from(pose);
        Ok(())
    }
}

impl Editor {
    pub fn profile_selected(&self) -> Option<&trace::Frame> {
        self.trace.frames.get(self.trace.focus)
    }
    pub fn profile_frames(&self) -> &[trace::Frame] {
        &self.trace.frames
    }
    pub fn profile_ready(&self) -> bool {
        !self.trace.recording && !self.trace.pending && !self.trace.frames.is_empty()
    }
    /// Load data only. A camera jump never opens a scene named by a trace.
    pub fn load_profile(&mut self, file: &Path, tick: Option<u64>) -> Result<()> {
        ensure!(!self.trace.recording, "Finish the live capture first");
        let frames = trace::load(file)?;
        let mut next = Capture {
            target: self.trace.target,
            grouped: self.trace.grouped,
            frames,
            label: file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            origin: self.trace.origin.clone(),
            ..Default::default()
        };
        next.measure();
        next.focus = next.summary.peak;
        if let Some(tick) = tick {
            next.focus = next
                .frames
                .iter()
                .position(|f| f.tick == tick)
                .with_context(|| format!("No frame at tick {tick}"))?;
            let name = &next.frames[next.focus].scene;
            ensure!(name.is_empty() || *name == self.scene.name, "Open {name} to visit this frame");
            next.visit(&mut self.camera)?;
        }
        self.open_drawer(Drawer::Profiler);
        self.profile_page = ProfilePage::Trace;
        self.trace = next;
        Ok(())
    }
    fn toggle_profile(&mut self) {
        if self.trace.recording {
            self.trace.stop();
            self.profile_page = ProfilePage::Trace;
            self.open_drawer(Drawer::Profiler);
            self.log(format!("Recorded {} frames", self.trace.frames.len()));
        } else {
            self.trace.start();
            self.log("Profiling   ·   F7 mark objects   ·   F9 stop");
        }
    }
    pub(super) fn profile_keys(&mut self, ui: &Ui) {
        if ui.input(|i| i.key_pressed(Key::F9)) {
            self.toggle_profile();
        }
        if !self.trace.recording {
            return;
        }
        let mark = ui.input(|i| i.key_pressed(Key::F7));
        self.trace.mark |= mark;
        let screen = ui.ctx().content_rect();
        let centre =
            screen.center_top() + vec2(0., if self.game.is_some() || self.maximized { 29. } else { 100. });
        let p =
            ui.ctx().layer_painter(eg::LayerId::new(eg::Order::Foreground, eg::Id::unique("trace progress")));
        let rect = Rect::from_center_size(centre, vec2(244., 25.));
        p.rect_filled(rect, 6., VOID.gamma_multiply(0.94));
        p.circle_filled(rect.left_center() + vec2(13., 0.), 4., if mark { MINT } else { ALERT });
        p.text(
            centre + vec2(7., 0.),
            Align2::CENTER_CENTER,
            format!("{} frames    ·    F7 mark    ·    F9 stop", self.trace.frames.len()),
            FontId::proportional(12.),
            TEXT,
        );
    }
}

impl Capture {
    pub fn new() -> Self {
        Self { target: 60, grouped: true, ..Self::default() }
    }
    fn span(&self) -> std::ops::Range<usize> {
        let n = self.frames.len();
        let len = match self.zoom {
            0 => n,
            1 => 240.min(n),
            2 => 60.min(n),
            _ => 16.min(n),
        };
        let start = self.focus.saturating_sub(len / 2).min(n - len);
        start..start + len
    }
    fn plot(&mut self, ui: &mut Ui, width: f32) {
        let span = self.drag_span.clone().unwrap_or_else(|| self.span());
        let samples = &self.frames[span.clone()];
        let n = samples.len();
        let limit = self.limit();
        let peak = samples.iter().map(|f| f.ms).fold(0f32, f32::max);
        // Do not squash the complete walk to one pixel because the first
        // frame compiled a pipeline. Clipped peaks get a triangular cap.
        let top = peak.clamp(limit * 1.28, limit.max(self.summary.p95) * 1.85).min(1.0e6);
        let (rect, response) = ui.allocate_exact_size(vec2(width, 97.), Sense::click_and_drag());
        if response.drag_started() {
            self.drag_span = Some(span.clone());
        }
        if !response.dragged() {
            self.drag_span = None;
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 5., FIELD);
        let r = rect.shrink2(vec2(6., 7.));
        let y = |t: f32| r.bottom() - (t / top).clamp(0., 1.) * r.height();
        let bins = (r.width() as usize).min(n).max(1);
        let x = |i: usize| r.left() + (i as f32 + 0.5) * r.width() / bins as f32;
        let column = (r.width() / bins as f32).max(1.);
        let mut pick = None;
        let hover = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos())
            .map(|pos| (((pos.x - r.left()) / column) as usize).min(bins - 1));
        let mut gpu = vec![];
        let mut selected = r.left();
        let cut = |bin: usize| bin * n / bins;
        for i in 0..bins {
            let a = cut(i);
            let b = cut(i + 1);
            let mut index = a;
            let mut marked = false;
            for j in a..b {
                if samples[j].ms > samples[index].ms {
                    index = j;
                }
                marked |= !samples[j].checkpoint.is_empty();
            }
            let row = &samples[index];
            let here = (a..b).contains(&(self.focus - span.start));
            if here {
                selected = x(i);
            }
            if hover == Some(i) {
                pick = Some(if here { self.focus } else { span.start + index });
            }
            let col = if row.ms > limit { ALERT } else { SKY };
            let left = x(i) - column * 0.48;
            let right = left + (column * 0.96).max(1.);
            p.rect_filled(
                Rect::from_min_max(pos2(left, y(row.ms)), pos2(right, r.bottom())),
                0.,
                if here || hover == Some(i) { col } else { col.gamma_multiply(0.63) },
            );
            if row.ms > top {
                let h = pos2(x(i), rect.top() + 2.);
                p.add(eg::Shape::convex_polygon(
                    vec![h, h + vec2(4., 5.), h + vec2(-4., 5.)],
                    ALERT,
                    Stroke::NONE,
                ));
            }
            if let Some(t) = row.gpu {
                gpu.push(pos2(x(i), y(t.total)));
            }
            if marked {
                let h = pos2(x(i), r.bottom());
                p.add(eg::Shape::convex_polygon(
                    vec![h, h + vec2(4., 6.), h + vec2(-4., 6.)],
                    WARM,
                    Stroke::NONE,
                ));
            }
        }
        if gpu.len() > 1 {
            p.add(eg::Shape::line(gpu, Stroke::new(1.3, MINT)));
        }
        p.hline(r.x_range(), y(limit), Stroke::new(1., WARM));
        p.vline(selected, rect.y_range(), Stroke::new(1.5, TEXT));
        let legend = Rect::from_min_size(pos2(r.left(), r.top()), vec2(83., 18.));
        p.rect_filled(legend, 3., VOID.gamma_multiply(0.92));
        p.text(legend.center(), Align2::CENTER_CENTER, format!("{limit:.2} ms"), FontId::monospace(10.), WARM);
        if let Some(i) = pick {
            if (response.clicked() || response.dragged()) && !self.recording {
                self.focus = i;
            }
            let f = &self.frames[i];
            response.on_hover_ui(|ui| {
                ui.strong(format!("Frame {}   {}", f.tick, f.checkpoint));
                ui.label(format!("{:.2} ms   ·   {:.2} M triangles", f.ms, f.tris as f64 / 1e6));
                if let Some(t) = f.gpu {
                    ui.colored_label(MINT, format!("GPU   {:.2} ms", t.total));
                }
                if n > bins {
                    quiet(ui, "Tallest spike in this column");
                }
            });
        }
        ui.horizontal(|ui| {
            ui.colored_label(SKY, "Frame");
            ui.colored_label(MINT, "GPU");
            ui.colored_label(ALERT, "Over budget");
            if self.summary.marked > 0 {
                ui.colored_label(WARM, format!("{} marks", self.summary.marked));
            }
            right(ui, |ui| {
                quiet(ui, format!("{} – {}", samples[0].tick, samples[n - 1].tick));
            });
        });
    }
    fn controls(&mut self, ui: &mut Ui) {
        let budget = self.limit();
        let n = self.frames.len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if icon(ui, ic::CARET_LEFT, "Previous frame", false).clicked() {
                self.focus = self.focus.saturating_sub(1);
            }
            if icon(ui, ic::CARET_RIGHT, "Next frame", false).clicked() {
                self.focus = (self.focus + 1).min(n - 1);
            }
            if flat(ui, "Peak", false).clicked() {
                self.focus = self.summary.peak;
            }
            if self.summary.late > 0 {
                if icon(ui, ic::SKIP_BACK, "Previous over budget", false).clicked() {
                    self.seek(true, |f| f.ms > budget);
                }
                if flat(ui, "Next spike", false).clicked() {
                    self.seek(false, |f| f.ms > budget);
                }
            }
            if self.summary.marked > 0 && flat(ui, "Next mark", false).clicked() {
                self.seek(false, |f| !f.checkpoint.is_empty());
            }
            right(ui, |ui| {
                let choices = ["All", "240", "60", "16"];
                eg::ComboBox::from_id_salt("time span")
                    .width(60.)
                    .selected_text(choices[self.zoom])
                    .show_ui(ui, |ui| {
                        for (i, label) in choices.iter().enumerate() {
                            ui.selectable_value(&mut self.zoom, i, *label);
                        }
                    })
                    .response
                    .on_hover_text("Visible frames");
            });
        });
    }
}

fn intervals(ui: &mut Ui, f: &Frame, limit: f32) {
    let w = ui.available_width();
    ui.horizontal(|ui| {
        ui.strong(format!("Frame {}", f.tick));
        ui.colored_label(if f.ms > limit { ALERT } else { TEXT }, format!("{:.2} ms", f.ms));
        if !f.checkpoint.is_empty() {
            ui.add(eg::Label::new(eg::RichText::new(&f.checkpoint).color(WARM)).truncate());
        }
    });
    let Some(g) = f.gpu else {
        quiet(ui, "GPU timings unavailable for this frame.");
        quiet(ui, format!("CPU submission    {:.2} ms", f.submit));
        quiet(ui, format!("Renderer    {:.2} ms", f.encode));
        return;
    };
    let times = [
        ("Shadow", g.shadows, eg::Color32::from_rgb(177, 155, 236)),
        ("Geometry", g.geometry, SKY),
        ("Volume", g.volume, eg::Color32::from_rgb(132, 197, 200)),
        ("Lighting", g.lighting, WARM),
        ("Post", g.post, MINT),
    ];
    let (r, _) = ui.allocate_exact_size(vec2(w, 11.), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 3., FIELD);
    let mut x = r.left();
    for (_, ms, col) in times {
        let end = (x + ms / g.total.max(0.001) * r.width()).min(r.right());
        if end - x > 0.7 {
            p.rect_filled(Rect::from_min_max(pos2(x, r.top()), pos2(end - 0.5, r.bottom())), 1., col);
        }
        x = end;
    }
    let (r, _) = ui.allocate_exact_size(vec2(w, 107.), Sense::hover());
    let p = ui.painter();
    for (i, (pass, ms, c)) in times.into_iter().enumerate() {
        let pt = pos2(r.left() + 4., r.top() + i as f32 * 17. + 9.);
        p.circle_filled(pt, 3., c);
        p.text(pt + vec2(12., 0.), Align2::LEFT_CENTER, pass, FontId::proportional(12.5), TEXT);
        p.text(
            pos2(r.right(), pt.y),
            Align2::RIGHT_CENTER,
            format!("{ms:.2} ms"),
            FontId::monospace(11.5),
            TEXT,
        );
    }
    p.hline(r.x_range(), r.bottom() - 19., Stroke::new(1., EDGE));
    p.text(
        r.left_bottom(),
        Align2::LEFT_BOTTOM,
        format!("CPU  {:.2} ms", f.submit),
        FontId::proportional(12.),
        SUB,
    );
    p.text(
        r.right_bottom(),
        Align2::RIGHT_BOTTOM,
        format!("GPU  {:.2} ms", g.total),
        FontId::proportional(12.5),
        MINT,
    );
}
fn number(v: u64) -> String {
    if v >= 1_000_000 {
        format!("{:.2} M", v as f64 / 1e6)
    } else if v >= 1000 {
        format!("{:.1} k", v as f64 / 1000.)
    } else {
        v.to_string()
    }
}
fn ranks(ui: &mut Ui, f: &Frame, enabled: bool, grouped: bool) -> Option<Id> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.strong(format!("{} draws", f.draws));
        quiet(ui, format!("{} tris    ·    {} shadow", number(f.tris), number(f.shadows)));
    });
    if f.objects.is_empty() {
        quiet(ui, format!("Terrain   {} triangles", number(f.terrain)));
        quiet(ui, format!("{} shadow patches    ·    {} pixels", f.partial, number(f.shadow_pixels)));
        quiet(ui, format!("{} impressions    ·    {} tile uploads", f.marks, f.soil));
        if f.soil_texels > 0 {
            quiet(ui, format!("Soil   {} updated texels", number(u64::from(f.soil_texels))));
        }
        if let Some(g) = f.gpu
            && g.hidden > 0
        {
            quiet(ui, format!("Culled   {} items · {} tris", g.hidden, number(g.hidden_triangles)));
        }
        ui.add_space(5.);
        quiet(ui, "F7 records object costs during live profiling.");
        return None;
    }
    let assets;
    let rows = if grouped {
        assets = f.by_asset();
        &assets
    } else {
        &f.objects
    };
    let w = ui.available_width() - 10.;
    eg::ScrollArea::vertical().id_salt(("trace objects", grouped)).max_height(140.).show_rows(
        ui,
        18.,
        rows.len() + 1,
        |ui, range| {
            for i in range {
                let row = rows.get(i.wrapping_sub(1));
                let (r, hover) = ui.allocate_exact_size(
                    vec2(w, 18.),
                    if enabled && row.is_some() { Sense::click() } else { Sense::hover() },
                );
                let p = ui.painter();
                let col = if row.is_some() { TEXT } else { SUB };
                if hover.hovered() {
                    p.rect_filled(r, 3., BAR);
                }
                p.with_clip_rect(
                    Rect::from_min_max(r.min, pos2(r.right() - 139., r.bottom())).intersect(ui.clip_rect()),
                )
                .text(
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    row.map_or(if grouped { "Source asset" } else { "Object" }, |o| o.name.as_str()),
                    FontId::proportional(12.),
                    col,
                );
                for (offset, value) in [
                    (76., row.map_or("Camera".into(), |o| number(o.triangles()))),
                    (1., row.map_or("Shadow".into(), |o| number(o.casters()))),
                ] {
                    p.text(
                        r.right_center() - vec2(offset, 0.),
                        Align2::RIGHT_CENTER,
                        value,
                        FontId::monospace(11.),
                        col,
                    );
                }
                if let Some(o) = row {
                    if hover.clicked() {
                        picked = Some(o.id);
                    }
                    hover.on_hover_text(format!(
                        "{}   ·   {} instances\n{}\nDetail tiers   {:?}\nCascades   {:?}\nLocal shadows   {}",
                        o.name, o.instances, o.source, o.lod, o.shadows, o.local
                    ));
                }
            }
        },
    );
    picked
}

impl Editor {
    pub(super) fn trace_view_controls(&mut self, ui: &mut Ui) {
        let state = &mut self.trace;
        let Some(f) = state.frames.get(state.focus) else { return };
        if state.recording {
            ui.colored_label(ALERT, "Recording");
            return;
        }
        let same = f.scene.is_empty() || f.scene == self.scene.name;
        if ui.add_enabled_ui(same&&f.camera.is_some(),|ui|{
            flat(ui,format!("{}  Visit camera",ic::CAMERA),false)
                .on_hover_text("Use the recorded view in the current scene. Gameplay objects stay in their authored poses.").clicked()
        }).inner {
            let _=state.visit(&mut self.camera);
        }
        if state.origin.is_some() && flat(ui, "Return", false).clicked() {
            self.camera = state.origin.take().unwrap();
        }
        ui.separator();
        if flat(ui, "By object", !state.grouped).clicked() {
            state.grouped = false;
        }
        if flat(ui, "By asset", state.grouped)
            .on_hover_text("Sum object reports by source. Select a row to inspect its largest contributor.")
            .clicked()
        {
            state.grouped = true;
        }
        if ui.available_width() > 135. {
            let f = &state.frames[state.focus];
            let label =
                if !same { format!("Open {}", f.scene) } else { format!("{}   ·   {}", state.label, f.scene) };
            ui.add(eg::Label::new(eg::RichText::new(label).color(SUB)).truncate());
        }
    }
    pub(super) fn trace_ui(&mut self, ui: &mut Ui) {
        ui.set_min_height(ui.available_height());
        let mut toggle = false;
        let mut import = false;
        let mut export = false;
        let state = &mut self.trace;
        let total = state.frames.len();
        let live = state.recording;
        ui.horizontal_wrapped(|ui| {
            toggle =
                primary(ui, if live { "Stop   F9" } else { "Record   F9" }, if live { ALERT } else { MINT })
                    .on_hover_text("Start a new capture here or in Play. Replaces the current trace.")
                    .clicked();
            if live {
                if flat(ui, "Mark   F7", false).clicked() {
                    state.mark = true;
                }
                quiet(ui, format!("{total} / {} frames", trace::LIVE_LIMIT));
            } else {
                import = flat(ui, format!("{}  Open", ic::FOLDER_OPEN), false).clicked();
                if total > 0 {
                    export = ui
                        .add_enabled_ui(!state.pending, |ui| {
                            flat(ui, format!("{}  Save", ic::FLOPPY_DISK), false)
                        })
                        .inner
                        .clicked();
                }
            }
            if total > 0 {
                ui.separator();
                let old = state.target;
                eg::ComboBox::from_id_salt("frame budget")
                    .selected_text(format!("{} fps", state.target))
                    .width(88.)
                    .show_ui(ui, |ui| {
                        for n in [30, 60, 90, 120, 144, 165, 240] {
                            ui.selectable_value(&mut state.target, n, format!("{n} fps"));
                        }
                    });
                if old != state.target {
                    state.measure();
                }
                if !live {
                    ui.strong(format!("{total} frames"));
                    quiet(
                        ui,
                        format!("Mean   {:.2} ms     P95   {:.2} ms", state.summary.mean, state.summary.p95),
                    );
                    ui.colored_label(
                        if state.summary.late > 0 { ALERT } else { MINT },
                        format!("{} over budget", state.summary.late),
                    );
                    let kind = match state.frames[0].clock {
                        Clock::Live => "Live",
                        Clock::Replay => "Replay",
                    };
                    quiet(ui, kind).on_hover_text(format!(
                        "{}\nGPU samples   {} / {total}\n{}",
                        state.label,
                        state.summary.gpu,
                        if kind == "Live" {
                            "Start to next frame, including presentation"
                        } else {
                            "Synchronized offscreen game and HUD"
                        }
                    ));
                }
            }
        });
        let mut selected = None;
        if total == 0 {
            ui.add_space(14.);
            ui.strong("Record a walk or open a replay trace");
            quiet(
                ui,
                "Press F9 in Studio or Play. Mark a frame with F7 to include object costs. Press F9 again to finish.",
            );
            quiet(
                ui,
                "Open JSON lines from replay --trace. Add --costs to measure objects at each checkpoint.",
            );
        } else {
            let long = ui.available_width().max(990.) - 9.;
            let chart = (long * 0.45).max(415.);
            let middle = (long * 0.205).clamp(200., 305.);
            let right_width = long - chart - middle - 46.;
            eg::ScrollArea::both().id_salt("frame report").auto_shrink([false, false]).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(chart);
                        state.plot(ui, chart);
                        ui.add_enabled_ui(!live, |ui| state.controls(ui));
                    });
                    divider(ui);
                    let f = &state.frames[state.focus];
                    let same = f.scene.is_empty() || f.scene == self.scene.name;
                    ui.vertical(|ui| {
                        ui.set_width(middle);
                        intervals(ui, f, state.limit());
                    });
                    divider(ui);
                    ui.vertical(|ui| {
                        ui.set_width(right_width);
                        selected = ranks(ui, f, same && !live, state.grouped);
                    });
                });
                let f = &state.frames[state.focus];
                ui.horizontal(|ui| {
                    let v = f.position;
                    quiet(ui, format!("Camera    {:.2}    {:.2}    {:.2} m", v.x, v.y, v.z));
                    if let Some(q) = f.quality {
                        ui.separator();
                        quiet(ui, format!("{} × {}    {q:?}", f.size[0], f.size[1]));
                    }
                    ui.separator();
                    quiet(ui, format!("Encode   {:.2} ms    ·    {} soil marks", f.encode, f.marks));
                    ui.separator();
                    quiet(ui, format!("{} GPU samples", state.summary.gpu));
                });
            });
        }
        if toggle {
            self.toggle_profile();
        }
        if let Some(id) = selected {
            if id == crate::render::GeometryCost::DECALS {
                self.options.view =
                    if self.options.view == ViewMode::Decals { ViewMode::Lit } else { ViewMode::Decals };
            } else if id == 0 && self.scene.terrain.is_some() {
                self.select(Selection::Terrain);
            } else if self.scene.get(id).is_some() {
                self.select(Selection::Object(id));
            } else {
                self.log("This object is absent from the open scene");
            }
        }
        if import
            && let Some(file) = rfd::FileDialog::new().add_filter("Frame trace", &["jsonl"]).pick_file()
            && let Err(err) = self.load_profile(&file, None)
        {
            self.error(err);
        }
        if export
            && let Some(file) = rfd::FileDialog::new()
                .add_filter("Frame trace", &["jsonl"])
                .set_file_name("Capture.jsonl")
                .save_file()
        {
            match trace::save(&file, &self.trace.frames) {
                Ok(()) => self.log(format!("Saved {}", file.display())),
                Err(err) => self.error(err),
            }
        }
    }
}

fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(5., 158.), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), Stroke::new(1., EDGE));
}
