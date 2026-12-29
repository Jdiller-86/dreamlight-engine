//! Display-referred grading. A master curve, three channel curves and one
//! optional .cube table collapse into a single trilinear lookup for the GPU.
use crate::scene::{ColorGrade, atomic_write, resolve};
use anyhow::{Context, Result, bail, ensure};
use glam::{Vec2, Vec3};
use std::{fmt::Write, fs, path::Path};

pub const MAX_POINTS: usize = 32;
pub const SPACING: f32 = 1. / 4096.;
pub const EDGE: usize = 33;

/// Shape-preserving Hermite interpolation. A local extremum has a horizontal
/// tangent and each interior segment stays between its control values.
pub fn evaluate(knots: &[Vec2], x: f32) -> f32 {
    if x <= 0. {
        return knots[0].y;
    }
    if x >= 1. {
        return knots[knots.len() - 1].y;
    }
    let limit = knots.partition_point(|p| p.x <= x);
    let a = knots[limit - 1];
    let b = knots[limit];
    let width = b.x - a.x;
    let t = (x - a.x) / width;
    let slope = (b.y - a.y) / width;
    let tangent = |outer: Vec2, center: Vec2| {
        let dx = outer.x - center.x;
        let other = (outer.y - center.y) / dx;
        if slope * other <= 0. {
            return 0.;
        }
        let h = dx.abs();
        let w0 = 2. * h + width;
        let w1 = h + 2. * width;
        (w0 + w1) / (w0 / slope + w1 / other)
    };
    let da = if limit == 1 { slope } else { tangent(knots[limit - 2], a) };
    let db = if limit + 1 == knots.len() { slope } else { tangent(knots[limit + 1], b) };
    let curve = t * t * (3. - 2. * t);
    a.y + (b.y - a.y) * curve + width * t * (1. - t) * ((1. - t) * da - t * db)
}

impl ColorGrade {
    pub fn validate(&self) -> Result<()> {
        ensure!((0.0..=1.).contains(&self.amount), "Color grade amount must be between zero and one");
        for curve in &self.curves {
            ensure!(
                (2..=MAX_POINTS).contains(&curve.len())
                    && curve[0].x == 0.
                    && curve.last().unwrap().x == 1.
                    && curve.iter().all(|p| p.is_finite() && (0.0..=1.).contains(&p.y))
                    && curve.windows(2).all(|p| p[1].x - p[0].x >= SPACING),
                "Invalid color curve. Use ordered points from black to white."
            );
        }
        Ok(())
    }
    pub fn active(&self) -> bool {
        self.amount > 0. && (!self.lut.is_empty() || self.curves.iter().flatten().any(|p| p.x != p.y))
    }
    /// Bake the curves, then apply the external display transform. The amount
    /// is mixed separately so an artist can adjust it without re-uploading.
    pub fn table(&self, lut: Option<&Cube>) -> Vec<Vec3> {
        let row: [Vec3; EDGE] = std::array::from_fn(|i| {
            let t = evaluate(&self.curves[0], i as f32 / (EDGE - 1) as f32);
            Vec3::new(evaluate(&self.curves[1], t), evaluate(&self.curves[2], t), evaluate(&self.curves[3], t))
        });
        let mut data = Vec::with_capacity(EDGE.pow(3));
        for b in row {
            for g in row {
                for r in row {
                    let v = Vec3::new(r.x, g.y, b.z);
                    let out = lut.map_or(v, |c| c.sample(v));
                    data.push(out.clamp(Vec3::ZERO, Vec3::ONE));
                }
            }
        }
        data
    }
    /// Export the complete creative look, including the selected mix.
    /// Camera exposure, filmic mapping and vignette stay in the camera.
    pub fn export(&self, root: &Path, path: &Path) -> Result<()> {
        self.validate()?;
        ensure!(path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cube")), "Choose a .cube file");
        if !self.lut.is_empty() && path.canonicalize().ok() == Some(resolve(root, &self.lut)?) {
            bail!("Choose another name to preserve the source table");
        }
        let lut = if self.lut.is_empty() { None } else { Some(Cube::load(root, &self.lut)?) };
        let mut text = format!("# Dreamlight display grade, sRGB input and output\nLUT_3D_SIZE {EDGE}\n");
        for (i, v) in self.table(lut.as_ref()).into_iter().enumerate() {
            let input = Vec3::new((i % EDGE) as f32, (i / EDGE % EDGE) as f32, (i / (EDGE * EDGE)) as f32)
                / (EDGE - 1) as f32;
            let c = input.lerp(v, self.amount);
            writeln!(text, "{:.7} {:.7} {:.7}", c.x, c.y, c.z)?;
        }
        atomic_write(path, text.as_bytes())
    }
}

#[derive(Debug)]
pub struct Cube {
    dim: usize,
    one: bool,
    low: Vec3,
    scale: Vec3,
    data: Vec<Vec3>,
}
impl Cube {
    pub fn load(root: &Path, key: &str) -> Result<Self> {
        let path = resolve(root, key)?;
        ensure!(path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cube")), "Expected .cube grade");
        ensure!(fs::metadata(&path)?.len() <= 32 * 1024 * 1024, "Grade exceeds 32 MiB");
        Self::parse(&fs::read_to_string(path)?).with_context(|| format!("Reading color table {key}"))
    }
    /// Adobe Cube LUT 1.0. Red changes fastest, followed by green and blue.
    pub fn parse(raw: &str) -> Result<Self> {
        let mut dim = 0usize;
        let mut count = 0;
        let mut one = false;
        let mut low = None;
        let mut high = None;
        let mut data = Vec::new();
        for (i, original) in raw.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = i + 1;
            let content = original.split('#').next().unwrap().trim();
            if content.is_empty() {
                continue;
            }
            let mut parts = content.split_whitespace();
            let key = parts.next().unwrap();
            let number = |s: Option<&str>| -> Result<f32> {
                let x: f32 = s
                    .and_then(|v| v.parse().ok())
                    .with_context(|| format!("Expected number on line {line}"))?;
                ensure!(x.is_finite() && x.abs() <= 65504., "Number out of range on line {line}");
                Ok(x)
            };
            let triple = |mut v: std::str::SplitWhitespace<'_>| -> Result<Vec3> {
                let c = Vec3::new(number(v.next())?, number(v.next())?, number(v.next())?);
                ensure!(v.next().is_none(), "Extra value on line {line}");
                Ok(c)
            };
            match key {
                "TITLE" if data.is_empty() => {}
                "LUT_1D_SIZE" | "LUT_3D_SIZE" => {
                    ensure!(dim == 0, "Use one 1D or 3D cube table per file");
                    one = key == "LUT_1D_SIZE";
                    dim = parts.next().and_then(|v| v.parse().ok()).context("Invalid cube edge")?;
                    let max = if one { 65536 } else { 65 };
                    ensure!((2..=max).contains(&dim) && parts.next().is_none(), "Cube edge must be 2 to {max}");
                    count = if one { dim } else { dim.pow(3) };
                    data.reserve(count);
                }
                "DOMAIN_MIN" | "DOMAIN_MAX" => {
                    let domain = if key == "DOMAIN_MIN" { &mut low } else { &mut high };
                    ensure!(data.is_empty() && domain.is_none(), "Unexpected domain on line {line}");
                    *domain = Some(triple(parts)?);
                }
                "LUT_1D_INPUT_RANGE" | "LUT_3D_INPUT_RANGE" => {
                    ensure!(
                        data.is_empty() && low.is_none() && high.is_none(),
                        "Duplicate domain on line {line}"
                    );
                    low = Some(Vec3::splat(number(parts.next())?));
                    high = Some(Vec3::splat(number(parts.next())?));
                    ensure!(parts.next().is_none(), "Extra value on line {line}");
                }
                _ => {
                    if dim == 0 {
                        bail!("Expected LUT_3D_SIZE or LUT_1D_SIZE before data on line {line}");
                    }
                    ensure!(data.len() < count, "Extra row in LUT on line {line}");
                    data.push(triple(content.split_whitespace())?);
                }
            }
        }
        ensure!(count > 0 && data.len() == count, "Expected {count} table entries, found {}", data.len());
        let low = low.unwrap_or(Vec3::ZERO);
        let width = high.unwrap_or(Vec3::ONE) - low;
        ensure!(width.min_element() >= 1e-8, "Cube input domain must increase in each channel");
        Ok(Self { dim, one, low, scale: width.recip(), data })
    }
    pub fn sample(&self, c: Vec3) -> Vec3 {
        let p = ((c - self.low) * self.scale).clamp(Vec3::ZERO, Vec3::ONE) * (self.dim - 1) as f32;
        let lo = p.as_uvec3().min(glam::UVec3::splat(self.dim as u32 - 2));
        let t = p - lo.as_vec3();
        if self.one {
            let f = |channel: usize| {
                let i = lo[channel] as usize;
                self.data[i][channel] * (1. - t[channel]) + self.data[i + 1][channel] * t[channel]
            };
            return Vec3::new(f(0), f(1), f(2));
        }
        let n = self.dim;
        let i = (lo.z as usize * n + lo.y as usize) * n + lo.x as usize;
        let row = |k: usize| self.data[k].lerp(self.data[k + 1], t.x);
        let plane = |k| row(k).lerp(row(k + n), t.y);
        plane(i).lerp(plane(i + n * n), t.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn red_changes_fastest_and_the_domain_is_per_channel() -> Result<()> {
        let c = Cube::parse(
            "# invert R and B\nTITLE \"swap\"\nDOMAIN_MIN -1 0 0\nDOMAIN_MAX 1 2 1\nLUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n",
        )?;
        let value = c.sample(Vec3::new(-0.5, 1.5, 0.38));
        assert!(value.abs_diff_eq(Vec3::new(0.38, 0.75, 0.25), 1e-5));
        let c = Cube::parse("LUT_1D_SIZE 2\n0 0 1\n1 1 0\n")?;
        assert_eq!(c.sample(Vec3::new(0.5, 1.2, 0.25)), Vec3::new(0.5, 1., 0.75));
        Ok(())
    }
    #[test]
    fn rejects_invalid_sizes_and_nonfinite_data() {
        for raw in [
            "",
            "LUT_3D_SIZE 4294967295",
            "LUT_3D_SIZE 2\n0 0 0",
            "LUT_1D_SIZE 2\n0 NaN 0\n1 1 1",
            "LUT_1D_SIZE 2\nDOMAIN_MIN 1 0 0\n0 0 0\n1 1 1",
            "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n0 0 0",
        ] {
            assert!(Cube::parse(raw).is_err(), "{raw}");
        }
    }
    #[test]
    fn nonuniform_curves_do_not_overshoot() {
        let points =
            [Vec2::ZERO, Vec2::new(0.041, 0.47), Vec2::new(0.45, 0.37), Vec2::new(0.97, 0.92), Vec2::ONE];
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            for i in 0..=100 {
                let x = a.lerp(b, i as f32 * 0.01).x;
                let y = evaluate(&points, x);
                assert!((a.y.min(b.y) - 1e-6..=a.y.max(b.y) + 1e-6).contains(&y));
            }
        }
    }
}
