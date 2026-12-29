//! Walkability grid, obstacle inflation and eight-connected A* with no diagonal corner cutting.
use crate::{
    scene::*,
    terrain::{Field, Placement, scatter},
};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
};

pub struct Navigation {
    pub side: usize,
    pub cell: f32,
    pub origin: Vec2,
    heights: Vec<f32>,
    blocked: Vec<bool>,
}
impl Navigation {
    pub fn bake(scene: &Scene, field: Option<&Field>, radius: f32) -> Self {
        Self::bake_with(scene, field, radius, |_| None)
    }
    pub fn bake_with<'a>(
        scene: &Scene,
        field: Option<&Field>,
        radius: f32,
        placed: impl Fn(Id) -> Option<&'a [Placement]>,
    ) -> Self {
        let width = field.map_or(256., |f| f.spec.size);
        let side = (width / 0.72).ceil().clamp(16., 384.) as usize;
        let mut nav = Self {
            side,
            cell: width / side as f32,
            origin: Vec2::splat(-width * 0.5),
            heights: vec![0.; side * side],
            blocked: vec![false; side * side],
        };
        if let Some(f) = field {
            for i in 0..side * side {
                let p = nav.center(i);
                let h = f.height(p);
                nav.heights[i] = h;
                nav.blocked[i] = f.normal(p).y < 0.68
                    || (scene.environment.water && h < scene.environment.water_height - 0.32);
            }
        }
        let poses = scene.poses();
        for e in &scene.entities {
            let Some(b) = &e.body else { continue };
            let Some(p) = poses.get(&e.id) else { continue };
            if !p.active || b.sensor || e.agent.is_some() || b.motion != MotionType::Static {
                continue;
            }
            let mut stamp = |m: glam::Mat4| {
                let center = m.transform_point3(b.offset);
                let half = glam::Mat3::from_mat4(m).abs() * b.extents;
                let extent = half.xz() + Vec2::splat(radius);
                let lo = nav.coord(center.xz() - extent);
                let hi = nav.coord(center.xz() + extent);
                for y in lo.1..=hi.1 {
                    for x in lo.0..=hi.0 {
                        let i = y * side + x;
                        if center.y + half.y > nav.heights[i] + 0.30
                            && center.y - half.y < nav.heights[i] + 1.85
                        {
                            nav.blocked[i] = true;
                        }
                    }
                }
            };
            if let Some(s) = &e.scatter {
                let generated;
                let set = if let Some(set) = placed(e.id) {
                    set
                } else {
                    generated = scatter(s, p.model, field);
                    generated.as_slice()
                };
                for item in set {
                    stamp(item.model);
                }
            } else {
                stamp(p.model);
            }
        }
        nav
    }
    fn center(&self, i: usize) -> Vec2 {
        self.origin + (Vec2::new((i % self.side) as f32, (i / self.side) as f32) + Vec2::splat(0.5)) * self.cell
    }
    fn coord(&self, p: Vec2) -> (usize, usize) {
        let v = ((p - self.origin) / self.cell).floor().clamp(Vec2::ZERO, Vec2::splat((self.side - 1) as f32));
        (v.x as usize, v.y as usize)
    }
    pub fn point(&self, i: usize) -> Vec3 {
        let p = self.center(i);
        Vec3::new(p.x, self.heights[i], p.y)
    }
    pub fn walkable(&self, i: usize) -> bool {
        !self.blocked[i]
    }
    fn nearest(&self, p: Vec2) -> Option<usize> {
        let (x, y) = self.coord(p);
        for ring in 0..8 {
            let mut best = None;
            let mut dist = f32::MAX;
            for z in y.saturating_sub(ring)..=(y + ring).min(self.side - 1) {
                for a in x.saturating_sub(ring)..=(x + ring).min(self.side - 1) {
                    let i = z * self.side + a;
                    if !self.blocked[i] && self.center(i).distance_squared(p) < dist {
                        best = Some(i);
                        dist = self.center(i).distance_squared(p);
                    }
                }
            }
            if best.is_some() {
                return best;
            }
        }
        None
    }
    pub fn path(&self, start: Vec3, end: Vec3) -> Vec<Vec3> {
        let (Some(start), Some(goal)) = (self.nearest(start.xz()), self.nearest(end.xz())) else {
            return vec![];
        };
        let mut prev = vec![usize::MAX; self.heights.len()];
        let mut cost = vec![u32::MAX; self.heights.len()];
        let mut open = BinaryHeap::new();
        let heuristic = |i: usize| {
            let x = (goal % self.side).abs_diff(i % self.side);
            let y = (goal / self.side).abs_diff(i / self.side);
            (10 * x.max(y) + 4 * x.min(y)) as u32
        };
        open.push(Reverse((heuristic(start), start)));
        cost[start] = 0;
        while let Some(Reverse((f, i))) = open.pop() {
            if i == goal {
                break;
            }
            if f != cost[i] + heuristic(i) {
                continue;
            }
            let x = i % self.side;
            let y = i / self.side;
            for z in y.saturating_sub(1)..=(y + 1).min(self.side - 1) {
                for a in x.saturating_sub(1)..=(x + 1).min(self.side - 1) {
                    let j = z * self.side + a;
                    if j == i || self.blocked[j] {
                        continue;
                    }
                    let diagonal = x != a && y != z;
                    if diagonal && (self.blocked[y * self.side + a] || self.blocked[z * self.side + x]) {
                        continue;
                    }
                    let step = (self.heights[j] - self.heights[i]).abs();
                    if step > self.cell * 1.14 {
                        continue;
                    }
                    let g = cost[i] + if diagonal { 14 } else { 10 } + (step * 6.) as u32;
                    if g < cost[j] {
                        cost[j] = g;
                        prev[j] = i;
                        open.push(Reverse((g + heuristic(j), j)));
                    }
                }
            }
        }
        if cost[goal] == u32::MAX {
            return vec![];
        }
        let mut path = vec![self.point(goal)];
        let mut i = goal;
        let mut last = 0;
        while i != start {
            let dir = prev[i] as isize - i as isize;
            if last != 0 && dir != last {
                path.push(self.point(i));
            }
            last = dir;
            i = prev[i];
        }
        path.reverse();
        path
    }
}
#[derive(Default)]
struct Route {
    waypoint: usize,
    path: Vec<Vec3>,
    next: usize,
    rethink: f32,
}
#[derive(Default)]
pub struct Steering {
    pub nav: Option<Navigation>,
    routes: HashMap<Id, Route>,
    pub(crate) surfaces: HashMap<Id, Vec<Placement>>,
}
impl Steering {
    pub fn tick(&mut self, scene: &mut Scene, field: Option<&Field>, player: Vec3, dt: f32) {
        if !scene.entities.iter().any(|e| e.agent.is_some() && e.active) {
            return;
        }
        let radius =
            scene.entities.iter().filter_map(|e| e.agent.as_ref().map(|a| a.radius)).fold(0.1, f32::max);
        let grid = self.nav.get_or_insert_with(|| {
            Navigation::bake_with(scene, field, radius, |id| self.surfaces.get(&id).map(Vec::as_slice))
        });
        let poses = scene.poses();
        for e in &mut scene.entities {
            let Some(agent) = &e.agent else { continue };
            if !poses.get(&e.id).is_some_and(|p| p.active) || e.parent != 0 {
                continue;
            }
            let route = self.routes.entry(e.id).or_default();
            let p = e.transform.position;
            let target =
                poses.get(&agent.target).filter(|_| agent.target != 0).map_or(player, |p| p.position());
            let dist = target.xz().distance(p.xz());
            let goal = match agent.behavior {
                Behavior::Follow => {
                    if dist < agent.radius + 0.8 {
                        continue;
                    } else {
                        target
                    }
                }
                Behavior::Flee => {
                    if dist >= agent.range {
                        continue;
                    } else {
                        p + (p - target).normalize_or_zero() * agent.range
                    }
                }
                Behavior::Guard if dist < agent.range && dist > 1.3 => target,
                _ => {
                    if agent.path.is_empty() {
                        continue;
                    }
                    let mut q = agent.path[route.waypoint % agent.path.len()];
                    if p.xz().distance(q.xz()) < grid.cell * 1.25 {
                        route.waypoint = (route.waypoint + 1) % agent.path.len();
                        route.rethink = 0.;
                        q = agent.path[route.waypoint];
                    }
                    q
                }
            };
            route.rethink -= dt;
            if route.rethink <= 0. {
                route.path = grid.path(p, goal);
                route.next = 0;
                route.rethink = 0.65 + 0.031 * (e.id % 7) as f32;
            }
            while route.next < route.path.len() && p.xz().distance(route.path[route.next].xz()) < 0.17 {
                route.next += 1;
            }
            if let Some(q) = route.path.get(route.next) {
                let v = q.xz() - p.xz();
                let xy = p.xz() + v.normalize_or_zero() * (agent.speed * dt).min(v.length());
                e.transform.position = Vec3::new(xy.x, field.map_or(0., |f| f.height(xy)) + agent.height, xy.y);
                e.transform.rotation.y = (-v.x).atan2(-v.y).to_degrees();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_around_inflated_box() {
        let mut s = Scene { terrain: None, ..Default::default() };
        let mut wall = Entity::new(1, "Wall", Vec3::Y);
        wall.body = Some(Body { extents: Vec3::new(0.8, 1., 4.), ..Default::default() });
        s.entities.push(wall);
        let nav = Navigation::bake(&s, None, 0.42);
        let path = nav.path(Vec3::X * -5., Vec3::X * 5.);
        assert!(path.iter().any(|p| p.z.abs() > 4.4) && path.last().unwrap().x > 4.);
    }
}
