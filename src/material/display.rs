//! The small material inspection stage, independent of the scene's time,
//! weather and post processing. The same swatch is available in the CLI.
use super::Images;
use glam::{Vec2, Vec3};
use image::RgbaImage;
use rayon::prelude::*;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Display {
    Lit,
    Sphere,
    Color,
    Height,
    Normal,
    Roughness,
    Metal,
    Occlusion,
    Opacity,
}
impl Display {
    pub const ALL: [Self; 9] = [
        Self::Lit,
        Self::Sphere,
        Self::Color,
        Self::Height,
        Self::Normal,
        Self::Roughness,
        Self::Metal,
        Self::Occlusion,
        Self::Opacity,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Lit => "Lit",
            Self::Sphere => "Sphere",
            Self::Color => "Color",
            Self::Height => "Height",
            Self::Normal => "Normal",
            Self::Roughness => "Roughness",
            Self::Metal => "Metal",
            Self::Occlusion => "Occlusion",
            Self::Opacity => "Opacity",
        }
    }
}
fn shade(base: Vec3, n: Vec3, l: Vec3, r: f32, m: f32, ao: f32) -> Vec3 {
    let h = (Vec3::Z + l).normalize_or_zero();
    let nv = n.z.max(0.01);
    let nl = n.dot(l).max(0.);
    let nh = n.dot(h).max(0.);
    let a2 = r.clamp(0.12, 1.).powi(4);
    let d = a2 / (1. + (a2 - 1.) * nh * nh).max(0.001).powi(2);
    let v = 0.5 / (nl * ((1. - a2) * nv * nv + a2).sqrt() + nv * ((1. - a2) * nl * nl + a2).sqrt()).max(0.0002);
    let f0 = Vec3::splat(0.04).lerp(base, m);
    let f = f0 + (1. - f0) * (1. - h.z).powi(5);
    let diffuse = (1. - m) * base;
    let key = (diffuse * (1. - f) + f * d * v) * nl * Vec3::new(2.2, 2.04, 1.83);
    let ray = n * (2. * nv) - Vec3::Z;
    let reflection = (0.5 + ray.y * 0.37 + 0.23 * ray.z).max(0.05)
        + 2.6 * (1. - r) * ray.dot(Vec3::new(-0.82, 0.48, 0.29)).max(0.).powf(32. - r * 24.);
    let sky = Vec3::new(0.81, 0.89, 1.) * (diffuse * (0.38 + 0.26 * n.y) + f0 * reflection);
    let raw = key * (0.51 + 0.49 * ao) + sky * ao;
    (raw / (0.82 + raw)).max(Vec3::ZERO).powf(1. / 2.2)
}
impl Images {
    pub fn display(&self, mode: Display, angle: f32, repeat: f32) -> RgbaImage {
        let side = self.color.width();
        let mut result = RgbaImage::new(side, side);
        let (sy, cx) = angle.sin_cos();
        let l = Vec3::new(-cx, sy, 0.72).normalize();
        result.as_mut().par_chunks_exact_mut(4 * side as usize).enumerate().for_each(|(y, row)| {
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let q = (Vec2::new(x as f32, y as f32) + 0.5) / side as f32;
                let mut uv = q;
                let sphere = mode == Display::Sphere;
                let mut up = Vec3::Z;
                if sphere {
                    let disk = (q - 0.5) * Vec2::new(2.18, -2.18);
                    let z2 = 1. - disk.length_squared();
                    if z2 <= 0. {
                        let bg = 23. + 14. * q.y;
                        px.copy_from_slice(&[bg as u8, (bg + 4.) as u8, (bg + 9.) as u8, 255]);
                        continue;
                    }
                    up = disk.extend(z2.sqrt());
                    uv = Vec2::new(0.5 + up.x.atan2(up.z) / TAU, 0.5 - up.y.asin() / PI);
                }
                let p = ((uv * repeat).fract() * side as f32).as_uvec2().min(glam::UVec2::splat(side - 1));
                let c = self.color.get_pixel(p.x, p.y).0;
                let normal = self.normal.get_pixel(p.x, p.y).0;
                let [ao, r, m, height] = self.armh.get_pixel(p.x, p.y).0;
                let color = Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32) / 255.;
                let vector = Vec3::new(normal[0] as f32, normal[1] as f32, normal[2] as f32) / 255.;
                let mut rgb = match mode {
                    Display::Lit | Display::Sphere => {
                        let n = vector * 2. - 1.;
                        let u = Vec3::Y.cross(up).normalize_or_zero();
                        let shading = (u * n.x + up.cross(u) * n.y + up * n.z).normalize_or_zero();
                        shade(color.powf(2.2), shading, l, r as f32 / 255., m as f32 / 255., ao as f32 / 255.)
                    }
                    Display::Color => color,
                    Display::Normal => vector,
                    Display::Height => Vec3::splat(height as f32 / 255.),
                    Display::Roughness => Vec3::splat(r as f32 / 255.),
                    Display::Metal => Vec3::splat(m as f32 / 255.),
                    Display::Occlusion => Vec3::splat(ao as f32 / 255.),
                    Display::Opacity => Vec3::splat(c[3] as f32 / 255.),
                };
                if c[3] < 255 && matches!(mode, Display::Lit | Display::Sphere | Display::Color) {
                    let bg = if (x / 12 + y / 12) % 2 == 0 { 0.125 } else { 0.177 };
                    rgb = Vec3::splat(bg).lerp(rgb, c[3] as f32 / 255.);
                }
                px.copy_from_slice(&rgb.extend(1.).to_array().map(|f| (255. * f + 0.5) as u8));
            }
        });
        result
    }
}
