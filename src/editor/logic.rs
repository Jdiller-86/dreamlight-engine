//! A visual view of Rule. Wires edit ordinary project data and go through
//! the same scene undo transaction as a gizmo drag or field edit.
use super::{theme::*, *};
use crate::runtime::trace::{Outcome, Trace};
use egui::{
    Align2, Color32 as Color, FontId, Pos2, RichText as Rich, ScrollArea, Sense, Stroke, Ui, Vec2 as V, pos2,
    vec2,
};
use egui_phosphor::regular as ic;
mod graph;
use graph::Canvas;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Page {
    #[default]
    Graph,
    Form,
    Trace,
}

#[derive(Default)]
pub(super) struct Wiring {
    canvas: Canvas,
    page: Page,
    trace: Trace,
    vars: Vec<(String, f32)>,
    search: String,
    blocked: bool,
}
impl Wiring {
    pub(super) fn capture(&mut self, game: &mut Game) {
        self.trace = game.take_logic_trace();
        self.vars = game.variables().iter().map(|(k, v)| (k.clone(), *v)).collect();
        self.vars.sort_by(|a, b| a.0.cmp(&b.0));
    }
}
fn is_global(action: Action) -> bool {
    matches!(
        action,
        Action::SetSun
            | Action::SetRain
            | Action::SetVariable
            | Action::AddVariable
            | Action::Signal
            | Action::Message
            | Action::Win
            | Action::Respawn
            | Action::Objective
            | Action::Disconnect
            | Action::ClearGuide
            | Action::LoadScene
            | Action::Sequence
    )
}
fn destination(r: &Rule, names: &HashMap<Id, &str>) -> String {
    if matches!(r.action, Action::Score | Action::Collect) {
        let amount = r.value.max(1.) as u32;
        return if r.text.is_empty() { format!("+{amount} points") } else { format!("+{amount}   {}", r.text) };
    }
    if is_global(r.action) {
        if r.text.is_empty() {
            return "World".into();
        }
        return r.text.clone();
    }
    if r.target == 0 {
        "Self".into()
    } else {
        format!("{}   #{}", names.get(&r.target).copied().unwrap_or("Missing object"), r.target)
    }
}
fn field_editor(ui: &mut Ui, r: &mut Rule, options: &[(Id, String)], page: &mut Page) {
    combo(ui, "Event", &mut r.when, Trigger::ALL);
    match r.when {
        Trigger::Timer => value(ui, "Interval", &mut r.interval, 0.016..=86400., 0.1),
        Trigger::Signal | Trigger::Key | Trigger::Contact => super::inspector::text(ui, "Name", &mut r.event),
        Trigger::Enter | Trigger::Leave => value(ui, "Radius", &mut r.radius, 0.0..=65000., 0.05),
        _ => {}
    }
    combo(ui, "Action", &mut r.action, Action::ALL);
    if !is_global(r.action) {
        row(ui, "Target", |ui| {
            let target = options
                .iter()
                .find(|(i, _)| *i == r.target)
                .map_or(if r.target == 0 { "Self" } else { "Missing" }, |(_, n)| n.as_str());
            eg::ComboBox::from_id_salt("graph-target")
                .selected_text(target)
                .width(ui.available_width())
                .truncate()
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut r.target, 0, "Self");
                    for (id, name) in options {
                        ui.selectable_value(&mut r.target, *id, format!("{name}   #{id}"));
                    }
                });
        });
    }
    if matches!(
        r.action,
        Action::Signal
            | Action::SetVariable
            | Action::AddVariable
            | Action::Message
            | Action::Score
            | Action::Collect
            | Action::Objective
            | Action::Sequence
            | Action::Win
    ) {
        super::inspector::text(ui, "Text / ID", &mut r.text);
    }
    if matches!(
        r.action,
        Action::Score
            | Action::Collect
            | Action::Message
            | Action::Damage
            | Action::Emit
            | Action::SetVariable
            | Action::AddVariable
            | Action::SetSun
            | Action::SetRain
    ) {
        value(ui, "Value", &mut r.value, -1e9..=1e9, 0.1);
    }
    if r.action == Action::Guide {
        value(ui, "Lift (m)", &mut r.value, -25.0..=200., 0.05);
    }
    value(ui, "Delay (s)", &mut r.delay, 0.0..=86400., 0.05);
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut r.once, "Once");
        if flat(ui, "All fields  →", false).clicked() {
            *page = Page::Form;
        }
    });
}
impl Editor {
    pub fn import_logic_trace(&mut self, path: &Path) -> Result<()> {
        #[derive(serde::Deserialize)]
        struct Report {
            scene: String,
            logic: std::collections::VecDeque<crate::runtime::trace::Entry>,
            #[serde(default)]
            omitted_logic_events: u64,
            #[serde(default)]
            variables: std::collections::BTreeMap<String, f32>,
        }
        ensure!(
            path.is_file() && path.metadata()?.len() <= 16 * 1024 * 1024,
            "Select a replay report up to 16 MiB"
        );
        let report: Report = serde_json::from_slice(&std::fs::read(path)?).context("Read replay report")?;
        ensure!(report.scene == self.scene.name, "Open the scene named {} to review this report", report.scene);
        ensure!(
            report.logic.len() <= crate::runtime::trace::REMEMBER
                && report.logic.iter().all(|e| e.name.chars().count() <= 144 && e.time.is_finite()),
            "Invalid event trace"
        );
        self.wiring.trace = Trace { entries: report.logic, dropped: report.omitted_logic_events };
        self.wiring.vars = report.variables.into_iter().collect();
        self.wiring.search.clear();
        self.wiring.blocked = false;
        self.show_logic_trace();
        Ok(())
    }
    pub fn show_logic_trace(&mut self) {
        self.open_drawer(Drawer::Logic);
        self.wiring.page = Page::Trace;
    }
    pub(super) fn connections(&mut self, ui: &mut Ui) {
        let mut id = self.selection.id();
        if id == 0
            && self.wiring.page != Page::Trace
            && let Some(e) = self.scene.entities.iter().find(|e| !e.rules.is_empty())
        {
            id = e.id;
            self.select(Selection::Object(id));
        }
        let mut frame = false;
        let mut arrange = false;
        let mut add = false;
        let mut remove = false;
        let mut copy = false;
        let w = ui.available_width();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let page = &mut self.wiring.page;
            for (p, name) in [(Page::Graph, "Graph"), (Page::Form, "Rule"), (Page::Trace, "Trace")] {
                let title = if p == Page::Trace {
                    format!("Trace  {}", self.wiring.trace.entries.len())
                } else {
                    name.into()
                };
                if flat(ui, title, *page == p).clicked() {
                    *page = p;
                }
            }
            ui.separator();
            if *page == Page::Trace {
                ui.add_sized(
                    [165., 23.],
                    eg::TextEdit::singleline(&mut self.wiring.search).hint_text("Find event or object"),
                );
                ui.checkbox(&mut self.wiring.blocked, "Skipped only");
                if flat(ui, "Open report…", false)
                    .on_hover_text("Load events from a saved replay JSON report")
                    .clicked()
                    && let Some(path) =
                        rfd::FileDialog::new().add_filter("Replay reports", &["json"]).pick_file()
                    && let Err(e) = self.import_logic_trace(&path)
                {
                    self.error(e);
                }
                if self.wiring.trace.dropped > 0 {
                    quiet(ui, format!("{} earlier events omitted", self.wiring.trace.dropped));
                }
                return;
            }
            let picked = self.scene.get(id);
            let title = picked.map_or_else(|| "Choose object".into(), |e| format!("{}   #{}", e.name, e.id));
            eg::ComboBox::from_id_salt("logic-anchor").width(182.).selected_text(title).truncate().show_ui(
                ui,
                |ui| {
                    let current = id;
                    for e in self.scene.entities.iter().filter(|e| !e.rules.is_empty() || e.id == current) {
                        ui.selectable_value(
                            &mut id,
                            e.id,
                            format!("{}   #{}     ({})", e.name, e.id, e.rules.len()),
                        );
                    }
                },
            );
            if *page == Page::Graph
                && let Some(obj) = picked
            {
                ui.add_enabled_ui(!obj.locked, |ui| {
                    if flat(ui, format!("{}  New rule", ic::PLUS), false).clicked() {
                        add = true;
                    }
                    if !obj.rules.is_empty() {
                        copy = icon(ui, ic::COPY, "Duplicate the selected rule", false).clicked();
                        remove = icon(ui, ic::TRASH, "Delete the selected rule", false).clicked();
                    }
                });
                ui.separator();
                frame = icon(ui, ic::CORNERS_OUT, "Fit all nodes", false).clicked();
                arrange = ui
                    .add_enabled(!obj.locked, eg::Button::new("Arrange").frame_when_inactive(false))
                    .on_hover_text("Clear saved positions and group by event")
                    .clicked();
                if w > 960. {
                    quiet(ui, "Drag a port to connect    ·    Scroll to zoom    ·    Drag to pan");
                }
            }
        });
        if id != self.selection.id() {
            self.select(Selection::Object(id));
        }
        match self.wiring.page {
            Page::Form => {
                let editable = self.scene.get(id).is_none_or(|e| !e.locked);
                ui.add_enabled_ui(editable, |ui| self.rule_form(ui));
                return;
            }
            Page::Trace => {
                self.event_trace(ui);
                return;
            }
            Page::Graph => {}
        }
        let Some(e) = self.scene.get(id) else {
            ui.horizontal(|ui| {
                quiet(ui, "Choose a scene object or create an event source.");
                if flat(ui, "Create trigger", false).clicked() {
                    self.request(Command::Add("trigger".into()));
                }
            });
            return;
        };
        let locked = e.locked;
        let options: Vec<_> = self.scene.entities.iter().map(|e| (e.id, e.name.clone())).collect();
        let names = options.iter().map(|(i, name)| (*i, name.as_str())).collect();
        let rules = &mut self.scene.get_mut(id).unwrap().rules;
        let index = &mut self.logic_index;
        *index = (*index).min(rules.len().saturating_sub(1));
        if !locked {
            if remove && !rules.is_empty() {
                rules.remove(*index);
                *index = (*index).min(rules.len().saturating_sub(1));
            }
            if add || copy {
                let mut rule =
                    if copy { rules.get(*index).cloned().unwrap_or_default() } else { Rule::default() };
                rule.diagram.output = None;
                *index = rules.len();
                rules.push(rule);
                frame = true;
            }
            if arrange {
                for r in rules.iter_mut() {
                    r.diagram = Default::default();
                }
                frame = true;
            }
        }
        if rules.is_empty() {
            ui.add_space(12.);
            quiet(ui, "New rule creates an event and its first action. Changes are saved with the scene.");
            return;
        }
        let h = ui.available_height().max(42.);
        let side = if w > 950. { 292. } else { 230. };
        let wire = &mut self.wiring;
        ui.horizontal_top(|ui| {
            let size = vec2((w - side - 12.).max(155.), h);
            let model = graph::Context { id, locked, trace: &wire.trace, names: &names };
            if wire.canvas.show(ui, size, model, rules, index, frame) {
                wire.page = Page::Form;
            }
            ui.allocate_ui_with_layout(
                vec2(ui.available_width().max(134.), h),
                eg::Layout::top_down(eg::Align::Min),
                |ui| {
                    ScrollArea::vertical()
                        .id_salt(("quick-rule", id, *index))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_enabled_ui(!locked, |ui| {
                                let Some(r) = rules.get_mut(*index) else {
                                    return;
                                };
                                let event = (r.when, r.event.clone(), r.interval, r.radius);
                                field_editor(ui, r, &options, &mut wire.page);
                                if r.when != event.0 {
                                    r.event.clear();
                                }
                                if event != (r.when, r.event.clone(), r.interval, r.radius) {
                                    r.diagram.input = None;
                                }
                                ui.horizontal(|ui| {
                                    quiet(ui, format!("Order   {} of {}", *index + 1, rules.len()));
                                    if icon(ui, ic::ARROW_UP, "Run earlier", false).clicked() && *index > 0 {
                                        rules.swap(*index, *index - 1);
                                        *index -= 1;
                                    }
                                    if icon(ui, ic::ARROW_DOWN, "Run later", false).clicked()
                                        && *index + 1 < rules.len()
                                    {
                                        rules.swap(*index, *index + 1);
                                        *index += 1;
                                    }
                                });
                            });
                        });
                },
            );
        });
    }
    fn event_trace(&mut self, ui: &mut Ui) {
        let wiring = &self.wiring;
        if wiring.trace.entries.is_empty() {
            quiet(
                ui,
                "Press F5, trigger a rule, then return with Esc. This panel keeps the latest 512 events.",
            );
            return;
        }
        let filter = wiring.search.to_lowercase();
        let names: HashMap<_, _> = self.scene.entities.iter().map(|e| (e.id, e.name.as_str())).collect();
        let mut go = None;
        ScrollArea::vertical().id_salt("logic-run").auto_shrink([false, false]).show(ui, |ui| {
            if !wiring.vars.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    quiet(ui, "Final values");
                    for (k, v) in &wiring.vars {
                        ui.colored_label(SKY, format!("{k}   {v}"));
                    }
                });
                line(ui);
            }
            for (i, record) in wiring.trace.entries.iter().enumerate().rev() {
                let color = match record.outcome {
                    Outcome::Fired => MINT,
                    Outcome::Condition | Outcome::Used => WARM,
                    _ => ALERT,
                };
                if wiring.blocked && record.outcome == Outcome::Fired {
                    continue;
                }
                let object = names.get(&record.source).copied().unwrap_or("Removed");
                let label = format!(
                    "{}    #{}    ·    {:?}  →  {:?}    {}",
                    object, record.source, record.event, record.action, record.name
                );
                let target = if record.target != 0 {
                    format!(
                        "   →   {} #{}",
                        names.get(&record.target).copied().unwrap_or("Removed"),
                        record.target
                    )
                } else {
                    String::new()
                };
                if !filter.is_empty()
                    && !label.to_lowercase().contains(&filter)
                    && !target.to_lowercase().contains(&filter)
                {
                    continue;
                }
                let original = self
                    .scene
                    .get(record.source)
                    .and_then(|e| e.rules.get(record.connection))
                    .is_some_and(|r| record.matches(record.source, record.connection, r));
                let status = match record.outcome {
                    Outcome::Fired => "Fired",
                    Outcome::Used => "Once only",
                    Outcome::Condition => "Below minimum",
                    Outcome::QueueFull => "Queue full",
                    Outcome::CycleLimit => "Cycle limit",
                };
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        ui.monospace(format!("{:>8.3} s", record.time));
                        ui.add_sized(
                            [112., 21.],
                            eg::Label::new(Rich::new(status).color(color)).halign(eg::Align::Min),
                        );
                        let condition = record.value.map_or_else(String::new, |v| format!("    ·    gate {v}"));
                        let item = eg::Button::new(format!("{label}{target}{condition}"))
                            .truncate()
                            .frame_when_inactive(false);
                        if ui
                            .add_enabled(original, item)
                            .on_hover_text("Find connection")
                            .on_disabled_hover_text("This connection has changed since play")
                            .clicked()
                        {
                            go = Some((record.source, record.connection));
                        }
                    });
                });
            }
        });
        if let Some((id, i)) = go {
            self.select(Selection::Object(id));
            self.logic_index = i;
            self.wiring.page = Page::Graph;
            self.wiring.canvas = Canvas::default();
        }
    }
}
