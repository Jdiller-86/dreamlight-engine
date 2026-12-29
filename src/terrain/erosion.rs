//! A closed, masked height field. Water carries loose soil down the gradient
//! of the water surface. All outgoing fluxes use the same time slice. Only
//! active cells need water and sediment state. The solver also runs headless
//! so collision, navigation and placement see the same edited terrain.
use super::Field;
use crate::scene::Erosion;
use glam::{Vec2, Vec4};
use std::f32::consts::FRAC_1_SQRT_2;

#[derive(Debug, Default, Clone, Copy)]
pub struct Transport {
    pub removed_m3: f64,
    pub deposited_m3: f64,
    pub cut_m: f32,
    pub fill_m: f32,
}

struct Site {
    cell: usize,
    height: f32,
    area: f32,
    mobility: f32,
    bed: f32,
    water: f32,
    suspended: f32,
}
#[derive(Default, Clone, Copy)]
struct Flux {
    water: f32,
    soil: f32,
    bed: f32,
}

impl Field {
    pub(crate) fn erode(&self, mask: &[f32], recipe: &Erosion) -> (Vec<f32>, Transport) {
        let n = self.stride;
        let mut sites = Vec::new();
        let mut slot = vec![u32::MAX; mask.len()];
        let hardness = Vec4::from_array(recipe.hardness);
        for (i, &weight) in mask.iter().enumerate() {
            if weight < 1e-5 {
                continue;
            }
            let cell = &self.cells[i];
            slot[i] = sites.len() as u32;
            let mobility = (1. - cell.weights.dot(hardness)).clamp(0., 1.);
            sites.push(Site {
                cell: i,
                height: cell.height,
                area: weight,
                mobility,
                bed: 0.,
                water: 0.,
                suspended: 0.,
            });
        }
        let mut delta = vec![Flux::default(); sites.len()];
        // Treat the mask boundary and terrain edge as closed. This also
        // prevents material on one side of a painted gap leaping over it.
        let step = self.step;
        for _ in 0..recipe.cycles {
            for site in &mut sites {
                site.water += recipe.rain_mm * 0.001 * site.area;
            }
            delta.fill(Flux::default());
            for (a, s) in sites.iter().enumerate() {
                let mut exits = [(0usize, 0f32); 8];
                let mut count = 0;
                let mut total = 0.;
                let mut grade = 0.;
                let mut drop = 0_f32;
                let x = s.cell % n;
                let z = s.cell / n;
                for v in z.saturating_sub(1)..=(z + 1).min(n - 1) {
                    for u in x.saturating_sub(1)..=(x + 1).min(n - 1) {
                        let index = v * n + u;
                        let id = slot[index];
                        if id == u32::MAX || index == s.cell {
                            continue;
                        }
                        let b = id as usize;
                        let dest = &sites[b];
                        let bed_drop = (s.height - dest.height) + (s.bed - dest.bed);
                        let head = bed_drop + (s.water - dest.water);
                        if head <= 0. {
                            continue;
                        }
                        let diagonal = u != x && v != z;
                        if diagonal && slot[z * n + u] == u32::MAX && slot[v * n + x] == u32::MAX {
                            continue;
                        }
                        let inv = if diagonal { FRAC_1_SQRT_2 } else { 1. };
                        let slope = head * inv;
                        let weight = slope * slope * dest.area;
                        exits[count] = (b, weight);
                        count += 1;
                        total += weight;
                        grade += weight * bed_drop.max(0.) * inv;
                        drop = drop.max(head);
                    }
                }
                // Cap transport at a fraction of the available head to keep
                // a shallow pool from oscillating between adjacent cells.
                let outgoing = if total > 1e-16 { (s.water * 0.81).min(drop * 0.43) } else { 0. };
                let slope = grade / (total * step).max(1e-16);
                let capacity = outgoing * recipe.carry * slope / (slope + 0.29);
                let change = if capacity > s.suspended {
                    // Resist cutting below the local mobile layer or cutting
                    // through the floor of the next pool in a single step.
                    let available = (recipe.depth * s.area + s.bed).max(0.);
                    ((capacity - s.suspended) * s.mobility * 0.74).min(available).min(slope * step * 0.32)
                } else {
                    (capacity - s.suspended) * 0.72
                };
                let carry = (s.suspended + change) * outgoing / s.water.max(1e-12);
                delta[a].water -= outgoing;
                delta[a].soil += change;
                delta[a].bed -= change;
                if outgoing > 0. {
                    let amounts = Vec2::new(outgoing, carry) / total;
                    for &(b, weight) in &exits[..count] {
                        delta[b].water += amounts.x * weight;
                        // A receiver can have up to eight incoming streams.
                        // Share its remaining settling volume among them so
                        // sediment backs up upstream of a full pool. Excess
                        // stays suspended in the sender. No mass is discarded.
                        let dest = &sites[b];
                        let room = (recipe.fill * dest.area - dest.bed - dest.suspended).max(0.);
                        let passed = (amounts.y * weight).min(room * 0.125);
                        delta[a].soil -= passed;
                        delta[b].soil += passed;
                    }
                }
            }
            for (s, d) in sites.iter_mut().zip(&delta) {
                s.water = (s.water + d.water).max(0.) * (1. - recipe.infiltration);
                s.suspended = (s.suspended + d.soil).max(0.);
                s.bed += d.bed;
            }
        }
        let mut moved = vec![0.; mask.len()];
        let mut report = Transport::default();
        let area = f64::from(step).powi(2);
        for s in sites {
            // Anything left in solution settles locally when the water dries.
            let change = s.bed + s.suspended;
            moved[s.cell] = change;
            report.cut_m = report.cut_m.max(-change);
            report.fill_m = report.fill_m.max(change);
            report.removed_m3 += f64::from((-change).max(0.)) * area;
            report.deposited_m3 += f64::from(change.max(0.)) * area;
        }
        (moved, report)
    }
}
