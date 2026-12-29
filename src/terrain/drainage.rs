//! A multiple-flow-direction drainage mask on the authored height field.
//! Use the result to drive deposition, cuts, vegetation and surface response.
//! It measures upstream contribution. It is not a time-stepped fluid solver.
use super::Field;
use rayon::prelude::*;
use std::f32::consts::{FRAC_1_SQRT_2, SQRT_2};

impl Field {
    /// Effective upstream area per unit contour width in metres. Each cell
    /// contributes one cell width. Rainfall is split between strictly lower
    /// neighbours by squared downward grade. Closed pits retain their inflow.
    /// Exponential absorption uses travelled distance, including diagonals.
    pub fn runoff(&self, travel: f32) -> Vec<f32> {
        let n = self.stride;
        let count = self.cells.len();
        let mut sorted: Vec<_> = (0..count as u32).collect();
        // Total order matters here. Equal-height sources could otherwise add
        // floating point terms to a lower cell in different orders per run.
        sorted.par_sort_unstable_by(|a, b| {
            self.cells[*b as usize].height.total_cmp(&self.cells[*a as usize].height).then_with(|| a.cmp(b))
        });
        let mut incoming = vec![0.; count];
        let ratio = -self.step / travel.max(0.00001);
        let attenuation = [ratio.exp(), (ratio * SQRT_2).exp()];
        for i in sorted {
            let i = i as usize;
            let x = i % n;
            let y = i / n;
            let h = self.cells[i].height;
            let mut routes = [(0, 0., 0); 8];
            let mut end = 0;
            let mut total = 0.;
            for row in y.saturating_sub(1)..=(y + 1).min(n - 1) {
                for col in x.saturating_sub(1)..=(x + 1).min(n - 1) {
                    let j = row * n + col;
                    let dh = h - self.cells[j].height;
                    if dh <= 0. {
                        continue;
                    }
                    let diagonal = usize::from(row != y && col != x);
                    let g = dh * if diagonal != 0 { FRAC_1_SQRT_2 } else { 1. };
                    let w = g * g;
                    total += w;
                    routes[end] = (j, w, diagonal);
                    end += 1;
                }
            }
            if total < 1.0e-14 {
                continue;
            }
            let flux = (incoming[i] + self.step) / total;
            for &(j, w, diagonal) in &routes[..end] {
                incoming[j] += flux * w * attenuation[diagonal];
            }
        }
        incoming
    }
}

#[cfg(test)]
mod tests {
    use crate::{scene::*, terrain::Field};
    use std::path::Path;
    #[test]
    fn drainage_has_no_flat_cycles_and_collects_in_the_channel() {
        let t = Terrain { size: 16., resolution: 32, ..Default::default() };
        let mut f = Field::load(&t, Path::new(".")).unwrap();
        assert!(f.runoff(4.).iter().all(|v| *v == 0.));
        let n = f.stride;
        for (i, sample) in f.cells.iter_mut().enumerate() {
            sample.height = ((i % n) as f32 - 16.).abs() * 0.17 + (i / n) as f32 * 0.032;
        }
        let flow = f.runoff(5.);
        let p = 12 * n + 16;
        assert!(flow[p] > flow[p - 5] * 3.);
        assert!(flow[p] > f.runoff(0.5)[p]);
        assert_eq!(flow, f.runoff(5.));
        assert!(flow.iter().all(|v| v.is_finite() && *v >= 0.));
        assert_eq!(flow[n * n - 1], 0.);
    }

    #[test]
    fn isolated_basin_conserves_water_excluding_absorption() {
        let t = Terrain { size: 16., resolution: 16, ..Default::default() };
        let mut f = Field::load(&t, Path::new(".")).unwrap();
        let center = f.cells.len() / 2;
        f.cells[center].height = -1.;
        let travel = 3.8_f32;
        let expected = 4. * ((-1. / travel).exp() + (-std::f32::consts::SQRT_2 / travel).exp());
        let flow = f.runoff(travel);
        assert!((flow[center] - expected).abs() < 0.00001);
        assert_eq!(flow[center], flow.iter().sum::<f32>());
    }
}
