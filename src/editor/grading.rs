//! Interactive display curves. Only the grade itself belongs to the scene.
//! A captured histogram and a temporary left/right split stay in Studio.
use super::{theme::*, *};
use crate::grade::{Cube, MAX_POINTS, SPACING, evaluate};
use egui::{Color32 as Color, RichText, Ui, pos2, vec2};
use egui_phosphor::regular as ic;
use glam::Vec2;

#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    channel: usize,
    point: usize,
    histogram: Option<Box<[[u32; 128]; 4]>>,
    pub sample: bool,
    pub(super) plot: Option<Rect>,
}
fn histogram(img: &image::RgbaImage) -> Box<[[u32; 128]; 4]> {
    let mut bins = Box::new([[0u32; 128]; 4]);
    for p in img.pixels() {
        let [r, g, b, _] = p.0.map(usize::from);
        let y = (r * 54 + g * 183 + b * 19) >> 8;
        for (i, k) in [y, r, g, b].into_iter().enumerate() {
            bins[i][k / 2] += 1;
        }
    }
    bins
}
const PALETTE: [Color; 4] = [TEXT, AXES[0], AXES[1], AXES[2]];
fn graph(ui: &mut Ui, grade: &mut ColorGrade, panel: &mut Panel) {
    let ch = panel.channel;
    let color = PALETTE[ch];
    let (outer, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 211.), eg::Sense::click_and_drag());
    let area = outer.shrink(9.);
    panel.plot = Some(area);
    let point = |q: Vec2| pos2(area.left() + q.x * area.width(), area.bottom() - q.y * area.height());
    let to_grade = |p: eg::Pos2| {
        Vec2::new((p.x - area.left()) / area.width(), (area.bottom() - p.y) / area.height())
            .clamp(Vec2::ZERO, Vec2::ONE)
    };
    let c = &mut grade.curves[ch];
    panel.point = panel.point.min(c.len() - 1);
    let nearest = |p: eg::Pos2, c: &[Vec2]| {
        c.iter()
            .enumerate()
            .map(|(i, q)| (i, point(*q).distance_sq(p)))
            .filter(|(_, d)| *d <= 100.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|v| v.0)
    };
    if (response.clicked() || response.drag_started())
        && let Some(p) = response.interact_pointer_pos()
    {
        let start = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
        if let Some(i) = nearest(start, c) {
            panel.point = i;
        } else {
            let q = to_grade(start);
            let i = c.partition_point(|v| v.x < q.x);
            if i > 0
                && i < c.len()
                && c.len() < MAX_POINTS
                && q.x - c[i - 1].x >= SPACING
                && c[i].x - q.x >= SPACING
            {
                c.insert(i, q);
                panel.point = i;
            } else {
                panel.point =
                    if i == 0 || (i < c.len() && c[i].x - q.x < q.x - c[i - 1].x) { i } else { i - 1 };
            }
        }
    }
    let i = panel.point;
    let bounds = if i == 0 || i + 1 == c.len() {
        c[i].x..=c[i].x
    } else {
        (c[i - 1].x + SPACING)..=(c[i + 1].x - SPACING)
    };
    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let q = to_grade(pos);
        c[i] = Vec2::new(q.x.clamp(*bounds.start(), *bounds.end()), q.y);
    }
    let pos = c[i];
    let hover = response.hover_pos().and_then(|p| nearest(p, c));
    response.on_hover_cursor(if hover.is_some() { eg::CursorIcon::Grab } else { eg::CursorIcon::Crosshair });
    let paint = ui.painter_at(outer);
    paint.rect_filled(outer, 5., VOID);
    if let Some(hist) = &panel.histogram {
        let counts = &hist[ch];
        let peak = *counts.iter().max().unwrap() as f32;
        let step = area.width() / counts.len() as f32;
        for (index, &n) in counts.iter().enumerate() {
            let y = (n as f32 / peak.max(1.)).sqrt() * area.height() * 0.91;
            let x = area.left() + index as f32 * step;
            paint.rect_filled(
                Rect::from_min_max(pos2(x, area.bottom() - y), pos2(x + step, area.bottom())),
                0.,
                color.gamma_multiply(0.18),
            );
        }
    }
    for n in 0..=4 {
        let k = n as f32 * 0.25;
        let p = point(Vec2::splat(k));
        paint.hline(area.x_range(), p.y, (1., EDGE.gamma_multiply(0.65)));
        paint.vline(p.x, area.y_range(), (1., EDGE.gamma_multiply(0.65)));
    }
    paint.line_segment([area.left_bottom(), area.right_top()], (1., EDGE));
    let s = point(pos);
    paint.vline(s.x, area.y_range(), (1., color.gamma_multiply(0.25)));
    paint.hline(area.x_range(), s.y, (1., color.gamma_multiply(0.25)));
    for a in (0..4).filter(|n| *n != ch).chain(std::iter::once(ch)) {
        let curve = &grade.curves[a];
        if ch != a && curve.iter().all(|v| v.x == v.y) {
            continue;
        }
        let line = (0..=192)
            .map(|j| {
                let x = j as f32 / 192.;
                point(Vec2::new(x, evaluate(curve, x)))
            })
            .collect();
        let stroke = if ch == a { (2., color) } else { (1., PALETTE[a].gamma_multiply(0.44)) };
        paint.add(eg::Shape::line(line, stroke));
    }
    let c = &mut grade.curves[ch];
    for (j, p) in c.iter().enumerate() {
        let radius = if hover == Some(j) || j == i { 5.1 } else { 3.5 };
        paint.circle(point(*p), radius, if j == i { color } else { VOID }, (1.6, color));
    }
    ui.horizontal(|ui| {
        quiet(ui, "In");
        ui.add_enabled(
            i > 0 && i + 1 < c.len(),
            eg::DragValue::new(&mut c[i].x).range(bounds).speed(0.002).fixed_decimals(3),
        );
        quiet(ui, "Out");
        ui.add(eg::DragValue::new(&mut c[i].y).range(0.0..=1.).speed(0.002).fixed_decimals(3));
        right(ui, |ui| {
            if ui.add_enabled(i > 0 && i + 1 < c.len(), eg::Button::new("Remove")).clicked() {
                c.remove(i);
                panel.point -= 1;
            }
        });
    });
}
impl Editor {
    pub fn show_grading(&mut self) {
        self.grading.open = true;
        self.grading.sample = true;
        self.options.view = ViewMode::Lit;
    }
    pub fn grade_plot(&self) -> Option<Rect> {
        self.grading.plot.filter(|_| self.grading.open)
    }
    pub(super) fn grade_panel(&mut self, ui: &mut Ui, r: &Renderer) {
        let mut open = self.grading.open;
        if !open {
            self.options.grade_split = false;
            return;
        }
        let root = self.root().to_owned();
        let panel = &mut self.grading;
        let mut issue = None;
        let mut save = false;
        let mut load = false;
        let mut old = self.scene.post.grade.lut.clone();
        let g = &mut self.scene.post.grade;
        let split = &mut self.options.grade_split;
        let screen = ui.ctx().content_rect();
        eg::Window::new("Color curves")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size(vec2(314., 480.))
            .default_pos(pos2((screen.width() - 363.).max(10.), 84.))
            .vscroll(true)
            .max_height((screen.height() - 104.).max(220.))
            .show(ui.ctx(), |ui| {
                ui.set_width(314.);
                ui.horizontal(|ui| {
                    for (n, label) in ["RGB", "Red", "Green", "Blue"].iter().enumerate() {
                        if ui
                            .selectable_label(panel.channel == n, RichText::new(*label).color(PALETTE[n]))
                            .clicked()
                        {
                            panel.channel = n;
                            panel.point = 0;
                        }
                    }
                    right(ui, |ui| {
                        if icon(ui, ic::ARROW_COUNTER_CLOCKWISE, "Reset this channel", false).clicked() {
                            g.curves[panel.channel] = vec![Vec2::ZERO, Vec2::ONE];
                            panel.point = 0;
                        }
                    });
                });
                graph(ui, g, panel);
                quiet(ui, "Click to add a point. Drag it to shape the curve.");
                ui.add_space(2.);
                line(ui);
                ui.horizontal(|ui| {
                    if ui
                        .button("Sample levels")
                        .on_hover_text("Refresh the histogram from the last displayed viewport frame")
                        .clicked()
                    {
                        panel.sample = true;
                    }
                    right(ui, |ui| {
                        ui.checkbox(split, "Compare")
                            .on_hover_text("Original on the left, graded on the right");
                    });
                });
                if panel.sample {
                    match r.capture() {
                        Ok(img) => panel.histogram = Some(histogram(&img)),
                        Err(e) => issue = Some(e),
                    }
                    panel.sample = false;
                }
                inspector::file(
                    ui,
                    "LUT",
                    &mut g.lut,
                    self.assets.iter().filter(|k| project::ext(k) == "cube").map(String::as_str),
                    "None",
                );
                slider(ui, "Amount", &mut g.amount, 0.0..=1.);
                ui.horizontal(|ui| {
                    load = ui.button("Import…").clicked();
                    if flat(ui, "Reset all", false).clicked() {
                        *g = ColorGrade::default();
                        panel.point = 0;
                    }
                    right(ui, |ui| {
                        save = primary(ui, "Export .cube", MINT).clicked();
                    });
                });
            });
        if g.lut != old
            && !g.lut.is_empty()
            && let Err(e) = Cube::load(&root, &g.lut)
        {
            std::mem::swap(&mut old, &mut g.lut);
            issue = Some(e);
        }
        if save
            && let Some(path) = rfd::FileDialog::new()
                .set_directory(&root)
                .set_file_name("Look.cube")
                .add_filter("3D color table", &["cube"])
                .save_file()
        {
            let path = path.with_extension("cube");
            let result = (|| -> Result<()> {
                g.export(&root, &path)?;
                self.assets = project::scan(&root)?;
                Ok(())
            })();
            match result {
                Ok(()) => self.log("Exported color table"),
                Err(e) => issue = Some(e),
            }
        }
        if load
            && let Some(p) =
                rfd::FileDialog::new().set_directory(&root).add_filter("Color table", &["cube"]).pick_file()
        {
            self.dropped.push(p);
        }
        if let Some(e) = issue {
            self.error(e);
        }
        self.grading.open = open;
        if !open {
            self.options.grade_split = false;
        }
    }
}
