//! An analytic fixture designer. Encode as ordinary Type C data for other
//! readers. A private informational label lets Studio recover the sliders.
use super::*;
use serde::{Deserialize, Serialize};
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub width: f32,
    pub height: f32,
    pub tilt: f32,
    pub edge: f32,
    pub split: f32,
}
impl Default for Shape {
    fn default() -> Self {
        Self { width: 60., height: 26., tilt: -6., edge: 2., split: 0. }
    }
}
impl Shape {
    pub(super) fn valid(&self) -> bool {
        (5.0..=150.).contains(&self.width)
            && (5.0..=150.).contains(&self.height)
            && (-55.0..=55.).contains(&self.tilt)
            && (1.0..=8.).contains(&self.edge)
            && (0.0..=50.).contains(&self.split)
    }
    /// Two symmetric lobes, with a controllable vertical aim. Width and
    /// height specify full width at half maximum of a single uncut lobe.
    pub fn relative(&self, polar: f32, azimuth: f32) -> f32 {
        if !(0.0..90.).contains(&polar) {
            return 0.;
        }
        let (s, c) = azimuth.to_radians().sin_cos();
        let x = (polar * c).abs() - self.split;
        let y = polar * s - self.tilt;
        let d2 = (2. * x / self.width).powi(2) + (2. * y / self.height).powi(2);
        let t = ((90. - polar) * 0.2).clamp(0., 1.);
        (-d2.powf(0.5 * self.edge)).exp2() * t * t * (3. - 2. * t)
    }
    pub fn encode(&self, peak: f32) -> Result<String> {
        ensure!(self.valid() && (0.001..=1e9).contains(&peak), "Invalid beam shape or peak");
        let mut file = String::from(
            "IESNA:LM-63-2002\n[TEST] VIRTUAL\n[TESTLAB] Dreamlight\n[MANUFAC] Dreamlight\n[LUMCAT] Studio beam\n",
        );
        writeln!(file, "[_DREAMLIGHT] {}", serde_json::to_string(self)?)?;
        // Record absolute photometry with a 1 degree polar spacing. Insert
        // both 0 and 360 degrees so ordinary readers can close the seam.
        file.push_str("TILT=NONE\n1 -1 1 91 181 1 2 0 0 0\n1 1 0\n");
        for (n, step) in [(90, 1), (360, 2)] {
            for x in (0..=n).step_by(step) {
                write!(file, "{x}{}", if x == n || x % (20 * step) == 19 * step { "\n" } else { " " })?;
            }
        }
        let mut output = Vec::with_capacity(181 * 91);
        let mut largest = 0_f32;
        for c in (0..=360).step_by(2) {
            for v in 0..=90 {
                let sample = self.relative(v as f32, (c % 360) as f32);
                largest = largest.max(sample);
                output.push(sample);
            }
        }
        ensure!(largest > 0., "No light in this angular range");
        for row in output.as_chunks::<91>().0 {
            for part in row.chunks(12) {
                for sample in part {
                    write!(file, "{:.6} ", sample / largest * peak)?;
                }
                file.pop();
                file.push('\n');
            }
        }
        Ok(file)
    }
    pub fn save(&self, root: &Path, peak: f32) -> Result<String> {
        let bytes = self.encode(peak)?;
        Profile::parse(&bytes)?;
        crate::project::save_recipe(root, "Beam", "ies", bytes.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authored_beams_are_editable_and_preserve_scale() -> Result<()> {
        let root = tempfile::tempdir()?;
        let shape = Shape { width: 44., height: 20., tilt: 0., ..Default::default() };
        let key = shape.save(root.path(), 147.)?;
        assert_eq!(shape.save(root.path(), 147.)?, key);
        let p = Profile::load(&root.path().join(&key))?;
        assert_eq!(p.design, Some(shape));
        assert_eq!(p.peak, 147.);
        for (polar, az) in [(22., 0.), (10., 90.), (22., 180.), (10., 270.)] {
            assert!((p.candela(polar, az) - 73.5).abs() < 0.001);
        }
        let other = Shape { split: 28., ..shape }.save(root.path(), 147.)?;
        assert_ne!(key, other);
        assert!(root.path().join(&key).is_file());
        Ok(())
    }
}
