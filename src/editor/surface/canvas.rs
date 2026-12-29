//! Wires and nodes use graph space. The camera and pending gestures stay
//! local to the workspace so a pan never dirties a material asset.
use super::*;
use egui::{Align2, FontId, PointerButton as Mouse, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
enum Socket {
    Input(Id, usize),
    Output(Id),
}
impl Socket {
    fn pair(self, other: Self) -> Option<(Id, Id, usize)> {
        match (self, other) {
            (Self::Input(dst, pin), Self::Output(src)) | (Self::Output(src), Self::Input(dst, pin)) => {
                Some((src, dst, pin))
            }
            _ => None,
        }
    }
}
enum Gesture {
    Move(Id),
    Pan,
    Wire,
}
#[derive(Default)]
pub(super) struct Canvas {
    offset: eg::Vec2,
    pub(super) zoom: f32,
    gesture: Option<Gesture>,
    wire: Option<Socket>,
    add_at: Option<Vec2>,
    prior: Option<Rect>,
    pub(super) focus: Option<Id>,
}
fn tint(s: Signal) -> Color {
    match s {
        Signal::Value => MINT,
        Signal::Color => WARM,
        Signal::Coordinate => SKY,
    }
}
fn point(v: Vec2) -> eg::Vec2 {
    vec2(v.x, v.y)
}
impl Canvas {
    pub(super) fn clear(&mut self) {
        self.gesture = None;
        self.wire = None;
    }
    pub(super) fn cancel(&mut self) -> bool {
        let active = self.wire.is_some() || self.gesture.is_some();
        self.clear();
        active
    }
    pub(super) fn fit(&mut self) {
        self.zoom = 0.;
    }
    pub(super) fn center(&self) -> Vec2 {
        let p = self.prior.unwrap_or(Rect::ZERO).center();
        self.local(p) - Vec2::new(88., 52.)
    }
    fn local(&self, p: Pos2) -> Vec2 {
        let v = (p.to_vec2() - self.offset) / self.zoom.max(0.05);
        Vec2::new(v.x, v.y)
    }
    fn world(&self, p: Vec2) -> Pos2 {
        (self.offset + self.zoom * point(p)).to_pos2()
    }
    fn bounds(&self, n: &Node) -> Rect {
        Rect::from_min_size(self.world(n.position), point(n.extent()) * self.zoom)
    }
    fn socket(&self, g: &Graph, s: Socket) -> (Pos2, Color) {
        match s {
            Socket::Input(id, i) => {
                let n = g.node(id).unwrap();
                (self.world(n.position + Vec2::new(0., 48. + i as f32 * 21.)), tint(n.op.pins()[i].1))
            }
            Socket::Output(id) => {
                let n = g.node(id).unwrap();
                (self.world(n.position + Vec2::new(n.extent().x, 48.)), tint(n.op.signal()))
            }
        }
    }
    fn under(&self, p: Pos2, g: &Graph) -> (Option<Id>, Option<Socket>) {
        let reach = (self.zoom * 10.).clamp(6., 14.);
        for n in g.nodes.iter().rev() {
            let area = self.bounds(n);
            if !area.expand(reach).contains(p) {
                continue;
            }
            let iter = (0..n.inputs.len())
                .map(|i| Socket::Input(n.id, i))
                .chain((n.id != 1).then_some(Socket::Output(n.id)));
            for s in iter {
                if self.socket(g, s).0.distance(p) < reach {
                    return (Some(n.id), Some(s));
                }
            }
            if area.contains(p) {
                return (Some(n.id), None);
            }
        }
        (None, None)
    }
    fn frame(&mut self, rect: Rect, g: &Graph) {
        if let Some(id) = self.focus.take()
            && let Some(n) = g.node(id)
        {
            self.zoom = self.zoom.max(1.1);
            self.offset = rect.center().to_vec2() - self.zoom * point(n.position + n.extent() * 0.5);
        } else if self.zoom == 0. {
            let mut area = Rect::NOTHING;
            for n in &g.nodes {
                area = area.union(Rect::from_min_size(point(n.position).to_pos2(), point(n.extent())));
            }
            let k = (rect.size() - vec2(70., 68.)) / area.size();
            self.zoom = k.x.min(k.y).clamp(0.045, 1.22);
            self.offset = rect.center().to_vec2() - area.center().to_vec2() * self.zoom;
        } else if let Some(prev) = self.prior {
            self.offset += rect.center() - prev.center();
        }
        self.prior = Some(rect);
    }
}
/// Carry long links through the gaps between columns. Inputs stay visibly
/// attached to their real producer even if several nodes lie in between.
fn wire_path(a: Pos2, b: Pos2, scale: f32, obstacles: &[Rect]) -> Vec<Pos2> {
    let mut points = vec![a];
    if b.x > a.x + 60. * scale {
        let mut middle = obstacles.iter().copied().filter(|r| r.left() > a.x && r.right() < b.x).peekable();
        let mut y = a.y;
        while let Some(first) = middle.next() {
            let x = first.left();
            let mut end = first.right();
            let mut batch = vec![first];
            while let Some(r) = middle.next_if(|r| r.left() <= end) {
                end = end.max(r.right());
                batch.push(r);
            }
            // Favor the straight line until it meets a card. In a narrow gap
            // the nearest exposed edge avoids making a large vertical detour.
            let u = points.last().unwrap().x;
            let t = (((x + end) * 0.5 - u) / (b.x - u)).clamp(0., 1.);
            let desired = eg::lerp(y..=b.y, t);
            let mut low = desired;
            let mut high = desired;
            batch.sort_by(|r, s| r.min.y.total_cmp(&s.min.y));
            let gap = (12. * scale).max(2.);
            for block in &batch {
                if high >= block.top() - gap && high < block.bottom() + gap {
                    high = block.bottom() + gap;
                }
            }
            for block in batch.iter().rev() {
                if low > block.top() - gap && low <= block.bottom() + gap {
                    low = block.top() - gap;
                }
            }
            y = if desired - low < high - desired { low } else { high };
            points.push(pos2(x - 6. * scale, y));
            points.push(pos2(end + 6. * scale, y));
        }
    }
    points.push(b);
    points
}

fn curve(p: &eg::Painter, a: Pos2, b: Pos2, r: f32, c: Color, scale: f32) {
    let bend = ((b.x - a.x).abs() * 0.44).clamp(24. * scale, 200. * scale);
    let t = vec2(bend, 0.);
    p.add(eg::epaint::CubicBezierShape::from_points_stroke(
        [a, a + t, b - t, b],
        false,
        Color::TRANSPARENT,
        Stroke::new(r, c),
    ));
}

impl Workspace {
    pub(super) fn add_menu(&mut self, ui: &mut Ui, pos: Vec2) {
        ui.set_min_width(155.);
        for (i, op) in Op::menu().into_iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 12) {
                ui.separator();
            }
            let button = ui.button(Rich::new(format!("●   {}", op.label())).color(tint(op.signal())));
            if button.clicked() {
                match self.graph.add(op, pos) {
                    Ok(id) => {
                        self.select(id);
                        self.canvas.clear();
                    }
                    Err(e) => self.issue = Some(e.to_string()),
                }
                ui.close();
            }
        }
    }
    pub(super) fn canvas(&mut self, ui: &mut Ui) {
        let (rect, res) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.canvas.frame(rect, &self.graph);
        let mouse = ui.input(|i| i.pointer.clone());
        let pos = mouse.interact_pos().unwrap_or(rect.min);
        let here = res.contains_pointer()
            && ui.is_enabled()
            && self.save_as.is_none()
            && self.confirm.is_none()
            && self.find.is_none();
        let (over, socket) = self.canvas.under(pos, &self.graph);
        if here {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0. {
                let at = self.canvas.local(pos);
                self.canvas.zoom = (self.canvas.zoom * (wheel * 0.0048).exp()).clamp(0.045, 2.15);
                self.canvas.offset = pos.to_vec2() - self.canvas.zoom * point(at);
            }
            if mouse.button_pressed(Mouse::Secondary) {
                if let Some(Socket::Input(dst, pin)) = socket {
                    self.connect(0, dst, pin);
                    self.canvas.clear();
                    self.canvas.add_at = None;
                } else {
                    self.canvas.add_at = Some(self.canvas.local(pos));
                }
            }
            if mouse.button_pressed(Mouse::Middle) {
                self.canvas.gesture = Some(Gesture::Pan);
            } else if mouse.primary_pressed() {
                if let Some(s) = socket {
                    if let Some((src, dst, pin)) = self.canvas.wire.and_then(|w| w.pair(s)) {
                        self.canvas.clear();
                        self.connect(src, dst, pin);
                    } else {
                        self.canvas.wire = Some(s);
                        self.canvas.gesture = Some(Gesture::Wire);
                    }
                } else if let Some(id) = over {
                    self.select(id);
                    self.canvas.clear();
                    self.canvas.gesture = Some(Gesture::Move(id));
                } else {
                    self.canvas.clear();
                    self.canvas.gesture = Some(Gesture::Pan);
                }
            }
            if res.double_clicked()
                && socket.is_none()
                && let Some(id) = over
            {
                self.set_solo((id != 1 && self.solo != Some(id)).then_some(id));
            }
        }
        if let Some(at) = self.canvas.add_at {
            res.context_menu(|ui| self.add_menu(ui, at));
        }
        if ui.is_enabled() && !mouse.any_pressed() {
            let delta = mouse.delta();
            match self.canvas.gesture {
                Some(Gesture::Move(id)) => {
                    if let Some(node) = self.graph.node_mut(id) {
                        node.position += Vec2::new(delta.x, delta.y) / self.canvas.zoom;
                    }
                }
                Some(Gesture::Pan) => self.canvas.offset += delta,
                Some(Gesture::Wire) if mouse.primary_released() => {
                    if let Some(pair) =
                        self.canvas.wire.zip(socket).filter(|(a, b)| a != b && rect.contains(pos))
                    {
                        if let Some((src, dst, pin)) = pair.0.pair(pair.1) {
                            self.connect(src, dst, pin);
                        }
                        self.canvas.clear();
                    } else if socket.is_none() {
                        self.canvas.clear();
                    }
                }
                _ => {}
            }
        }
        if !mouse.primary_down() && !mouse.button_down(Mouse::Middle) {
            self.canvas.gesture = None;
        }
        if here {
            ui.ctx().set_cursor_icon(match (&self.canvas.gesture, socket) {
                (Some(Gesture::Pan | Gesture::Move(_)), _) => eg::CursorIcon::Grabbing,
                (_, Some(_)) => eg::CursorIcon::Crosshair,
                _ if over.is_some() => eg::CursorIcon::Grab,
                _ => eg::CursorIcon::Default,
            });
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0., VOID);
        let scale = self.canvas.zoom;
        let mut step = 36. * scale;
        while step < 18. {
            step *= 2.;
        }
        let mut x = rect.left() + (self.canvas.offset.x - rect.left()).rem_euclid(step);
        while x < rect.right() {
            let mut y = rect.top() + (self.canvas.offset.y - rect.top()).rem_euclid(step);
            while y < rect.bottom() {
                p.circle_filled(pos2(x, y), 0.85, BAR);
                y += step;
            }
            x += step;
        }
        let mut obstacles = self.graph.nodes.iter().map(|n| self.canvas.bounds(n)).collect::<Vec<_>>();
        obstacles.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        let emphasis =
            if here && self.canvas.gesture.is_none() { over.unwrap_or(self.selected) } else { self.selected };
        for focus in [false, true] {
            for n in &self.graph.nodes {
                for (index, &id) in n.inputs.iter().enumerate() {
                    if id == 0 || focus != (id == emphasis || n.id == emphasis) {
                        continue;
                    }
                    let (a, col) = self.canvas.socket(&self.graph, Socket::Output(id));
                    let (b, _) = self.canvas.socket(&self.graph, Socket::Input(n.id, index));
                    let points = wire_path(a, b, scale, &obstacles);
                    for pair in points.windows(2) {
                        curve(
                            &p,
                            pair[0],
                            pair[1],
                            if focus { 2.2 } else { 1.35 },
                            col.gamma_multiply(if focus { 0.96 } else { 0.51 }),
                            scale,
                        );
                    }
                }
            }
        }
        for selected in [false, true] {
            for node in &self.graph.nodes {
                if selected == (node.id == self.selected) {
                    self.paint_node(&p, node, here.then_some(socket).flatten());
                }
            }
        }
        if here
            && self.canvas.gesture.is_none()
            && let Some(id) = over
        {
            let n = self.graph.node(id).unwrap();
            res.on_hover_ui(|ui| {
                ui.horizontal(|ui| {
                    if let Some(img) = self.preview.tiles.get(&id) {
                        ui.image((img.id(), eg::vec2(64., 64.)));
                    }
                    ui.vertical(|ui| {
                        heading(ui, &n.name);
                        quiet(ui, format!("{}  ·  #{}", n.op.label(), n.id));
                        match socket {
                            Some(Socket::Input(_, i)) => {
                                let value = self.graph.node(n.inputs[i]).map_or("Default", |s| s.name.as_str());
                                ui.label(format!("{}  ←  {value}", n.op.pins()[i].0));
                            }
                            Some(Socket::Output(_)) => {
                                ui.label("Drag to an input to connect");
                            }
                            _ if id != 1 => {
                                ui.label("Double-click to isolate");
                            }
                            _ => {}
                        }
                    });
                });
            });
        }
        if let Some(wire) = self.canvas.wire {
            let (a, col) = self.canvas.socket(&self.graph, wire);
            if matches!(wire, Socket::Output(_)) {
                curve(&p, a, pos, 2.5, col, scale);
            } else {
                curve(&p, pos, a, 2.5, col, scale);
            }
        }
    }
    fn paint_node(&self, p: &eg::Painter, node: &Node, hover: Option<Socket>) {
        let r = self.canvas.bounds(node);
        if !p.clip_rect().intersects(r.expand(9.)) {
            return;
        }
        let z = self.canvas.zoom;
        let active = node.id == self.selected;
        let out = node.id == 1;
        let col = if out { MINT } else { tint(node.op.signal()) };
        let header = Rect::from_min_size(r.min, vec2(r.width(), (30. * z).max(12.0).min(r.height())));
        let rim = if active {
            WARM
        } else if self.solo == Some(node.id) {
            SKY
        } else {
            EDGE
        };
        p.rect_filled(r.translate(vec2(1., 3.)), 5., Color::from_black_alpha(80));
        p.rect_filled(r, 5., PANEL);
        p.rect_filled(header, eg::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, if active { MARK } else { BAR });
        p.rect_stroke(r, 5., Stroke::new(if active { 1.8 } else { 1. }, rim), StrokeKind::Inside);
        let stamp = if out { self.preview.image.as_ref() } else { self.preview.tiles.get(&node.id) };
        if let Some(tex) = stamp {
            let side = if out { 67. } else { 55. };
            let a = r.min + vec2(node.extent().x - side - 12., 38.) * z;
            let tile = Rect::from_min_size(a, eg::Vec2::splat(side * z));
            p.image(tex.id(), tile, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color::WHITE);
        }
        if z >= 0.245 {
            let label = p.with_clip_rect(p.clip_rect().intersect(header.shrink2(vec2(6. * z, 0.))));
            label.text(
                header.left_center() + vec2(10. * z, 0.),
                Align2::LEFT_CENTER,
                &node.name,
                FontId::proportional((14.5 * z).max(if z < 0.4 { 9. } else { 10.5 })),
                if active { WARM } else { TEXT },
            );
            if z >= 0.45 && !out {
                let foot = r.min + vec2(11., node.extent().y - 13.) * z;
                p.text(
                    foot,
                    Align2::LEFT_CENTER,
                    node.op.label(),
                    FontId::proportional((11.5 * z).max(8.)),
                    col,
                );
            }
        }
        let socket = |s: Socket, on: bool| {
            let (at, c) = self.canvas.socket(&self.graph, s);
            let size = (4.6 * z).max(2.5);
            if Some(s) == hover || self.canvas.wire == Some(s) {
                p.circle_filled(at, size + 4., c.gamma_multiply(0.36));
            }
            p.circle(at, size, if on { c } else { FIELD }, Stroke::new(1.35, c));
            at
        };
        for (i, ((name, _), &src)) in node.op.pins().iter().zip(&node.inputs).enumerate() {
            let pos = socket(Socket::Input(node.id, i), src != 0);
            if z >= 0.4 {
                p.text(
                    pos + vec2(11. * z, 0.),
                    Align2::LEFT_CENTER,
                    *name,
                    FontId::proportional((12.5 * z).max(8.)),
                    if src == 0 { SUB } else { TEXT },
                );
            }
        }
        if !out {
            socket(Socket::Output(node.id), true);
        }
    }
}

#[cfg(test)]
mod tests;
