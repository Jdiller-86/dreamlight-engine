//! Local redraws for moving rigid hierarchies. The map still owns the
//! depth of *all* occluders. Clear the union of old and new silhouettes,
//! then submit every depth layer that can project into those texels.
use super::{frame::DEPTH, gpu::*};
use crate::geometry::Bounds;
use glam::{IVec2, Mat4, Vec2, Vec3};
use wgpu as w;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Window {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}
impl Window {
    /// Projection is orthographic, so transforming an AABB is sufficient.
    /// Expand by two texels for rasterization precision on both maps.
    pub fn project(b: Bounds, matrix: Mat4, side: u32) -> Option<Self> {
        if !b.min.is_finite() || !b.max.is_finite() {
            return None;
        }
        let t = b.transform(matrix);
        let pixels = side as f32 * 0.5;
        let a = (Vec2::new(t.min.x, -t.max.y) + Vec2::ONE) * pixels;
        let b = (Vec2::new(t.max.x, -t.min.y) + Vec2::ONE) * pixels;
        let limit = IVec2::splat(side as i32);
        let lo = (a.floor().as_ivec2().saturating_sub(IVec2::splat(2))).clamp(IVec2::ZERO, limit);
        let hi = (b.ceil().as_ivec2().saturating_add(IVec2::splat(2))).clamp(IVec2::ZERO, limit);
        let size = hi - lo;
        (size.min_element() > 0).then_some(Self {
            x: lo.x as u32,
            y: lo.y as u32,
            width: size.x as u32,
            height: size.y as u32,
        })
    }
    /// Only culling uses a tighter projection. The GPU must keep the
    /// original cascade matrix and viewport to preserve the texel grid.
    pub fn crop(self, side: u32) -> Mat4 {
        let pixel = side as f32;
        let span = Vec2::new(self.width as f32, self.height as f32);
        let center = Vec2::new(self.x as f32, self.y as f32) + span * 0.5;
        let scale = Vec2::splat(pixel) / (span + Vec2::splat(2.));
        let shift = (center * (2. / pixel) - Vec2::ONE) * Vec2::new(-1., 1.) * scale;
        Mat4::from_translation(shift.extend(0.)) * Mat4::from_scale(scale.extend(1.))
    }
    pub fn pixels(self) -> u32 {
        self.width * self.height
    }
}

pub(super) fn pipeline(gpu: &Gpu) -> w::RenderPipeline {
    let vertex = module(
        gpu,
        "Clear shadow rectangle",
        r#"
@vertex fn reset(@builtin(vertex_index) v:u32) -> @builtin(position) vec4f {
    let x=f32((v<<1u)&2u)*2.-1.;
    let y=f32(v&2u)*2.-1.;
    return vec4f(x,y,1.,1.);
}"#
        .into(),
    );
    Pipeline {
        module: &vertex,
        layouts: &[],
        vertices: &[],
        colors: &[],
        blend: None,
        depth: Some(w::DepthStencilState {
            format: DEPTH,
            depth_compare: Some(w::CompareFunction::Always),
            depth_write_enabled: Some(true),
            stencil: Default::default(),
            bias: Default::default(),
        }),
    }
    .build(gpu, "reset", None)
}

pub(super) fn include(region: &mut Bounds, b: Bounds, pad: f32) {
    region.add(b.min - Vec3::splat(pad));
    region.add(b.max + Vec3::splat(pad));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage_and_tight_projection_agree_at_all_edges() {
        for i in -7..=7 {
            for j in -7..=7 {
                let center = Vec3::new(i as f32 * 0.183, j as f32 * 0.193, 0.5);
                let h = Vec3::new(0.09, 0.13, 0.2);
                let w = Window::project(Bounds { min: center - h, max: center + h }, Mat4::IDENTITY, 1024);
                for a in [-1., 1.] {
                    for b in [-1., 1.] {
                        let p = center + Vec3::new(a, b, 0.) * h;
                        if p.abs().max_element() <= 1. {
                            let window = w.unwrap();
                            let q = window.crop(1024).transform_point3(p);
                            assert!(q.abs().max_element() <= 1.);
                            let pixel = Vec2::new(1. + p.x, 1. - p.y) * 512.;
                            assert!((window.x as f32..=(window.x + window.width) as f32).contains(&pixel.x));
                            assert!((window.y as f32..=(window.y + window.height) as f32).contains(&pixel.y));
                        }
                    }
                }
            }
        }
        assert_eq!(Window::project(Bounds::default(), Mat4::IDENTITY, 1024), None);
    }
}
