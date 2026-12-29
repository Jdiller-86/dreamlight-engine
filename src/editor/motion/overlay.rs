use super::*;
use egui::{Color32, Painter, PointerButton, Response};
use glam::Vec4Swizzles;
use std::f32::consts::TAU;

struct Drawing<'a> {
    painter: &'a Painter,
    rect: Rect,
    camera: &'a Camera,
}
impl Drawing<'_> {
    fn pixel(&self, p: Vec3) -> Option<Pos2> {
        let uv = self.camera.project(p, self.rect.aspect_ratio())?;
        Some(self.rect.min + vec2(uv.x, uv.y) * self.rect.size())
    }
    fn line(&self, a: Vec3, b: Vec3, width: f32, color: Color32) {
        if let (Some(p), Some(q)) = (self.pixel(a), self.pixel(b)) {
            self.painter.line_segment([p, q], Stroke::new(width + 2.1, Color32::from_black_alpha(155)));
            self.painter.line_segment([p, q], Stroke::new(width, color));
        }
    }
    fn joint(&self, loc: Vec3, r: f32, color: Color32) {
        if let Some(pos) = self.pixel(loc) {
            self.painter.circle_filled(pos, r + 1.4, VOID);
            self.painter.circle_stroke(pos, r, Stroke::new(1.85, color));
        }
    }
}

impl Editor {
    pub(in crate::editor) fn motion_view(
        &mut self,
        p: &Painter,
        r: &Renderer,
        response: &Response,
        accepts: bool,
    ) {
        let m = &mut self.motion;
        let id = self.selection.id();
        let base = self.scene.poses()[&id].model;
        let Some(e) = self.scene.get_mut(id) else {
            return;
        };
        let Some(walk) = &mut e.walker else {
            return;
        };
        let field = r.resources.field.as_deref();
        let path = Course::build(base, walk);
        let view = Drawing { painter: p, rect: self.viewport, camera: &self.camera };
        let frame = walk.sample(&path, field, m.time);
        if m.path {
            let ground = |a: Vec2| Vec3::new(a.x, field.map_or(path.floor, |f| f.height(a)) + 0.04, a.y);
            for pair in path.samples.windows(2) {
                let color = if pair[1].distance <= frame.distance { MINT } else { WARM };
                view.line(ground(pair[0].point), ground(pair[1].point), 2., color);
            }
            let first = path.samples[0];
            let right = first.forward.perp();
            let origin = base.w_axis.xz();
            let forward = (-base.z_axis.xz()).try_normalize().unwrap_or(Vec2::NEG_Y);
            let right0 = forward.perp();
            let to_world = |k: Vec2| ground(origin + (right0 * k.x - forward * k.y) * path.scale);
            let to_local = |p: Vec3| {
                let q = (p.xz() - origin) / path.scale;
                Vec2::new(q.dot(right0), -q.dot(forward))
            };
            let q = ground(first.point);
            view.joint(q, 6., MINT);
            view.line(q, q + Vec3::new(right.x, 0., right.y) * 0.32, 1.5, MINT);
            let mut hot = None;
            let pointer = response.ctx.input(|i| i.pointer.interact_pos());
            let edit = m.page == Page::Route && !e.locked;
            for (i, &k) in walk.route.iter().enumerate() {
                let Some(pos) = view.pixel(to_world(k)) else { continue };
                let close = pointer.is_some_and(|v| pos.distance(v) < 13.) && edit;
                if close {
                    hot = Some(i);
                }
                let ink = if close || m.point == Some(i) { WARM } else { TEXT };
                p.circle_filled(pos, 10., PANEL);
                p.circle_stroke(pos, 10., Stroke::new(1.5, ink));
                p.text(pos, Align2::CENTER_CENTER, (i + 1).to_string(), FontId::monospace(11.), ink);
            }
            let (started, ended) =
                response.ctx.input(|i| (i.pointer.primary_pressed(), !i.pointer.primary_down()));
            if ended {
                m.dragging = None;
            }
            if edit && accepts {
                if m.insert || hot.is_some() || m.dragging.is_some() {
                    response.ctx.set_cursor_icon(eg::CursorIcon::Crosshair);
                }
                if started {
                    m.playing = false;
                    m.dragging = hot;
                    m.point = hot;
                }
                if let (Some(pos), Some(f)) = (pointer, field)
                    && self.viewport.contains(pos)
                    && let Some(hit) = f.raycast(
                        self.camera.position,
                        {
                            let uv = (pos - self.viewport.min) / self.viewport.size();
                            self.camera.ray(Vec2::new(uv.x, uv.y), self.viewport.aspect_ratio())
                        },
                        self.camera.far,
                    )
                {
                    if let Some(i) = m.dragging
                        && let Some(point) = walk.route.get_mut(i)
                    {
                        *point = to_local(hit);
                    } else if m.insert && walk.route.len() < 256 {
                        view.joint(hit, 6., WARM);
                        if started {
                            m.point = Some(walk.route.len());
                            m.dragging = m.point;
                            walk.route.push(to_local(hit));
                        }
                    }
                }
            }
        }
        if !m.rig {
            return;
        }
        let Some(model) = e.mesh.as_ref().and_then(|m| r.resources.model(&m.source)) else {
            return;
        };
        let Ok(solution) = walk.solve(model, e.animation.as_ref(), m.time, &frame) else {
            return;
        };
        let click = accepts && response.clicked_by(PointerButton::Primary) && m.page != Page::Route;
        for (i, leg) in solution.legs.iter().enumerate() {
            let foot = &frame.feet[i];
            let color = if leg.error > 0.001 {
                ALERT
            } else if foot.planted {
                MINT
            } else {
                WARM
            };
            let weight = if m.leg == i { 2.8 } else { 1.45 };
            view.line(leg.hip, leg.knee, weight, color);
            view.line(leg.knee, leg.ankle, weight, color);
            view.joint(leg.hip, 3.8, color);
            view.joint(leg.knee, 4.6, color);
            view.joint(leg.ankle, 4.4, color);
            let radius = walk.legs[i].radius * path.scale;
            let at = |j| {
                let d = Vec2::from_angle(j as f32 * TAU / 16.);
                foot.center + foot.rotation * Vec3::new(d.x * radius, 0.01, d.y * radius)
            };
            for j in 0..16 {
                view.line(at(j), at(j + 1), 1.2, color);
            }
            if let Some(ankle) = view.pixel(leg.ankle) {
                if click && response.interact_pointer_pos().is_some_and(|q| q.distance(ankle) < 18.) {
                    m.leg = i;
                    m.page = Page::Rig;
                }
                if i == m.leg {
                    let y = if ankle.y > self.viewport.bottom() - 38. { -26. } else { 26. };
                    let label = if foot.planted { "planted" } else { "swing" };
                    let txt = p.layout_no_wrap(
                        format!("{}  ·  {label}", walk.legs[i].tip),
                        FontId::proportional(12.),
                        color,
                    );
                    let rect = Rect::from_center_size(ankle + vec2(0., y), txt.size());
                    p.rect_filled(rect.expand2(vec2(6., 3.)), 3., VOID);
                    p.galley(rect.min, txt, color);
                }
            }
        }
    }
}
