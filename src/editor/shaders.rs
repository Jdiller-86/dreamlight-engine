//! Shader experiments live outside the scene. Players never load a project's WGSL.
use super::{Renderer, theme::*};
use crate::render::shaders::{FILES, ShaderSet};
use anyhow::Result;
use egui::{self as eg, Color32 as Color, FontId, RichText as Rich, ScrollArea, Ui, pos2, vec2};
use egui_phosphor::regular as ic;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) struct Panel {
    source: ShaderSet,
    saved: ShaderSet,
    live: ShaderSet,
    file: usize,
    folder: Option<PathBuf>,
    watch: bool,
    next_read: Option<Instant>,
    error: Option<String>,
    export_error: Option<String>,
    jump: Option<usize>,
    discard: bool,
    revision: u64,
    elapsed: Option<u128>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            source: Default::default(),
            saved: Default::default(),
            live: Default::default(),
            file: 3,
            folder: None,
            watch: false,
            next_read: None,
            error: None,
            export_error: None,
            jump: None,
            discard: false,
            revision: 0,
            elapsed: None,
        }
    }
}
impl Panel {
    pub(super) fn dirty(&self) -> bool {
        self.source != self.saved
    }
    fn replace(&mut self, source: ShaderSet) {
        self.source = source;
        self.saved = self.source.clone();
        self.error = None;
        self.export_error = None;
        self.discard = false;
        self.jump = None;
        self.revision += 1;
    }
    fn apply(&mut self, r: &mut Renderer) {
        let time = Instant::now();
        match r.install_shaders(&self.source) {
            Ok(()) => {
                self.live = self.source.clone();
                self.error = None;
                self.elapsed = Some(time.elapsed().as_millis());
            }
            Err(e) => {
                let err = format!("{e:#}");
                if let Some((file, line)) = diagnostic(&err) {
                    self.file = file;
                    self.jump = Some(line);
                }
                self.error = Some(err);
            }
        }
    }
    fn read(&mut self, r: &mut Renderer, force: bool) {
        if self.dirty() {
            self.watch = false;
            return;
        }
        let Some(folder) = &self.folder else { return };
        match ShaderSet::read(folder) {
            Ok(set) if force || set != self.saved => {
                self.replace(set);
                self.apply(r);
            }
            Ok(_) if self.live == self.source => self.error = None,
            Ok(_) => {}
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }
    pub(super) fn export(&mut self) -> Result<bool> {
        let Some(path) =
            rfd::FileDialog::new().set_title("Export all six shaders to an empty folder").pick_folder()
        else {
            return Ok(false);
        };
        self.source.export(&path)?;
        self.saved = self.source.clone();
        self.folder = Some(path);
        self.export_error = None;
        self.watch = false;
        self.discard = false;
        Ok(true)
    }
    pub(super) fn ui(&mut self, ui: &mut Ui, r: &mut Renderer) {
        let w = ui.available_width();
        if self.watch && self.next_read.is_none_or(|at| Instant::now() >= at) {
            self.read(r, false);
            self.next_read = Some(Instant::now() + Duration::from_millis(650));
        }
        let mut apply = ui.input_mut(|i| i.consume_key(eg::Modifiers::COMMAND, eg::Key::Enter));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if w < 810. {
                eg::ComboBox::from_id_salt("wgsl-source-file")
                    .selected_text(format!("{}{}", FILES[self.file], if self.dirty() { " •" } else { "" }))
                    .width(128.)
                    .show_ui(ui, |ui| {
                        for (i, name) in FILES.iter().enumerate() {
                            if ui.selectable_value(&mut self.file, i, *name).clicked() {
                                self.jump = None;
                            }
                        }
                    });
            } else {
                for (i, name) in
                    ["Common", "Geometry", "Lighting", "Post", "Air", "Particles"].iter().enumerate()
                {
                    let label = if self.source.0[i] == self.saved.0[i] {
                        name.to_string()
                    } else {
                        format!("{name} •")
                    };
                    if flat(ui, label, self.file == i).on_hover_text(FILES[i]).clicked() {
                        self.file = i;
                        self.jump = None;
                    }
                }
            }
            ui.separator();
            let dirty = self.dirty();
            ui.add_enabled_ui(!dirty, |ui| {
                if flat(ui, format!("{}  Open", ic::FOLDER_OPEN), false)
                    .on_hover_text("Open a trusted WGSL folder and compile all six files")
                    .on_disabled_hover_text("Export or discard the current changes first")
                    .clicked()
                    && let Some(path) =
                        rfd::FileDialog::new().set_title("Open trusted shader folder").pick_folder()
                {
                    self.folder = Some(path);
                    self.watch = false;
                    self.read(r, true);
                }
                if self.folder.is_some() {
                    ui.checkbox(&mut self.watch, "Watch").on_hover_text(
                        "Apply external changes while this panel is open. Typing here stops the watcher.",
                    );
                }
                if flat(ui, "Built-in", false)
                    .on_hover_text("Load the shaders shipped with the engine")
                    .clicked()
                {
                    self.replace(ShaderSet::default());
                    self.folder = None;
                    self.watch = false;
                    self.apply(r);
                }
            });
            if flat(ui, format!("{}  Export", ic::EXPORT), false)
                .on_hover_text("Save to a new or empty directory   ·   Ctrl+S")
                .clicked()
                && let Err(e) = self.export()
            {
                self.export_error = Some(format!("{e:#}"));
            }
            if dirty {
                if self.discard {
                    if flat(ui, "Confirm discard", false).clicked() {
                        self.watch = false;
                        self.replace(self.saved.clone());
                        self.apply(r);
                    }
                    if flat(ui, "Cancel", false).clicked() {
                        self.discard = false;
                    }
                } else if flat(ui, "Revert", false)
                    .on_hover_text("Return to the last exported or opened files")
                    .clicked()
                {
                    self.discard = true;
                }
            }
            if primary(ui, format!("{}  Apply", ic::PLAY), MINT)
                .on_hover_text("Compile for this session   ·   Ctrl+Enter")
                .clicked()
            {
                apply = true;
            }
        });
        if apply {
            self.apply(r);
        }
        let side = if w < 720. { 165. } else { (w * 0.235).clamp(225., 372.) };
        let h = ui.available_height().max(32.);
        let middle = (w - side - 10.).max(145.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(middle, h), eg::Layout::top_down(eg::Align::Min), |ui| {
                eg::Frame::new().fill(VOID).show(ui, |ui| {
                    ui.set_width(middle);
                    let current = self.file;
                    let bad_line = self
                        .error
                        .as_deref()
                        .and_then(diagnostic)
                        .filter(|(f, _)| *f == current)
                        .map(|(_, l)| l);
                    if edit(
                        ui,
                        self.source.0[current].to_mut(),
                        (self.revision, current),
                        bad_line,
                        self.jump.take(),
                    ) {
                        self.watch = false;
                        self.discard = false;
                        self.export_error = None;
                    }
                });
            });
            ui.allocate_ui_with_layout(
                vec2((ui.available_width() - 2.).max(115.), h),
                eg::Layout::top_down(eg::Align::Min),
                |ui| {
                    ScrollArea::vertical().id_salt("shader-info").auto_shrink([false, false]).show(ui, |ui| {
                        let (title, color) = if self.error.is_some() {
                            ("Last good build active", ALERT)
                        } else if self.live != self.source {
                            ("Changes pending", WARM)
                        } else if self.live == ShaderSet::default() {
                            ("Built-in shaders", MINT)
                        } else {
                            ("Compiled for this session", MINT)
                        };
                        ui.horizontal(|ui| {
                            ui.label(Rich::new(ic::DOT_OUTLINE).size(10.).color(color));
                            ui.label(Rich::new(title).color(color).strong());
                            if let Some(ms) = self.elapsed
                                && self.error.is_none()
                            {
                                quiet(ui, format!("{ms} ms"));
                            }
                        });
                        if let Some(err) = &self.export_error {
                            ui.colored_label(ALERT, err);
                        }
                        if let Some(error) = &self.error {
                            if let Some((file, line)) = diagnostic(error)
                                && flat(ui, format!("Go to {}   ·   {line}", FILES[file]), false).clicked()
                            {
                                self.file = file;
                                self.jump = Some(line);
                            }
                            ui.add(eg::Label::new(Rich::new(error).monospace().size(11.5)).wrap());
                        } else {
                            ui.label(Rich::new(FILES[self.file]).monospace().color(SKY));
                            quiet(
                                ui,
                                [
                                    "Shared uniforms, lights and helpers",
                                    "Surface maps, relief, shadows and glass",
                                    "Lighting, reflections and the sky",
                                    "Screen effects, grading and antialiasing",
                                    "Volumetric light and local mist",
                                    "Particle sprites and depth fading",
                                ][self.file],
                            );
                            line(ui);
                            if let Some(folder) = &self.folder {
                                quiet(ui, folder.display().to_string());
                            } else {
                                quiet(ui, "Export a set to keep your edits. Players use the built-in shaders.");
                            }
                            quiet(ui, "Ctrl+Enter   Apply     Ctrl+S   Export");
                        }
                    });
                },
            );
        });
    }
}
fn diagnostic(err: &str) -> Option<(usize, usize)> {
    let (file, line) = err.lines().next()?.split_once("   line ")?;
    Some((FILES.iter().position(|&f| f == file)?, line.parse().ok()?))
}

// Keep a single unwrapped row per source line. The gutter follows the
// actual galley so it remains aligned with fallback glyphs and UI scaling.
fn edit(ui: &mut Ui, code: &mut String, id: (u64, usize), error: Option<usize>, jump: Option<usize>) -> bool {
    let width = ui.available_width();
    let height = ui.available_height();
    let mut edited = false;
    ScrollArea::both()
        .id_salt(("shader-scroll", id))
        .auto_shrink([false, false])
        .max_width(width)
        .max_height(height)
        .show(ui, |ui| {
            let mut layout = |ui: &Ui, buf: &dyn eg::TextBuffer, _: f32| {
                let job = highlight(buf.as_str());
                ui.fonts_mut(|f| f.layout_job(job))
            };
            ui.horizontal_top(|ui| {
                ui.add_space(38.);
                let result = eg::TextEdit::multiline(code)
                    .id_salt(("shader-source", id))
                    .code_editor()
                    .desired_width((width - 52.).max(48.))
                    .desired_rows(6)
                    .layouter(&mut layout)
                    .frame(eg::Frame::NONE)
                    .show(ui);
                edited = result.response.changed();
                let mut cursor: Option<usize> = None;
                for (i, row) in result.galley.rows.iter().enumerate() {
                    let y = result.galley_pos.y + row.rect().center().y;
                    if jump == Some(i + 1) {
                        ui.scroll_to_rect(
                            eg::Rect::from_center_size(pos2(result.galley_pos.x, y), vec2(4., 18.)),
                            Some(eg::Align::Center),
                        );
                        cursor = Some(code.split_inclusive('\n').take(i).map(|s| s.chars().count()).sum());
                    }
                    if !ui.clip_rect().y_range().contains(y) {
                        continue;
                    }
                    let color = if error == Some(i + 1) { ALERT } else { Color::from_rgb(116, 128, 145) };
                    ui.painter().text(
                        pos2(result.galley_pos.x - 12., y),
                        eg::Align2::RIGHT_CENTER,
                        i + 1,
                        FontId::monospace(11.5),
                        color,
                    );
                }
                if let Some(index) = cursor {
                    let mut state = result.state;
                    state
                        .cursor
                        .set_char_range(Some(eg::text::CCursorRange::one(eg::text::CCursor::new(index))));
                    state.store(ui.ctx(), result.response.id);
                    result.response.request_focus();
                }
            });
        });
    edited
}

fn highlight(s: &str) -> eg::text::LayoutJob {
    let mut job = eg::text::LayoutJob::default();
    let format = |color| eg::TextFormat { font_id: FontId::monospace(13.), color, ..Default::default() };
    let mut start = 0;
    let mut i = 0;
    while i < s.len() {
        let tail = &s[i..];
        let b = tail.as_bytes()[0];
        let from = i;
        let tint = if tail.starts_with("//") {
            i += tail.find('\n').unwrap_or(tail.len());
            Color::from_rgb(145, 172, 152)
        } else if b.is_ascii_alphanumeric() || b == b'_' || b == b'@' {
            i += 1;
            while let Some(c) = s.as_bytes().get(i)
                && (c.is_ascii_alphanumeric() || *c == b'_' || b.is_ascii_digit() && *c == b'.')
            {
                i += 1;
            }
            match &s[from..i] {
                "if" | "else" | "fn" | "for" | "return" | "break" | "continue" | "var" | "let" | "struct"
                | "switch" | "case" | "while" | "discard" | "override" | "const" | "loop" => {
                    Color::from_rgb(205, 164, 255)
                }
                "u32" | "i32" | "f32" | "bool" | "true" | "false" => SKY,
                w if w.starts_with("vec") || w.starts_with("mat") => SKY,
                _ if b == b'@' || tail.as_bytes().get(i - from) == Some(&b'(') => MINT,
                _ if b.is_ascii_digit() => WARM,
                _ => continue,
            }
        } else {
            i += tail.chars().next().unwrap().len_utf8();
            continue;
        };
        if from > start {
            job.append(&s[start..from], 0., format(TEXT));
        }
        job.append(&s[from..i], 0., format(tint));
        start = i;
    }
    if start < s.len() || s.is_empty() {
        job.append(&s[start..], 0., format(TEXT));
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Vulkan, DX12, or Metal device"]
    fn watcher_recovers_and_yields_to_local_edits() -> Result<()> {
        use crate::render::Gpu;
        use crate::scene::Quality;
        let root = tempfile::tempdir()?;
        let mut r = Renderer::new(Gpu::headless()?, root.path(), [142, 82], Quality::High, "")?;
        let mut panel = Panel { folder: Some(root.path().to_owned()), watch: true, ..Default::default() };
        panel.saved.export(root.path())?;
        let post = root.path().join(FILES[3]);
        let source = std::fs::read_to_string(&post)?;
        std::fs::write(&post, "// broken edit\nfn oops(")?;
        panel.read(&mut r, false);
        assert!(panel.error.as_deref().is_some_and(|err| err.contains("post.wgsl")));
        assert_eq!(panel.jump, Some(2));
        assert!(panel.live == ShaderSet::default());
        std::fs::write(&post, format!("// corrected\n{source}"))?;
        panel.read(&mut r, false);
        assert!(panel.error.is_none() && panel.live.0[3].starts_with("// corrected"));
        panel.source.0[1].to_mut().push_str("\n// local");
        std::fs::write(&post, source)?;
        panel.read(&mut r, false);
        assert!(panel.dirty() && !panel.watch);
        assert!(panel.source.0[1].ends_with("// local"));
        Ok(())
    }
    #[test]
    fn highlighting_preserves_source_and_line_positions() {
        for input in ShaderSet::default().0 {
            assert_eq!(highlight(&input).text, input);
        }
        let s = "fn f() { // café 雨\n var λ = 3.2;\n}\n";
        assert_eq!(highlight(s).text, s);
        assert_eq!(diagnostic("post.wgsl   line 37\ninvalid"), Some((3, 37)));
    }
}
