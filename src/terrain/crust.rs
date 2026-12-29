//! Camera-independent bearing surface for feet. Evaluate the same rounded
//! control patch and centimetre-scale aggregates as the landscape shader.
//! The fine scanned texture is allowed to deform around this reference.
use super::*;

fn aggregate(p: Vec2) -> f32 {
    let base = p.floor();
    let t = p - base;
    let t = t * t * (3. - 2. * t);
    let random = |p: Vec2| {
        let a = Vec3::new(p.x, p.y, p.x) * 0.1031;
        let a = a - a.floor();
        let h = a + a.dot(Vec3::new(a.y, a.z, a.x) + 33.33);
        ((h.x + h.y) * h.z).fract()
    };
    let a = random(base);
    let b = random(base + Vec2::X);
    let c = random(base + Vec2::Y);
    let d = random(base + 1.);
    a + (b - a) * t.x + ((c - a) * (1. - t.x) + (d - b) * t.x) * t.y - 0.5
}
fn basis(v: f32) -> Vec4 {
    let u = 1. - v;
    let t = v * v * (3. - 2. * v);
    Vec4::new(1. - t, t, v * u * u, -v * v * u)
}
impl Field {
    fn rounded(&self, p: Vec2, h: f32) -> f32 {
        let last = self.stride - 1;
        let c = self.coord(p).clamp(Vec2::ZERO, Vec2::splat(last as f32));
        let i = (c.x as usize).min(last - 1);
        let j = (c.y as usize).min(last - 1);
        let x = basis(c.x - i as f32);
        let z = basis(c.y - j as f32);
        let height = |a: usize, b: usize| self.cells[b * self.stride + a].height;
        let sample = |a: usize, b: usize| {
            let (l, r) = (a.saturating_sub(1), (a + 1).min(last));
            let (u, d) = (b.saturating_sub(1), (b + 1).min(last));
            Vec3::new(
                height(a, b) - h,
                (height(r, b) - height(l, b)) / (r - l) as f32,
                (height(a, d) - height(a, u)) / (d - u) as f32,
            )
        };
        let row = |b| {
            let a = sample(i, b);
            let b = sample(i + 1, b);
            (x.dot(Vec4::new(a.x, b.x, a.y, b.y)), a.z * x.x + b.z * x.y)
        };
        let a = row(j);
        let b = row(j + 1);
        let delta = z.dot(Vec4::new(a.0, b.0, a.1, b.1));
        let ratio = delta / (self.step * 0.26).min(0.054);
        delta * self.spec.detail.rounding / (1. + ratio * ratio).sqrt()
    }

    /// Stable full-detail height in metres before transient impressions.
    pub fn crust(&self, p: Vec2) -> f32 {
        let d = &self.spec.detail;
        let s = self.sample(p);
        if !d.geometry {
            return s.height;
        }
        let mut h = s.height;
        if d.rounding > 0. {
            h += self.rounded(p, h);
        }
        let gain = s.weights.dot(Vec4::from_array(d.clods));
        if gain > 0. {
            let rot = Vec2::new(0.802, 0.597);
            let local = p / d.clod_size;
            let q = rot.rotate(local);
            let a = aggregate(q * Vec2::new(0.61, 0.94));
            let b = aggregate(local * 1.87 + 39.);
            let c = aggregate(rot.rotate(q) * 3.35 - 7.);
            h += gain * (a + b * 0.395 + c * 0.129);
        }
        h
    }
}
