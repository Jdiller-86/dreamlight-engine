use super::*;

pub(super) struct Context<'a> {
    pub id: Id,
    pub locked: bool,
    pub trace: &'a Trace,
    pub names: &'a HashMap<Id, &'a str>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Event(usize),
    Action(usize),
}
impl Node {
    fn index(self) -> usize {
        match self {
            Self::Event(i) | Self::Action(i) => i,
        }
    }
    fn event(self) -> bool {
        matches!(self, Self::Event(_))
    }
}
#[derive(Clone, Copy)]
struct Card {
    node: Node,
    rect: Rect,
}
impl Card {
    fn port(self) -> Pos2 {
        if self.node.event() { self.rect.right_center() } else { self.rect.left_center() }
    }
    fn screen(self, offset: Pos2, k: f32) -> Self {
        Self {
            node: self.node,
            rect: Rect::from_min_size(offset + self.rect.min.to_vec2() * k, self.rect.size() * k),
        }
    }
}
#[derive(Default)]
pub(super) struct Canvas {
    subject: Id,
    pan: V,
    scale: f32,
    gesture: Option<Drag>,
}
enum Drag {
    Canvas { at: Pos2, from: V },
    Move { at: Pos2, from: V, node: Node },
    Connect(Node),
}
const INPUT: V = vec2(169., 56.);
const OUTPUT: V = vec2(210., 56.);
const ROW: f32 = 70.;
const X: f32 = 323.;
const GRID: f32 = 14.;
fn same(a: &Rule, b: &Rule) -> bool {
    a.when == b.when
        && a.event == b.event
        && match a.when {
            Trigger::Timer => a.interval == b.interval,
            Trigger::Enter | Trigger::Leave => a.radius == b.radius,
            _ => true,
        }
}
fn label(r: &Rule) -> String {
    match r.when {
        Trigger::Enter | Trigger::Leave => format!("{:.2} m radius", r.radius),
        Trigger::Signal | Trigger::Key | Trigger::Contact => r.event.clone(),
        Trigger::Timer => format!("Every {:.2} s", r.interval),
        Trigger::Arrive => "Path completed".into(),
        Trigger::Footfall => {
            if r.event.is_empty() {
                "Any foot lands".into()
            } else {
                format!("{} lands", r.event)
            }
        }
        Trigger::Goal => "Player reaches goal".into(),
        Trigger::Start => "Scene begins".into(),
        Trigger::Interact => "Player uses object".into(),
        Trigger::Hit => "Object takes a hit".into(),
        Trigger::Destroyed => "Object breaks".into(),
        Trigger::Collected => "Object collected".into(),
    }
}
fn cards(rules: &[Rule]) -> (Vec<Card>, Vec<usize>) {
    let mut starts: Vec<usize> = Vec::new();
    let mut event = Vec::with_capacity(rules.len());
    for (i, r) in rules.iter().enumerate() {
        let owner = starts.iter().position(|&j| same(&rules[j], r)).unwrap_or_else(|| {
            starts.push(i);
            starts.len() - 1
        });
        event.push(owner);
    }
    let mut cards = vec![];
    let y = 0.5 * ROW * (rules.len() - starts.len()) as f32;
    for (n, &i) in starts.iter().enumerate() {
        let p = rules[i].diagram.input.unwrap_or(Vec2::new(0., y + ROW * n as f32));
        cards.push(Card { node: Node::Event(i), rect: Rect::from_min_size(pos2(p.x, p.y), INPUT) });
    }
    for (i, r) in rules.iter().enumerate() {
        let p = r.diagram.output.unwrap_or(Vec2::new(X, ROW * i as f32));
        cards.push(Card { node: Node::Action(i), rect: Rect::from_min_size(pos2(p.x, p.y), OUTPUT) });
    }
    (cards, event)
}
fn relocate(rules: &mut [Rule], node: Node, target: V) {
    let target = (target / GRID).round() * GRID;
    let pos = Some(Vec2::new(target.x, target.y));
    match node {
        Node::Event(i) => {
            let frame = rules[i].clone();
            for r in rules.iter_mut().filter(|r| same(r, &frame)) {
                r.diagram.input = pos;
            }
        }
        Node::Action(i) => rules[i].diagram.output = pos,
    }
}
fn connect(rules: &mut Vec<Rule>, source: Node, target: Option<Node>, p: V) -> Option<usize> {
    let (event, action) = match (source, target) {
        (Node::Event(i), Some(Node::Action(j))) | (Node::Action(j), Some(Node::Event(i))) => (i, j),
        (Node::Event(i), None) => {
            let mut r = Rule::default();
            r.diagram.output = Some(Vec2::new(p.x, p.y - OUTPUT.y * 0.5));
            rules.push(r);
            (i, rules.len() - 1)
        }
        _ => return None,
    };
    let from = rules[event].clone();
    let rule = &mut rules[action];
    rule.when = from.when;
    rule.interval = from.interval;
    rule.radius = from.radius;
    rule.event = from.event;
    rule.diagram.input = from.diagram.input;
    Some(action)
}
fn stroke(p: &eg::Painter, a: Pos2, b: Pos2, tint: Color, width: f32) {
    let dx = ((b.x - a.x).abs() * 0.54).max(31.);
    let arm = vec2(dx, 0.);
    let shape = eg::epaint::CubicBezierShape::from_points_stroke(
        [a, a + arm, b - arm, b],
        false,
        Color::TRANSPARENT,
        Stroke::new(width, tint),
    );
    p.add(shape);
}
impl Canvas {
    fn fit(&mut self, viewport: Rect, items: &[Card]) {
        let area = items.iter().fold(Rect::NOTHING, |r, n| r.union(n.rect));
        self.scale = ((viewport.width() - 54.) / area.width())
            .min((viewport.height() - 23.) / area.height())
            .clamp(0.57, 1.15);
        self.pan = viewport.size() * 0.5 - area.center().to_vec2() * self.scale;
        if self.pan.y + area.top() * self.scale < 9. {
            self.pan.y = 9. - area.top() * self.scale;
        }
    }
    fn zoom(&mut self, viewport: Rect, pos: Pos2, factor: f32) {
        let next = (self.scale * factor).clamp(0.42, 2.);
        let location = pos - viewport.min;
        self.pan = location - (location - self.pan) * (next / self.scale);
        self.scale = next;
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        size: V,
        ctx: Context,
        rules: &mut Vec<Rule>,
        selected: &mut usize,
        frame: bool,
    ) -> bool {
        let (view, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter_at(view);
        painter.rect_filled(view, 4., VOID);
        let (mut drawn, owner) = cards(rules);
        if self.subject != ctx.id || frame || self.scale == 0. {
            self.fit(view, &drawn);
            self.subject = ctx.id;
            self.gesture = None;
        }
        let cursor = ui.input(|i| i.pointer.interact_pos()).unwrap_or(view.min);
        let inside = view.contains(cursor);
        if response.hovered() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0. {
                self.zoom(view, cursor, (wheel * 0.0021).exp());
            }
        }
        let offset = view.min + self.pan;
        let k = self.scale;
        let grid = if k < 0.78 { GRID * 2. * k } else { GRID * k };
        let grid_color = Color::from_rgb(50, 57, 65);
        let mut x = view.left() + self.pan.x.rem_euclid(grid);
        while x < view.right() {
            let mut y = view.top() + self.pan.y.rem_euclid(grid);
            while y < view.bottom() {
                painter.circle_filled(pos2(x, y), 0.85, grid_color);
                y += grid;
            }
            x += grid;
        }
        for node in &mut drawn {
            *node = node.screen(offset, k);
        }
        let port = drawn.iter().rev().find(|c| c.port().distance(cursor) < 10.).copied();
        let card = port.or_else(|| drawn.iter().rev().find(|c| c.rect.contains(cursor)).copied());
        let focus = card.map(|c| c.node);
        if inside && response.hovered() {
            ui.ctx().set_cursor_icon(if port.is_some() {
                eg::CursorIcon::Crosshair
            } else {
                eg::CursorIcon::Grab
            });
        }
        let mut form = false;
        if inside && response.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(c) = card {
                let index = c.node.index();
                if !c.node.event() || !same(&rules[*selected], &rules[index]) {
                    *selected = index;
                }
                if !ctx.locked {
                    self.gesture = Some(if port.is_some() {
                        Drag::Connect(c.node)
                    } else {
                        Drag::Move { at: cursor, from: (c.rect.min - offset) / k, node: c.node }
                    });
                }
            } else {
                self.gesture = Some(Drag::Canvas { at: cursor, from: self.pan });
            }
        }
        if response.double_clicked() && focus.is_some() {
            form = true;
        }
        let start_of_actions = drawn.len() - rules.len();
        for (i, r) in rules.iter().enumerate() {
            let a = drawn[owner[i]].port();
            let b = drawn[start_of_actions + i].port();
            let color = if i == *selected { WARM } else { Color::from_rgb(108, 148, 179) };
            stroke(&painter, a, b, color, if i == *selected { 2.5 } else { 1.55 });
            if (b.x - a.x) > 62. && k > 0.66 {
                let condition = if !r.variable.is_empty() {
                    format!("{} ≥ {}", r.variable, r.minimum)
                } else if r.delay > 0. {
                    format!("{:.2} s", r.delay)
                } else if r.once {
                    "Once".into()
                } else {
                    String::new()
                };
                if !condition.is_empty() {
                    let center = a.lerp(b, 0.5);
                    let label = condition.chars().take(17).collect::<String>();
                    let galley = painter.layout_no_wrap(label, FontId::proportional(11.5 * k), color);
                    let mark = Rect::from_center_size(center, galley.size() + vec2(10., 4.));
                    painter.rect_filled(mark, 4., FIELD);
                    painter.galley(mark.min + vec2(5., 2.), galley, color);
                }
            }
        }
        for (n, c) in drawn.iter().enumerate() {
            let r = &rules[c.node.index()];
            let active = if c.node.event() { n == owner[*selected] } else { c.node.index() == *selected };
            let color = if c.node.event() { SKY } else { MINT };
            let hovering = focus == Some(c.node) && inside;
            let border = if hovering {
                TEXT
            } else if active {
                WARM
            } else {
                EDGE
            };
            painter.rect(
                c.rect,
                5.,
                if active { BAR } else { PANEL },
                Stroke::new(if active { 1.5 } else { 1. }, border),
                eg::StrokeKind::Inside,
            );
            let inner = c.rect.shrink2(vec2(12., 5.) * k);
            let ink = painter.with_clip_rect(view.intersect(inner));
            let (title, desc) = if c.node.event() {
                (format!("{:?}", r.when), label(r))
            } else {
                (format!("{}   {:?}", c.node.index() + 1, r.action), destination(r, ctx.names))
            };
            ink.text(
                inner.left_top() + vec2(0., 2.) * k,
                Align2::LEFT_TOP,
                title,
                FontId::proportional(14. * k),
                color,
            );
            ink.text(
                inner.left_bottom() - vec2(0., 1.) * k,
                Align2::LEFT_BOTTOM,
                desc,
                FontId::proportional(12. * k),
                SUB,
            );
            if !c.node.event()
                && let Some(f) =
                    ctx.trace.entries.iter().rev().find(|entry| entry.matches(ctx.id, c.node.index(), r))
            {
                let at = inner.right_top() + vec2(0., 2.) * k;
                ink.text(
                    at,
                    Align2::RIGHT_TOP,
                    format!("{:.2} s", f.time),
                    FontId::monospace(11. * k),
                    if f.outcome == Outcome::Fired { MINT } else { WARM },
                );
            }
            painter.circle(
                c.port(),
                (5.5 * k).max(4.),
                if hovering { WARM } else { VOID },
                Stroke::new(2., color),
            );
        }
        if let Some(drag) = &self.gesture {
            match *drag {
                Drag::Canvas { at, from } => self.pan = from + (cursor - at),
                Drag::Move { at, from, node }
                    if !ctx.locked && node.index() < rules.len() && cursor.distance(at) > 2. =>
                {
                    relocate(rules, node, from + (cursor - at) / k);
                }
                Drag::Connect(node) => {
                    if let Some(c) = drawn.iter().find(|c| c.node == node) {
                        let (a, b) = if node.event() { (c.port(), cursor) } else { (cursor, c.port()) };
                        stroke(&painter, a, b, WARM, 2.6);
                        if ui.input(|i| i.pointer.primary_released())
                            && inside
                            && !ctx.locked
                            && let Some(i) = connect(rules, node, focus, (cursor - offset) / k)
                        {
                            *selected = i;
                        }
                    }
                }
                _ => {}
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.gesture = None;
        }
        form
    }
}
