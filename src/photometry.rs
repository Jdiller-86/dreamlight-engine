//! LM-63 Type C photometric webs. Preserve the measured angles for plots
//! and flux integration. Only the GPU copy is resampled and peak-normalized.
use anyhow::{Context, Result, ensure};
use std::{fs::File, io::Read, path::Path};

mod shape;
pub use shape::Shape;
pub const MAX_PROFILES: usize = 64;
const MAX_BYTES: usize = 8 << 20;
const MAX_SAMPLES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symmetry {
    Axial,
    Quadrant,
    Bilateral,
    Full,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub name: String,
    pub peak: f32,
    pub lumens: f64,
    pub symmetry: Symmetry,
    pub design: Option<Shape>,
    vertical: Vec<f32>,
    horizontal: Vec<f32>,
    data: Vec<f32>,
}

fn interval(axis: &[f32], x: f32) -> (usize, usize, f32) {
    let j = axis.partition_point(|&a| a < x);
    if j == 0 {
        (0, 0, 0.)
    } else if j == axis.len() {
        (j - 1, j - 1, 0.)
    } else {
        (j - 1, j, (x - axis[j - 1]) / (axis[j] - axis[j - 1]))
    }
}

impl Profile {
    pub fn load(file: &Path) -> Result<Self> {
        let mut bytes = vec![];
        File::open(file)?.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX_BYTES, "IES file exceeds 8 MiB");
        // Labels in legacy files can be in local encodings. The numeric
        // record still uses ASCII and is validated independently.
        Self::parse(&String::from_utf8_lossy(&bytes)).with_context(|| format!("Read {}", file.display()))
    }
    pub fn parse(text: &str) -> Result<Self> {
        ensure!(text.len() <= MAX_BYTES, "IES file exceeds 8 MiB");
        let mut lines = text.trim_start_matches('\u{feff}').split(['\n', '\r']);
        let mut name = String::new();
        let mut design = None;
        loop {
            let line = lines.next().context("Missing IES TILT record")?.trim();
            if let Some((key, tilt)) = line.split_once('=')
                && key.trim().eq_ignore_ascii_case("TILT")
            {
                ensure!(tilt.trim().eq_ignore_ascii_case("NONE"), "Only TILT=NONE is supported");
                break;
            }
            if let Some(json) = line.strip_prefix("[_DREAMLIGHT]")
                && json.len() <= 512
            {
                design = serde_json::from_str::<Shape>(json).ok().filter(Shape::valid);
            }
            if let Some((key, label)) = line.split_once(']')
                && (key.eq_ignore_ascii_case("[LUMCAT")
                    || (name.is_empty() && key.eq_ignore_ascii_case("[LUMINAIRE")))
            {
                name = label.trim().chars().filter(|c| !c.is_control()).take(128).collect();
            }
        }
        let mut tokens = lines
            .flat_map(|line| line.split(|c: char| c.is_ascii_whitespace() || c == ','))
            .filter(|t| !t.is_empty());
        let mut number = |what: &str| -> Result<f32> {
            let val: f32 = tokens
                .next()
                .with_context(|| format!("Missing {what}"))?
                .parse()
                .with_context(|| format!("Invalid {what}"))?;
            ensure!(val.is_finite(), "Non-finite {what}");
            Ok(val)
        };
        let count = |v: f32| -> Result<usize> {
            ensure!((1.0..=8192.).contains(&v) && v.fract() == 0., "Invalid IES angle count");
            Ok(v as usize)
        };
        number("lamp count")?;
        number("rated lumens")?;
        let scale = number("candela multiplier")?;
        ensure!(scale > 0., "Expected a positive candela multiplier");
        let nv = count(number("vertical angles")?)?;
        let nh = count(number("horizontal angles")?)?;
        ensure!(nv >= 2 && nv * nh <= MAX_SAMPLES, "Invalid photometric web dimensions");
        ensure!(number("photometric type")? == 1., "Expected a Type C photometric web");
        ensure!(matches!(number("unit")?, 1. | 2.), "Unsupported IES units");
        for field in ["width", "length", "height", "ballast factor", "future use", "input watts"] {
            number(field)?;
        }
        let mut angles = |size, what| -> Result<Vec<f32>> {
            let data: Vec<f32> = (0..size).map(|_| number(what)).collect::<Result<_>>()?;
            ensure!(data.windows(2).all(|w| w[0] < w[1]), "{what} must increase strictly");
            Ok(data)
        };
        let vertical = angles(nv, "Vertical angles")?;
        let horizontal = angles(nh, "Horizontal angles")?;
        ensure!(
            matches!((vertical[0], vertical[nv - 1]), (0., 90.) | (90., 180.) | (0., 180.)),
            "Expected 0–90, 90–180 or 0–180 degrees vertically"
        );
        ensure!(horizontal[0] == 0., "Expected a C0 horizontal plane");
        let symmetry = match horizontal[nh - 1] {
            0. => Symmetry::Axial,
            90. => Symmetry::Quadrant,
            180. => Symmetry::Bilateral,
            a if a > 180. && a <= 360. => Symmetry::Full,
            _ => anyhow::bail!("Unsupported horizontal symmetry"),
        };
        let mut data = Vec::with_capacity(nv * nh);
        let mut peak = 0_f32;
        for _ in 0..nv * nh {
            let v = number("candela reading")? * scale;
            ensure!((0.0..=1e12).contains(&v), "Invalid candela reading");
            peak = peak.max(v);
            data.push(v);
        }
        ensure!(tokens.next().is_none(), "Unexpected data after IES measurements");
        ensure!(peak >= f32::MIN_POSITIVE, "The profile emits no light");
        let mut profile = Self { name, design, vertical, horizontal, symmetry, data, peak, lumens: 0. };
        profile.lumens = profile.integrate();
        Ok(profile)
    }

    pub fn dimensions(&self) -> [usize; 2] {
        [self.vertical.len(), self.horizontal.len()]
    }
    /// Polar angle down the beam from local -Z, azimuth from local +X
    /// towards +Y. The hemisphere outside a partial web emits no light.
    pub fn candela(&self, vertical: f32, horizontal: f32) -> f32 {
        let start = self.vertical[0];
        let end = self.vertical[self.vertical.len() - 1];
        if !(start..=end).contains(&vertical) || !horizontal.is_finite() {
            return 0.;
        }
        let (i, j, t) = interval(&self.vertical, vertical);
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let row = |k: usize| {
            let offset = k * self.vertical.len();
            mix(self.data[offset + i], self.data[offset + j], t)
        };
        if self.symmetry == Symmetry::Axial {
            return row(0);
        }
        let mut az = horizontal.rem_euclid(360.);
        if self.symmetry != Symmetry::Full {
            az = az.min(360. - az);
        }
        if self.symmetry == Symmetry::Quadrant {
            az = az.min(180. - az);
        }
        let last = self.horizontal.len() - 1;
        if az > self.horizontal[last] {
            return mix(row(last), row(0), (az - self.horizontal[last]) / (360. - self.horizontal[last]));
        }
        let (a, b, u) = interval(&self.horizontal, az);
        mix(row(a), row(b), u)
    }

    fn integrate(&self) -> f64 {
        // Integrate each linear segment times sin(theta) exactly. A narrow
        // hot spot should not disappear between uniform quadrature samples.
        let rows: Vec<f64> = self
            .data
            .chunks_exact(self.vertical.len())
            .map(|row| {
                self.vertical
                    .windows(2)
                    .zip(row.windows(2))
                    .map(|(t, y)| {
                        let a = (t[0] as f64).to_radians();
                        let b = (t[1] as f64).to_radians();
                        let l = y[0] as f64;
                        let r = y[1] as f64;
                        l * a.cos() - r * b.cos() + (r - l) * (b.sin() - a.sin()) / (b - a)
                    })
                    .sum()
            })
            .collect();
        if self.symmetry == Symmetry::Axial {
            return std::f64::consts::TAU * rows[0];
        }
        let mut sum = self
            .horizontal
            .windows(2)
            .zip(rows.windows(2))
            .map(|(t, y)| f64::from(t[1] - t[0]) * (y[0] + y[1]) * 0.5)
            .sum::<f64>();
        let last = self.horizontal.len() - 1;
        match self.symmetry {
            Symmetry::Quadrant => sum *= 4.,
            Symmetry::Bilateral => sum *= 2.,
            Symmetry::Full => sum += f64::from(360. - self.horizontal[last]) * (rows[last] + rows[0]) * 0.5,
            Symmetry::Axial => unreachable!(),
        }
        sum.to_radians()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "IESNA:LM-63-2002\r\n[LUMCAT] Test 07\r\nTILT=NONE\r\n1 -1 2 3 2 1 2\n0 0 0 1 1 0\n0,15,90\n0 90\n6 4 2\n6 2 0";
    #[test]
    fn nonuniform_and_symmetric() -> Result<()> {
        let p = Profile::parse(EXAMPLE)?;
        assert_eq!(p.name, "Test 07");
        assert_eq!(p.peak, 12.);
        assert_eq!(p.dimensions(), [3, 2]);
        for a in [45., 135., 225., 315., -45.] {
            assert_eq!(p.candela(7.5, a), 9.);
            assert_eq!(p.candela(52.5, a), 4.);
        }
        assert_eq!(p.candela(100., 0.), 0.);
        Ok(())
    }
    #[test]
    fn integrated_flux_and_seams() -> Result<()> {
        let header = "TILT=NONE\n1 10 1 2 1 1 2 0 0 0 1 1 0\n";
        let p = Profile::parse(&format!("{header}0 180 0 10 10"))?;
        assert!((p.lumens - 40. * std::f64::consts::PI).abs() < 1e-10);
        let p = Profile::parse(&format!("{header}90 180 0 10 10"))?;
        assert!((p.lumens - 20. * std::f64::consts::PI).abs() < 1e-10);
        assert_eq!(p.candela(45., 0.), 0.);
        let p = Profile::parse(&format!("{}0 90 0 180 4 4 2 2", header.replace("2 1 1 2", "2 2 1 2")))?;
        assert_eq!(p.candela(30., 270.), 3.);
        assert!((p.lumens - 6. * std::f64::consts::PI).abs() < 1e-10);
        let p = Profile::parse(&format!(
            "{}0 90 0 90 180 270 5 5 8 8 3 3 1 1",
            header.replace("2 1 1 2", "2 4 1 2")
        ))?;
        assert_eq!(p.candela(30., 315.), 3.);
        assert_eq!(p.candela(30., 45.), 6.5);
        Ok(())
    }
    #[test]
    fn reject_incomplete_unsupported_or_nonfinite() {
        for (a, b) in [
            ("NONE", "INCLUDE"),
            ("NONE", "external.tlt"),
            ("2 1 2", "2 2 2"),
            ("0,15", "0,0"),
            ("2 0", "2 NaN"),
            ("4 2", "-1 2"),
            ("3 2 1", "3 0 1"),
            ("3 2 1", "8000 8000 1"),
            ("2 0", "2"),
            ("2 0", "2 0 20"),
        ] {
            assert!(Profile::parse(&EXAMPLE.replace(a, b)).is_err(), "{a} -> {b}");
        }
    }
}
