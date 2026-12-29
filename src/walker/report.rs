//! Quantify the solved transforms of every foot through an entire route.
//! Distances are in metres, including the maximum drift within one stance.
use super::*;
use crate::assets::Model;
use anyhow::Context;

#[derive(Debug, Serialize)]
pub struct Report {
    pub samples: usize,
    pub duration: f32,
    pub length: f32,
    pub stride: f32,
    pub min_support: usize,
    pub max_slip: f32,
    pub max_miss: f32,
    pub max_penetration: f32,
    pub max_hover: f32,
    pub max_center_gap: f32,
    pub legs: Vec<ContactReport>,
}
#[derive(Debug, Default, Serialize)]
pub struct ContactReport {
    pub joint: String,
    pub landings: usize,
    pub plants: usize,
    pub max_slip: f32,
    pub max_miss: f32,
    pub max_penetration: f32,
    pub max_hover: f32,
    pub max_center_gap: f32,
    pub worst_reach_time: f32,
}
impl Walker {
    pub fn report(
        &self,
        model: &Model,
        animation: Option<&Animation>,
        course: &Course,
        field: Option<&Field>,
        fps: u32,
    ) -> Result<Report> {
        ensure!((1..=480).contains(&fps), "Choose a sample rate between 1 and 480 Hz");
        ensure!(!self.legs.is_empty(), "Bind at least one foot");
        let duration = course.duration(self);
        ensure!(
            duration.is_finite() && duration * fps as f32 <= 500_000.,
            "Choose a lower sample rate for this long path"
        );
        let samples = (duration * fps as f32).ceil() as usize + 1;
        let mut legs: Vec<_> =
            self.legs.iter().map(|l| ContactReport { joint: l.tip.clone(), ..Default::default() }).collect();
        let mut anchors = vec![None::<(f32, Vec3)>; legs.len()];
        let mut min_support = legs.len();
        for tick in 0..samples {
            let t = (tick as f32 / fps as f32).min(duration);
            let frame = self.sample(course, field, t);
            let solution =
                self.solve(model, animation, t, &frame).with_context(|| format!("Gait sample {tick}"))?;
            let mut support = 0;
            for (i, leg) in solution.legs.iter().enumerate() {
                let foot = &frame.feet[i];
                let info = &mut legs[i];
                // Measure the actual animated joint, independently of the IK intention.
                let matrix = frame.model * solution.globals[leg.chain.tip];
                let ankle = matrix.w_axis.truncate();
                let error = ankle.distance(foot.ankle);
                ensure!(error.is_finite(), "Invalid joint transform for {} at {t}", info.joint);
                if error > info.max_miss {
                    info.max_miss = error;
                    info.worst_reach_time = t;
                }
                let (_, orientation, _) = model.rest[leg.chain.tip].to_scale_rotation_translation();
                let up = matrix.transform_vector3(orientation.inverse() * Vec3::Y).normalize_or_zero();
                let p = ankle - up * self.legs[i].plant.y * course.scale;
                let (_, turn, _) = matrix.to_scale_rotation_translation();
                let h = Surface { field, floor: course.floor }.contact(
                    p.xz(),
                    turn * orientation.inverse(),
                    self.legs[i].radius * course.scale,
                );
                info.max_penetration = info.max_penetration.max(h - p.y);
                if !foot.planted {
                    anchors[i] = None;
                    continue;
                }
                support += 1;
                info.plants += 1;
                info.max_hover = info.max_hover.max(p.y - h);
                let center = field.map_or(course.floor, |f| f.height(p.xz()));
                info.max_center_gap = info.max_center_gap.max(p.y - center);
                if let Some((station, start)) = anchors[i]
                    && station == foot.station
                {
                    info.max_slip = info.max_slip.max(start.distance(p));
                } else {
                    if tick != 0 {
                        info.landings += 1;
                    }
                    anchors[i] = Some((foot.station, p));
                }
            }
            min_support = min_support.min(support);
        }
        let peak = |f: fn(&ContactReport) -> f32| legs.iter().map(f).fold(0., f32::max);
        Ok(Report {
            samples,
            duration,
            length: course.length,
            stride: course.stride(self),
            min_support,
            max_miss: peak(|l| l.max_miss),
            max_slip: peak(|l| l.max_slip),
            max_penetration: peak(|l| l.max_penetration),
            max_hover: peak(|l| l.max_hover),
            max_center_gap: peak(|l| l.max_center_gap),
            legs,
        })
    }
}
