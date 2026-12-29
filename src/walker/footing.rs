//! Project the bottom envelope of a rigid end-effector onto the *rendered*
//! terrain. This path is meant for the editor and offline checks only.
use super::*;
use crate::{
    assets::Model,
    render::{Options, Renderer},
};
use anyhow::Context;

const SIDE: usize = 65;

#[derive(Clone, Debug, Serialize)]
pub struct Footing {
    pub joint: String,
    pub time: f32,
    pub planted: bool,
    pub samples: usize,
    /// Minimum sole Y minus terrain Y in metres. Negative is inside the ground.
    pub clearance: f32,
    pub center: Vec3,
    pub closest: Vec3,
    pub contact_fraction: f32,
    pub buried_fraction: f32,
    pub peak_pressure: f32,
}
pub struct Underside {
    pub footing: Footing,
    pub spacing: f32,
    /// Signed vertical distances in row-major world XZ order. Empty space is infinity.
    pub gaps: Vec<f32>,
    pub side: usize,
}
struct Grid {
    low: Vec2,
    step: f32,
    heights: Vec<f32>,
}
impl Grid {
    fn point(&self, k: usize) -> Vec2 {
        self.low + Vec2::new((k % SIDE) as f32, (k / SIDE) as f32) * self.step
    }
    fn raster(&mut self, tri: [Vec3; 3]) {
        let [a, b, c] = tri;
        let u = b - a;
        let v = c - a;
        let area = u.xz().perp_dot(v.xz());
        if area.abs() < 1e-12 {
            return;
        }
        let lo = ((a.min(b).min(c).xz() - self.low) / self.step).ceil().max(Vec2::ZERO);
        let hi = ((a.max(b).max(c).xz() - self.low) / self.step).floor().min(Vec2::splat((SIDE - 1) as f32));
        if lo.x > hi.x || lo.y > hi.y {
            return;
        }
        for y in lo.y as usize..=hi.y as usize {
            for x in lo.x as usize..=hi.x as usize {
                let k = y * SIDE + x;
                let d = self.point(k) - a.xz();
                let s = d.perp_dot(v.xz()) / area;
                let t = u.xz().perp_dot(d) / area;
                if s >= -1e-5 && t >= -1e-5 && s + t <= 1.00001 {
                    self.heights[k] = self.heights[k].min(a.y + s * u.y + t * v.y);
                }
            }
        }
    }
}

impl Walker {
    pub fn underside(
        &self,
        r: &Renderer,
        model: &Model,
        pose: &Frame,
        solution: &Solution,
        index: usize,
    ) -> Result<Underside> {
        let leg = self.legs.get(index).context("Select a bound leg")?;
        let foot = pose.feet.get(index).context("Missing foot pose")?;
        let tip = solution.legs.get(index).context("Missing solved foot")?.chain.tip;
        let matrix = pose.model * solution.globals[tip];
        let radius = leg.radius * pose.model.x_axis.truncate().length();
        underneath(
            r,
            model,
            Pad { center: foot.center, tip, matrix, radius, time: pose.time, planted: foot.planted },
        )
    }
}

struct Pad {
    tip: usize,
    matrix: Mat4,
    center: Vec3,
    radius: f32,
    time: f32,
    planted: bool,
}
fn underneath(r: &Renderer, model: &Model, pad: Pad) -> Result<Underside> {
    let Pad { tip, matrix, center, radius, time, planted } = pad;
    ensure!(radius > 0., "Choose a positive pad radius");
    let half = radius * 1.32;
    let mut grid = Grid {
        low: center.xz() - half,
        step: half * 2. / (SIDE - 1) as f32,
        heights: vec![f32::INFINITY; SIDE * SIDE],
    };
    for part in model.parts.iter().filter(|p| p.skin.is_none() && p.node == tip) {
        let verts = &part.geometry.vertices;
        for tri in part.geometry.indices.as_chunks::<3>().0 {
            grid.raster((*tri).map(|j| matrix.transform_point3(verts[j as usize].p())));
        }
    }
    let ids: Vec<_> = grid.heights.iter().enumerate().filter_map(|(i, h)| h.is_finite().then_some(i)).collect();
    ensure!(!ids.is_empty(), "Attach a rigid foot mesh to {} to inspect its sole", model.rig.names[tip]);
    let points: Vec<_> = ids.iter().map(|&i| grid.point(i)).collect();
    let measured = r.ground_samples(&points)?;
    let mut clearance = f32::INFINITY;
    let mut closest = Vec3::ZERO;
    let mut buried = 0;
    let mut touching = 0;
    let mut peak_pressure = 0.0f32;
    let samples = ids.len();
    for (i, ground) in ids.into_iter().zip(measured) {
        let y = grid.heights[i];
        let gap = y - ground.height;
        if gap < clearance {
            clearance = gap;
            closest = at(grid.point(i), y);
        }
        grid.heights[i] = gap;
        buried += usize::from(gap < -0.003);
        touching += usize::from(gap.abs() <= 0.003);
        peak_pressure = peak_pressure.max(ground.pressure);
    }
    Ok(Underside {
        footing: Footing {
            joint: model.rig.names[tip].clone(),
            time,
            planted,
            samples,
            clearance,
            center,
            closest,
            contact_fraction: touching as f32 / samples as f32,
            buried_fraction: buried as f32 / samples as f32,
            peak_pressure,
        },
        gaps: grid.heights,
        side: SIDE,
        spacing: grid.step,
    })
}

#[derive(Debug, Serialize)]
pub struct GroundReport {
    pub stances: usize,
    pub samples: usize,
    pub max_penetration: f32,
    pub max_hover: f32,
    pub mean_abs_clearance: f32,
    pub contacts: Vec<Footing>,
}
/// Inspect each new planting once, with the camera following at a fixed offset.
/// Starting stances are measured before the first landing.
pub fn survey(r: &mut Renderer, scene: &Scene, object: Id, quality: Quality) -> Result<GroundReport> {
    let e = scene.get(object).context("Select an object with a walking rig")?;
    if e.mount.is_some() {
        return survey_stand(r, scene, e, quality);
    }
    let w = e.walker.as_ref().context("Choose a walker or an adjustable stand")?;
    let source = &e.mesh.as_ref().context("Missing model")?.source;
    let home = scene.poses()[&object].model;
    let course = Course::build(home, w);
    r.prepare(scene)?;
    let field = r.resources.field.clone().context("Add terrain under the rig")?;
    let mut times = vec![0.];
    let landings = w.contacts(&course, Some(&field), 0.0..course.duration(w), 1025);
    ensure!(landings.len() <= 1024, "Survey up to 1024 landings per route");
    for l in &landings {
        times.push((l.time + 0.0001).min(course.duration(w)));
    }
    times.dedup_by(|a, b| (*a - *b).abs() < 0.00001);
    let mut last = vec![None; w.legs.len()];
    let mut contacts = Vec::new();
    for time in times {
        let frame = w.sample(&course, Some(&field), time);
        let center = frame.model.w_axis.truncate();
        let mut camera =
            Camera { position: center + Vec3::new(0.52, 0.18, 1.14) * course.scale, ..Default::default() };
        camera.aim(center - Vec3::Y * (0.7 * w.height * course.scale));
        r.render(
            scene,
            &camera,
            &Options { time, preview_actor: Some(object), quality, ..Default::default() },
        )?;
        let model = r.resources.model(source).context("Load the walking model")?;
        let solution = w.solve(model, e.animation.as_ref(), time, &frame)?;
        for (index, f) in frame.feet.iter().enumerate() {
            if !f.planted || last[index] == Some(f.station) {
                continue;
            }
            last[index] = Some(f.station);
            contacts.push(w.underside(r, model, &frame, &solution, index)?.footing);
        }
    }
    ensure!(!contacts.is_empty(), "The route has no planted feet");
    Ok(report(contacts))
}
fn report(contacts: Vec<Footing>) -> GroundReport {
    GroundReport {
        stances: contacts.len(),
        samples: contacts.iter().map(|p| p.samples).sum(),
        max_hover: contacts.iter().map(|p| p.clearance).fold(0., f32::max),
        max_penetration: contacts.iter().map(|p| -p.clearance).fold(0., f32::max),
        mean_abs_clearance: contacts.iter().map(|p| p.clearance.abs()).sum::<f32>() / contacts.len() as f32,
        contacts,
    }
}

fn survey_stand(r: &mut Renderer, scene: &Scene, e: &Entity, quality: Quality) -> Result<GroundReport> {
    let poses = scene.poses();
    let pose = poses[&e.id];
    ensure!(pose.active && pose.visible, "Choose a visible stand");
    let mesh = e.mesh.as_ref().context("Choose a supported model")?;
    r.prepare(scene)?;
    let feet = r.resources.stand(e.id).context("The stand needs terrain")?.feet.clone();
    let mut contacts = Vec::new();
    for foot in feet {
        let mut camera = Camera { position: foot.center + Vec3::new(0.45, 0.34, 0.78), ..Default::default() };
        camera.aim(foot.center);
        r.render(scene, &camera, &Options { quality, ..Default::default() })?;
        let fit = r.resources.stand(e.id).context("Missing stand")?;
        let model = r.resources.model(&mesh.source).context("Missing stand model")?;
        let pad = Pad {
            tip: foot.node,
            center: foot.center,
            radius: foot.radius,
            time: 0.,
            planted: foot.inside && foot.shortfall.abs() <= 0.00001,
            matrix: pose.model * fit.globals[foot.node],
        };
        contacts.push(underneath(r, model, pad)?.footing);
    }
    ensure!(!contacts.is_empty(), "No support groups");
    Ok(report(contacts))
}
