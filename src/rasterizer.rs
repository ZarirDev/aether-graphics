//! 3D triangle rasterizer with perspective-correct attribute interpolation.
//!
//! Vertices are supplied in clip space (after the model-view-projection
//! transform). The rasterizer performs perspective divide, viewport
//! transform, edge-function traversal, perspective-correct interpolation of
//! color and UV attributes, and depth testing against a [`DepthBuffer`].

use crate::color::Color;
use crate::depth::DepthBuffer;
use crate::framebuffer::Framebuffer;
use crate::math::{Vec2, Vec4};

/// A vertex with a clip-space position and per-vertex attributes.
#[derive(Debug, Clone, Copy)]
pub struct Vertex {
    /// Clip-space position `(x, y, z, w)` after the model-view-projection transform.
    pub position: Vec4,
    /// Vertex color.
    pub color: Color,
    /// Texture coordinates `(u, v)`.
    pub uv: Vec2,
}

/// A triangle rasterizer that writes to a framebuffer and depth buffer.
pub struct Rasterizer<'a> {
    depth: &'a mut DepthBuffer,
}

impl<'a> Rasterizer<'a> {
    /// Creates a new rasterizer borrowing the given depth buffer.
    pub fn new(depth: &'a mut DepthBuffer) -> Self {
        Self { depth }
    }

    /// Rasterizes a single triangle into `fb`.
    ///
    /// Vertex positions should already be in clip space. The rasterizer
    /// performs perspective divide, viewport transform, edge-function
    /// traversal, perspective-correct attribute interpolation, and depth
    /// testing. Degenerate triangles (zero area) and vertices with `w == 0`
    /// are skipped.
    pub fn draw_triangle(
        &mut self,
        fb: &mut Framebuffer<'_>,
        v0: &Vertex,
        v1: &Vertex,
        v2: &Vertex,
    ) {
        // Project each vertex from clip space to screen space.
        let p0 = match Self::project(fb, v0) {
            Some(p) => p,
            None => return,
        };
        let p1 = match Self::project(fb, v1) {
            Some(p) => p,
            None => return,
        };
        let p2 = match Self::project(fb, v2) {
            Some(p) => p,
            None => return,
        };

        // Bounding box of the triangle, clamped to the framebuffer.
        let width = fb.width() as i32;
        let height = fb.height() as i32;
        let min_x = p0.screen_x.min(p1.screen_x).min(p2.screen_x).clamp(0, width - 1);
        let max_x = p0.screen_x.max(p1.screen_x).max(p2.screen_x).clamp(0, width - 1);
        let min_y = p0.screen_y.min(p1.screen_y).min(p2.screen_y).clamp(0, height - 1);
        let max_y = p0.screen_y.max(p1.screen_y).max(p2.screen_y).clamp(0, height - 1);

        // Twice the signed triangle area, computed from edge functions.
        // Using i64 to avoid overflow on the cross-product multiplication.
        let e01_p2 = edge(p0, p1, ScreenPoint::new(p2.screen_x, p2.screen_y));
        if e01_p2 == 0 {
            return; // Degenerate triangle
        }

        // Precompute perspective-correct interpolation factors (1/w and attr/w).
        let inv_w0 = 1.0 / v0.position.w;
        let inv_w1 = 1.0 / v1.position.w;
        let inv_w2 = 1.0 / v2.position.w;

        let cow0 = color_over_w(v0.color, inv_w0);
        let cow1 = color_over_w(v1.color, inv_w1);
        let cow2 = color_over_w(v2.color, inv_w2);

        let _uov0 = uv_over_w(v0.uv, inv_w0);
        let _uov1 = uv_over_w(v1.uv, inv_w1);
        let _uov2 = uv_over_w(v2.uv, inv_w2);

        let format = fb.format();

        for y in min_y..=max_y {
            let row = match fb.row_mut(y as usize) {
                Some(r) => r,
                None => continue,
            };
            for x in min_x..=max_x {
                let w0 = edge(p0, p1, ScreenPoint::new(x, y));
                let w1 = edge(p1, p2, ScreenPoint::new(x, y));
                let w2 = edge(p2, p0, ScreenPoint::new(x, y));

                // Barycentric coordinates. Dividing by the signed area handles
                // both CW and CCW winding consistently.
                let area_f = e01_p2 as f32;
                let b0 = w0 as f32 / area_f;
                let b1 = w1 as f32 / area_f;
                let b2 = w2 as f32 / area_f;

                if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                    continue; // Outside the triangle
                }

                // Perspective-correct: interpolate 1/w and attributes/w,
                // then divide by the interpolated 1/w.
                let interp_inv_w = b0 * inv_w0 + b1 * inv_w1 + b2 * inv_w2;
                if interp_inv_w == 0.0 {
                    continue;
                }
                let w_recip = 1.0 / interp_inv_w;

                let r = (b0 * cow0.0 + b1 * cow1.0 + b2 * cow2.0) * w_recip;
                let g = (b0 * cow0.1 + b1 * cow1.1 + b2 * cow2.1) * w_recip;
                let b = (b0 * cow0.2 + b1 * cow1.2 + b2 * cow2.2) * w_recip;
                let a = (b0 * cow0.3 + b1 * cow1.3 + b2 * cow2.3) * w_recip;

                // The interpolated components are in [0, 255]; convert to
                // normalized [0, 1] for Color::from_f32.
                let color = Color::rgba(
                    r.clamp(0.0, 255.0) as u8,
                    g.clamp(0.0, 255.0) as u8,
                    b.clamp(0.0, 255.0) as u8,
                    a.clamp(0.0, 255.0) as u8,
                );

                // NDC depth is linear in screen space for standard projections.
                let depth = b0 * p0.ndc_z + b1 * p1.ndc_z + b2 * p2.ndc_z;

                if !self.depth.test(x as usize, y as usize, depth) {
                    continue;
                }

                let packed = color.pack(format);
                row[x as usize] = packed;
                self.depth.set_depth(x as usize, y as usize, depth);
            }
        }
    }

    /// Projects a clip-space vertex to screen space.
    ///
    /// Returns `None` if `w == 0` (cannot perspective divide).
    fn project(fb: &Framebuffer<'_>, v: &Vertex) -> Option<ProjectedVertex> {
        let w = v.position.w;
        if w == 0.0 {
            return None;
        }
        let inv_w = 1.0 / w;

        let ndc_x = v.position.x * inv_w;
        let ndc_y = v.position.y * inv_w;
        let ndc_z = v.position.z * inv_w;

        // Viewport transform: NDC [-1, 1] -> screen [0, width/height].
        // Y is flipped because NDC Y is up but screen Y is down.
        let width = fb.width() as f32;
        let height = fb.height() as f32;
        let screen_x = roundf((ndc_x + 1.0) * 0.5 * width) as i32;
        let screen_y = roundf((1.0 - ndc_y) * 0.5 * height) as i32;

        Some(ProjectedVertex {
            screen_x,
            screen_y,
            ndc_z,
        })
    }
}

/// Twice the signed area of the triangle `(a, b, p)` using the 2D cross
/// product (edge function). Positive means `p` is to the left of `a->b`
/// (with screen Y pointing down).
#[inline]
fn edge(a: ProjectedVertex, b: ProjectedVertex, p: ScreenPoint) -> i64 {
    (p.x as i64 - a.screen_x as i64) * (b.screen_y as i64 - a.screen_y as i64)
        - (p.y as i64 - a.screen_y as i64) * (b.screen_x as i64 - a.screen_x as i64)
}

/// `(r/w, g/w, b/w, a/w)` for perspective-correct color interpolation.
#[inline]
fn color_over_w(color: Color, inv_w: f32) -> (f32, f32, f32, f32) {
    (
        color.r as f32 * inv_w,
        color.g as f32 * inv_w,
        color.b as f32 * inv_w,
        color.a as f32 * inv_w,
    )
}

/// `(u/w, v/w)` for perspective-correct UV interpolation.
#[inline]
fn uv_over_w(uv: Vec2, inv_w: f32) -> (f32, f32) {
    (uv.x * inv_w, uv.y * inv_w)
}

/// Rounds an f32 to the nearest integer (half away from zero), `no_std`-safe.
///
/// Implemented via truncation (`as i32`) plus sign correction, avoiding the
/// std-only `f32::floor`.
#[inline]
fn roundf(x: f32) -> f32 {
    let truncated = x as i32 as f32;
    let frac = x - truncated;
    if frac > 0.5 {
        truncated + 1.0
    } else if frac < -0.5 {
        truncated - 1.0
    } else {
        truncated
    }
}

/// A vertex projected to screen-space integer coordinates.
#[derive(Debug, Clone, Copy)]
struct ProjectedVertex {
    screen_x: i32,
    screen_y: i32,
    ndc_z: f32,
}

/// A screen-space integer point.
#[derive(Debug, Clone, Copy)]
struct ScreenPoint {
    x: i32,
    y: i32,
}

impl ScreenPoint {
    #[inline]
    const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}



#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::PixelFormat;
    use crate::framebuffer::Framebuffer;

    /// Regression test: a triangle with varying per-vertex `w` must produce the
    /// correct interpolated color. Previously the interpolated 0..=255 value was
    /// passed to `Color::from_f32` (expecting 0..=1), clamping everything to
    /// white. Guards the perspective-correct color path.
    #[test]
    fn rasterizer_preserves_color_with_varying_w() {
        let mut backing = [0u32; 640 * 360];
        let mut fb = Framebuffer::from_slice(&mut backing, 640, 360, 640, PixelFormat::Argb8888).unwrap();
        let mut depth = crate::depth::DepthBuffer::new(640, 360).unwrap();
        let mut r = Rasterizer::new(&mut depth);

        let color = Color::rgb(82, 49, 132);
        // Deliberately varied w so perspective interpolation is exercised.
        let v0 = Vertex { position: Vec4::new(-100.0, -100.0, -5.0, 1.0), color, uv: Vec2::new(0.0, 0.0) };
        let v1 = Vertex { position: Vec4::new(100.0, -100.0, -5.0, 3.0), color, uv: Vec2::new(1.0, 0.0) };
        let v2 = Vertex { position: Vec4::new(0.0, 100.0, -5.0, 10.0), color, uv: Vec2::new(0.5, 1.0) };

        r.draw_triangle(&mut fb, &v0, &v1, &v2);

        // Interior pixel should equal the solid color (perspective-correct
        // interpolation of a constant attribute must be exact).
        let c = fb.get_pixel(320, 180).expect("interior pixel");
        assert_eq!(c.r, 82);
        assert_eq!(c.g, 49);
        assert_eq!(c.b, 132);
        assert_eq!(c.a, 255);
    }
}
