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
use crate::texture::Texture;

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

    /// Rasterizes a textured triangle with perspective-correct UV interpolation,
    /// optional backface culling, and near-plane clipping.
    ///
    /// Vertex positions must be in clip space. The per-fragment UV is
    /// perspective-correctly interpolated (`(u/w, v/w) / (1/w)`) and sampled
    /// from `texture` with bilinear filtering; the texel is modulated with the
    /// vertex color (`color * texel`). Depth (perspective-correct `z/w`) is
    /// tested against `self.depth`.
    ///
    /// - If `cull_backface` is `true`, back-facing triangles (projected area
    ///   negative under the Y-down screen convention, CCW = front) are skipped.
    /// - Near-plane clipping: the triangle is clipped against the camera near
    ///   plane `z >= -w` (the perspective matrix maps near to `z = -w`). Triangles
    ///   entirely behind the near plane are skipped; otherwise up to two
    ///   sub-triangles are rasterized with interpolated attributes.
    pub fn draw_triangle_textured(
        &mut self,
        fb: &mut Framebuffer<'_>,
        v0: &Vertex,
        v1: &Vertex,
        v2: &Vertex,
        texture: &Texture,
        cull_backface: bool,
    ) {
        // Clip against the near plane, producing zero, one, or two triangles.
        let mut clipped: [(Vertex, Vertex, Vertex); 2] = [(*v0, *v1, *v2), (*v0, *v1, *v2)];
        let n = clip_near_plane(v0, v1, v2, &mut clipped);
        for i in 0..n {
            let (t0, t1, t2) = clipped[i];
            self.draw_textured_triangle(fb, &t0, &t1, &t2, texture, cull_backface);
        }
    }

    /// Core textured triangle raster: perspective-correct UV sampling with
    /// bilinear texture filtering, color modulation, and depth testing.
    fn draw_textured_triangle(
        &mut self,
        fb: &mut Framebuffer<'_>,
        v0: &Vertex,
        v1: &Vertex,
        v2: &Vertex,
        texture: &Texture,
        cull_backface: bool,
    ) {
        // Backface culling: compute projected signed area. With screen Y down,
        // a positive edge area (CCW in standard math) corresponds to one facing;
        // we cull when the area is negative (back-facing) if culling enabled.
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
        let area2 = edge(p0, p1, ScreenPoint::new(p2.screen_x, p2.screen_y));
        if area2 == 0 {
            return; // degenerate
        }
        if cull_backface && area2 < 0 {
            return; // back-facing (convention: positive area = front-facing)
        }

        let width = fb.width() as i32;
        let height = fb.height() as i32;
        let min_x = p0.screen_x.min(p1.screen_x).min(p2.screen_x).clamp(0, width - 1);
        let max_x = p0.screen_x.max(p1.screen_x).max(p2.screen_x).clamp(0, width - 1);
        let min_y = p0.screen_y.min(p1.screen_y).min(p2.screen_y).clamp(0, height - 1);
        let max_y = p0.screen_y.max(p1.screen_y).max(p2.screen_y).clamp(0, height - 1);

        let inv_w0 = 1.0 / v0.position.w;
        let inv_w1 = 1.0 / v1.position.w;
        let inv_w2 = 1.0 / v2.position.w;

        let cow0 = color_over_w(v0.color, inv_w0);
        let cow1 = color_over_w(v1.color, inv_w1);
        let cow2 = color_over_w(v2.color, inv_w2);
        let uov0 = uv_over_w(v0.uv, inv_w0);
        let uov1 = uv_over_w(v1.uv, inv_w1);
        let uov2 = uv_over_w(v2.uv, inv_w2);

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
                let area_f = area2 as f32;
                let b0 = w0 as f32 / area_f;
                let b1 = w1 as f32 / area_f;
                let b2 = w2 as f32 / area_f;
                if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                    continue;
                }

                // Perspective-correct interpolation of 1/w and each attribute/w.
                let interp_inv_w = b0 * inv_w0 + b1 * inv_w1 + b2 * inv_w2;
                if interp_inv_w == 0.0 {
                    continue;
                }
                let w_recip = 1.0 / interp_inv_w;

                // Color (perspective-correct).
                let r = (b0 * cow0.0 + b1 * cow1.0 + b2 * cow2.0) * w_recip;
                let g = (b0 * cow0.1 + b1 * cow1.1 + b2 * cow2.1) * w_recip;
                let b = (b0 * cow0.2 + b1 * cow1.2 + b2 * cow2.2) * w_recip;
                let a = (b0 * cow0.3 + b1 * cow1.3 + b2 * cow2.3) * w_recip;

                // UV (perspective-correct) and sample the texture.
                let u = (b0 * uov0.0 + b1 * uov1.0 + b2 * uov2.0) * w_recip;
                let v = (b0 * uov0.1 + b1 * uov1.1 + b2 * uov2.1) * w_recip;
                let texel = texture.sample(u, v);

                // Modulate vertex color with the texel (classic "color * texel").
                let mul = |c: f32, t: u8| (c.clamp(0.0, 255.0) * t as f32 / 255.0) as u8;
                let fr = mul(r, texel.r);
                let fg = mul(g, texel.g);
                let fb_ = mul(b, texel.b);
                let fa = mul(a, texel.a);
                let color = Color::rgba(fr, fg, fb_, fa);

                // Depth: NDC z is affine in 1/w, and 1/w is linear in screen space over a
                // planar triangle, so z_ndc is linear in screen space too. The
                // non-textured path uses the same linear interpolation; applying
                // perspective-correct interpolation to z_ndc here would weight it
                // by 1/w a second time and produce wrong (too close) depths for
                // large triangles that span a wide range of w.
                let ndc0 = v0.position.z * inv_w0;
                let ndc1 = v1.position.z * inv_w1;
                let ndc2 = v2.position.z * inv_w2;
                let depth = b0 * ndc0 + b1 * ndc1 + b2 * ndc2;

                if !self.depth.test(x as usize, y as usize, depth) {
                    continue;
                }
                row[x as usize] = color.pack(format);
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

/// Clips a triangle against the camera near plane `z >= -w` (clip space).
///
/// Sutherland–Hodgman against a single plane. Writes up to two output
/// triangles into `out` and returns the number written (0, 1, or 2). Vertices
/// with `w == 0` are treated as inside only if the plane test passes; callers
/// should ensure the input triangle is not degenerate.
///
/// The near plane in clip space is `z = -w` for the standard right-handed
/// perspective matrix used by `Mat4::perspective`.
fn clip_near_plane(
    v0: &Vertex,
    v1: &Vertex,
    v2: &Vertex,
    out: &mut [(Vertex, Vertex, Vertex); 2],
) -> usize {
    // Plane inside test: z + w >= 0.
    let inside = |v: &Vertex| v.position.z + v.position.w >= 0.0;

    // Clip the triangle edge by edge against the near plane, collecting the
    // resulting polygon vertices (3 if fully inside, 4 if one edge is cut).
    let poly: [Vertex; 3] = [*v0, *v1, *v2];
    // Build the clipped polygon vertices.
    let mut result: [Vertex; 4] = [*v0, *v1, *v2, *v0];
    let mut rn = 0usize;

    for i in 0..3 {
        let p = poly[i];
        let q = poly[(i + 1) % 3];
        let pin = inside(&p);
        let qin = inside(&q);
        if pin {
            result[rn] = p;
            rn += 1;
        }
        if pin != qin {
            // Intersection with z + w = 0 along p->q.
            let denom = (q.position.z - p.position.z) + (q.position.w - p.position.w);
            let t = if denom.abs() > 1e-12 {
                -(p.position.z + p.position.w) / denom
            } else {
                0.0
            };
            let t = t.clamp(0.0, 1.0);
            let inter = Vertex {
                position: Vec4::new(
                    p.position.x + t * (q.position.x - p.position.x),
                    p.position.y + t * (q.position.y - p.position.y),
                    p.position.z + t * (q.position.z - p.position.z),
                    p.position.w + t * (q.position.w - p.position.w),
                ),
                color: Color::rgba(
                    (p.color.r as f32 + t * (q.color.r as f32 - p.color.r as f32))
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (p.color.g as f32 + t * (q.color.g as f32 - p.color.g as f32))
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (p.color.b as f32 + t * (q.color.b as f32 - p.color.b as f32))
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (p.color.a as f32 + t * (q.color.a as f32 - p.color.a as f32))
                        .round()
                        .clamp(0.0, 255.0) as u8,
                ),
                uv: Vec2::new(
                    p.uv.x + t * (q.uv.x - p.uv.x),
                    p.uv.y + t * (q.uv.y - p.uv.y),
                ),
            };
            result[rn] = inter;
            rn += 1;
        }
    }

    if rn < 3 {
        return 0; // entirely clipped away
    }

    // `result` holds the clipped polygon (3 or 4 verts after one plane clip).
    // For a triangle clipped by one plane, rn is 3 (fully inside) or 4 (one
    // edge cut). Emit triangles by fanning from result[0].
    if rn == 3 {
        out[0] = (result[0], result[1], result[2]);
        1
    } else {
        // rn == 4: fan into two triangles.
        out[0] = (result[0], result[1], result[2]);
        out[1] = (result[0], result[2], result[3]);
        2
    }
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
    #[cfg(feature = "std")]
    use crate::math::{Mat4, Vec3};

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

    /// A solid red texture (so any sampled texel is red). Used by the std-gated
    /// Phase 7 tests.
    #[cfg(feature = "std")]
    fn red_texture() -> Texture {
        Texture::solid(4, 4, Color::RED).unwrap()
    }

    /// Builds a view-projection matrix for a camera at (0,0,5) looking at the
    /// origin, and projects world-space points to clip space (valid clip coords
    /// for the rasterizer, with w > 0 in front of the camera). Uses std-gated
    /// `Mat4::look_at`/`perspective`, so these helpers are `std`-only.
    #[cfg(feature = "std")]
    fn mvp() -> Mat4 {
        let view = Mat4::look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
        let proj = Mat4::perspective(60.0_f32.to_radians(), 640.0 / 360.0, 0.1, 100.0);
        proj * view
    }

    /// Projects a world-space point to clip space (std-only; see `mvp`).
    #[cfg(feature = "std")]
    fn clip(p: Vec3) -> Vec4 {
        mvp() * Vec4::from_point(p)
    }

    #[test]
    #[cfg(feature = "std")]
    fn textured_triangle_samples_uv_and_modulates() {
        // Solid red texture; vertex colors are white so the result should be red.
        let texture = red_texture();
        let mut backing = [0u32; 640 * 360];
        let mut fb = Framebuffer::from_slice(&mut backing, 640, 360, 640, PixelFormat::Argb8888).unwrap();
        let mut depth = crate::depth::DepthBuffer::new(640, 360).unwrap();
        let mut r = Rasterizer::new(&mut depth);

        // A large world-space triangle in front of the camera; its clip coords
        // (via mvp) cover the framebuffer. UVs span 0..1 across the triangle.
        let v0 = Vertex { position: clip(Vec3::new(-2.0, -2.0, 0.0)), color: Color::WHITE, uv: Vec2::new(0.0, 0.0) };
        let v1 = Vertex { position: clip(Vec3::new(2.0, -2.0, 0.0)), color: Color::WHITE, uv: Vec2::new(1.0, 0.0) };
        let v2 = Vertex { position: clip(Vec3::new(0.0, 2.0, 0.0)), color: Color::WHITE, uv: Vec2::new(0.5, 1.0) };
        r.draw_triangle_textured(&mut fb, &v0, &v1, &v2, &texture, false);

        // Interior should be red (white * red texel).
        let c = fb.get_pixel(320, 180).unwrap();
        assert_eq!(c.r, 255);
        assert_eq!(c.g, 0);
        assert_eq!(c.b, 0);
    }

    #[test]
    #[cfg(feature = "std")]
    fn textured_triangle_with_color_modulation() {
        // Texture is blue; vertex color is green -> per-channel product is 0.
        let mut pixels = Vec::new();
        for _y in 0..4 {
            for _x in 0..4 {
                pixels.push(Color::BLUE); // solid blue texture
            }
        }
        let texture = Texture::new(4, 4, pixels).unwrap();
        let mut backing = [0u32; 640 * 360];
        let mut fb = Framebuffer::from_slice(&mut backing, 640, 360, 640, PixelFormat::Argb8888).unwrap();
        let mut depth = crate::depth::DepthBuffer::new(640, 360).unwrap();
        let mut r = Rasterizer::new(&mut depth);

        let v0 = Vertex { position: clip(Vec3::new(-2.0, -2.0, 0.0)), color: Color::GREEN, uv: Vec2::new(0.0, 0.0) };
        let v1 = Vertex { position: clip(Vec3::new(2.0, -2.0, 0.0)), color: Color::GREEN, uv: Vec2::new(1.0, 0.0) };
        let v2 = Vertex { position: clip(Vec3::new(0.0, 2.0, 0.0)), color: Color::GREEN, uv: Vec2::new(0.5, 1.0) };
        r.draw_triangle_textured(&mut fb, &v0, &v1, &v2, &texture, false);

        // green(0,255,0) * blue(0,0,255) per-channel product => (0,0,0).
        let c = fb.get_pixel(320, 180).unwrap();
        assert_eq!(c.r, 0);
        assert_eq!(c.g, 0);
        assert_eq!(c.b, 0);
    }

    #[test]
    #[cfg(feature = "std")]
    fn backface_culling_skips_flipped_triangle() {
        let texture = red_texture();
        let mut backing = [0u32; 640 * 360];
        let mut fb = Framebuffer::from_slice(&mut backing, 640, 360, 640, PixelFormat::Argb8888).unwrap();
        let mut depth = crate::depth::DepthBuffer::new(640, 360).unwrap();
        let mut r = Rasterizer::new(&mut depth);

        // Front-facing (CCW in world space as seen from +Z) and its reversed
        // (back-facing) winding, both as valid clip coords.
        let front = [
            Vertex { position: clip(Vec3::new(-1.0, -1.0, 0.0)), color: Color::WHITE, uv: Vec2::ZERO },
            Vertex { position: clip(Vec3::new(1.0, -1.0, 0.0)), color: Color::WHITE, uv: Vec2::ZERO },
            Vertex { position: clip(Vec3::new(0.0, 1.0, 0.0)), color: Color::WHITE, uv: Vec2::ZERO },
        ];
        let back = [
            Vertex { position: clip(Vec3::new(-1.0, -1.0, 0.0)), color: Color::WHITE, uv: Vec2::ZERO },
            Vertex { position: clip(Vec3::new(0.0, 1.0, 0.0)), color: Color::WHITE, uv: Vec2::ZERO },
            Vertex { position: clip(Vec3::new(1.0, -1.0, 0.0)), color: Color::WHITE, uv: Vec2::ZERO },
        ];

        // Front-facing renders when culling is on.
        r.draw_triangle_textured(&mut fb, &front[0], &front[1], &front[2], &texture, true);
        assert_eq!(fb.get_pixel(320, 180).unwrap().r, 255, "front face should render");

        // Back-facing is culled when culling is on.
        fb.clear(Color::BLACK);
        depth.clear();
        let mut r2 = Rasterizer::new(&mut depth);
        r2.draw_triangle_textured(&mut fb, &back[0], &back[1], &back[2], &texture, true);
        assert_eq!(fb.get_pixel(320, 180), Some(Color::BLACK), "back face should be culled");

        // Back-facing renders when culling is off.
        fb.clear(Color::BLACK);
        depth.clear();
        let mut r3 = Rasterizer::new(&mut depth);
        r3.draw_triangle_textured(&mut fb, &back[0], &back[1], &back[2], &texture, false);
        assert_eq!(fb.get_pixel(320, 180).unwrap().r, 255, "back face should render when not culled");
    }

    #[test]
    #[cfg(feature = "std")]
    fn near_plane_clipping_removes_behind_geometry() {
        let texture = red_texture();
        let mut backing = [0u32; 640 * 360];
        let mut fb = Framebuffer::from_slice(&mut backing, 640, 360, 640, PixelFormat::Argb8888).unwrap();
        fb.clear(Color::BLACK);
        let mut depth = crate::depth::DepthBuffer::new(640, 360).unwrap();
        depth.clear();
        let mut r = Rasterizer::new(&mut depth);

        // Triangle entirely behind the camera (world z = +20, camera at z=5
        // looking -Z, so this is behind the near plane). Its clip coords have
        // z + w < 0 for all vertices and must be skipped entirely.
        let behind = [
            Vertex { position: clip(Vec3::new(-2.0, -2.0, 20.0)), color: Color::WHITE, uv: Vec2::ZERO },
            Vertex { position: clip(Vec3::new(2.0, -2.0, 20.0)), color: Color::WHITE, uv: Vec2::ZERO },
            Vertex { position: clip(Vec3::new(0.0, 2.0, 20.0)), color: Color::WHITE, uv: Vec2::ZERO },
        ];
        r.draw_triangle_textured(&mut fb, &behind[0], &behind[1], &behind[2], &texture, false);
        assert_eq!(fb.get_pixel(320, 180), Some(Color::BLACK), "behind-near triangle should be clipped/skipped");
    }

    #[test]
    #[cfg(feature = "std")]
    fn near_plane_clipping_keeps_partly_visible() {
        let texture = red_texture();
        let mut backing = [0u32; 640 * 360];
        let mut fb = Framebuffer::from_slice(&mut backing, 640, 360, 640, PixelFormat::Argb8888).unwrap();
        fb.clear(Color::BLACK);
        let mut depth = crate::depth::DepthBuffer::new(640, 360).unwrap();
        depth.clear();
        let mut r = Rasterizer::new(&mut depth);

        // Triangle straddling the near plane (camera at z=5 looking -Z): one
        // vertex behind the camera (world z = +20) and two in front (world z=0).
        // Clipping should keep the front part and render it.
        let straddle = [
            Vertex { position: clip(Vec3::new(-2.0, -2.0, 20.0)), color: Color::WHITE, uv: Vec2::ZERO }, // behind
            Vertex { position: clip(Vec3::new(2.0, -2.0, 0.0)), color: Color::WHITE, uv: Vec2::ZERO },  // in front
            Vertex { position: clip(Vec3::new(0.0, 2.0, 0.0)), color: Color::WHITE, uv: Vec2::ZERO },   // in front
        ];
        r.draw_triangle_textured(&mut fb, &straddle[0], &straddle[1], &straddle[2], &texture, false);
        // The in-front portion should be visible (not entirely black).
        let mut nonblack = 0;
        for y in 0..360 {
            for x in 0..640 {
                let c = fb.get_pixel(x, y).unwrap();
                if c.r + c.g + c.b > 0 {
                    nonblack += 1;
                }
            }
        }
        assert!(nonblack > 0, "clipped straddling triangle should leave a visible front part");
    }
}





