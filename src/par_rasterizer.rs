//! Parallel tile-based rasterizer for Phase 11 (Performance Engineering).
//!
//! Divides the framebuffer into horizontal strips and renders each strip on a
//! separate thread using std::thread::scope (no external dependencies). Each
//! thread uses its own local DepthBuffer, so there are no shared mutable
//! references and no data races. Screen-space coordinates are computed against
//! the full framebuffer dimensions, then mapped to strip-relative coordinates
//! for writing, so triangles that span multiple strips produce identical
//! results regardless of which thread renders them.
//!
//! This demonstrates:
//! - Multithreaded tile-based rendering (Phase 11 expectation)
//! - Cache-aware framebuffer access via horizontal strip partitioning
//! - Reproducible, dependency-free parallelism using std::thread only

use crate::color::{Color, PixelFormat};
use crate::depth::DepthBuffer;
use crate::framebuffer::Framebuffer;
use crate::math::{Vec2, Vec4};
use crate::texture::Texture;

/// A triangle with clip-space positions and attributes, suitable for parallel
/// rendering (owned data, no borrows).
#[derive(Debug, Clone, Copy)]
pub struct TriVertex {
    /// Clip-space position `(x, y, z, w)` after the model-view-projection transform.
    pub position: Vec4,
    /// Vertex color.
    pub color: Color,
    /// Texture coordinates `(u, v)`.
    pub uv: Vec2,
}

/// Renders triangles in parallel across horizontal strips.
///
/// The framebuffer is divided into `num_threads` horizontal strips. Each strip
/// is rendered by a separate thread with its own local [`DepthBuffer`]. Since
/// strips are disjoint row ranges, there are no shared mutable references and
/// no data races.
///
/// Returns the total number of triangles submitted (before culling/clipping).
pub fn render_triangles_parallel(
    fb: &mut Framebuffer<'_>,
    triangles: &[(TriVertex, TriVertex, TriVertex)],
    texture: &Texture,
    cull_backface: bool,
    num_threads: usize,
) -> usize {
    let n = num_threads.clamp(1, num_available_threads());
    let width = fb.width();
    let height = fb.height();
    let stride = fb.stride();
    let format = fb.format();

    let strip_height = height.div_ceil(n);

    // Get the raw pixel slice and split into horizontal strips.
    let pixels = fb.pixels_mut();
    let mut strips: Vec<&mut [u32]> = Vec::new();
    let mut remaining = pixels;
    let mut y_start = 0;

    while !remaining.is_empty() && y_start < height {
        let h = strip_height.min(height - y_start);
        let strip_len = h * stride;
        let (strip, rest) = remaining.split_at_mut(strip_len);
        strips.push(strip);
        remaining = rest;
        y_start += h;
    }

    // Spawn one thread per strip using std::thread::scope, which allows
    // borrowing from the parent scope (the strip slices).
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(strips.len());
        for (i, strip) in strips.into_iter().enumerate() {
            let strip_y = i * strip_height;
            let strip_h = strip_height.min(height - strip_y);
            let triangles = triangles.to_vec();

            let handle = s.spawn(move || {
                render_strip(
                    strip,
                    width,
                    strip_h,
                    stride,
                    format,
                    strip_y,
                    height, // full_height for viewport transform
                    &triangles,
                    texture,
                    cull_backface,
                )
            });
            handles.push(handle);
        }

        for handle in handles {
            handle.join().expect("thread panicked");
        }
    });

    // Return the number of unique triangles submitted (not per-thread count).
    triangles.len()
}

/// Number of available CPU threads.
fn num_available_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Renders all triangles into a single horizontal strip of the framebuffer.
///
/// `pixels` is the pixel slice for this strip (already split from the full
/// framebuffer). `full_height` is the full framebuffer height, used for the
/// viewport transform so that screen coordinates are consistent across strips.
/// `strip_y_offset` is the row offset of this strip within the full framebuffer.
fn render_strip(
    pixels: &mut [u32],
    fb_width: usize,
    strip_height: usize,
    stride: usize,
    format: PixelFormat,
    strip_y_offset: usize,
    full_height: usize,
    triangles: &[(TriVertex, TriVertex, TriVertex)],
    texture: &Texture,
    cull_backface: bool,
) {
    // Local depth buffer for this strip — no sharing, no synchronization needed.
    let mut depth = DepthBuffer::new(fb_width, strip_height).unwrap();

    // Strip framebuffer view. The strip's row 0 corresponds to row
    // `strip_y_offset` in the full framebuffer.
    let mut strip_fb = Framebuffer::from_slice(
        pixels,
        fb_width,
        strip_height,
        stride,
        format,
    )
    .unwrap();

    for (v0, v1, v2) in triangles {
        // Clip against the near plane.
        let mut clipped: [(TriVertex, TriVertex, TriVertex); 2] =
            [(*v0, *v1, *v2), (*v0, *v1, *v2)];
        let n = clip_near_plane_tri(v0, v1, v2, &mut clipped);

        for i in 0..n {
            let (t0, t1, t2) = clipped[i];
            draw_textured_triangle_strip(
                &mut strip_fb,
                &mut depth,
                &t0,
                &t1,
                &t2,
                texture,
                cull_backface,
                strip_y_offset,
                full_height,
            );
        }
    }
}

/// Clips a triangle against the camera near plane `z + w >= 0` (clip space).
///
/// Sutherland–Hodgman against a single plane. Returns the number of output
/// triangles written (0, 1, or 2).
fn clip_near_plane_tri(
    v0: &TriVertex,
    v1: &TriVertex,
    v2: &TriVertex,
    out: &mut [(TriVertex, TriVertex, TriVertex); 2],
) -> usize {
    let inside = |v: &TriVertex| v.position.z + v.position.w >= 0.0;

    let poly: [TriVertex; 3] = [*v0, *v1, *v2];
    let mut result: [TriVertex; 4] = [*v0, *v1, *v2, *v0];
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
            let denom = (q.position.z - p.position.z) + (q.position.w - p.position.w);
            let t = if denom.abs() > 1e-12 {
                -(p.position.z + p.position.w) / denom
            } else {
                0.0
            };
            let t = t.clamp(0.0, 1.0);
            let inter = TriVertex {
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

/// Core textured triangle rasterizer for a strip.
///
/// Screen-space coordinates are computed against `full_height` (the full
/// framebuffer height) for the viewport transform so they are consistent
/// across strips. `strip_y_offset` converts them to strip-relative coordinates
/// for writing.
fn draw_textured_triangle_strip(
    fb: &mut Framebuffer<'_>,
    depth: &mut DepthBuffer,
    v0: &TriVertex,
    v1: &TriVertex,
    v2: &TriVertex,
    texture: &Texture,
    cull_backface: bool,
    strip_y_offset: usize,
    full_height: usize,
) {
    // Project each vertex using the full framebuffer height for the viewport
    // transform, so screen coordinates are consistent across strips.
    let p0 = match project_full(v0, fb.width(), full_height) {
        Some(p) => p,
        None => return,
    };
    let p1 = match project_full(v1, fb.width(), full_height) {
        Some(p) => p,
        None => return,
    };
    let p2 = match project_full(v2, fb.width(), full_height) {
        Some(p) => p,
        None => return,
    };

    let area2 = edge(p0, p1, ScreenPoint::new(p2.screen_x, p2.screen_y));
    if area2 == 0 {
        return; // degenerate
    }
    if cull_backface && area2 < 0 {
        return; // back-facing
    }

    let width = fb.width() as i32;
    let strip_height = fb.height() as i32;
    // Convert screen Y to strip-relative for edge function consistency.
    // Screen X is identical in full and strip coordinates (horizontal strips).
    let p0y = p0.screen_y - strip_y_offset as i32;
    let p1y = p1.screen_y - strip_y_offset as i32;
    let p2y = p2.screen_y - strip_y_offset as i32;
    let min_x = p0
        .screen_x
        .min(p1.screen_x)
        .min(p2.screen_x)
        .clamp(0, width - 1);
    let max_x = p0
        .screen_x
        .max(p1.screen_x)
        .max(p2.screen_x)
        .clamp(0, width - 1);
    let min_y = p0y.min(p1y).min(p2y).clamp(0, strip_height - 1);
    let max_y = p0y.max(p1y).max(p2y).clamp(0, strip_height - 1);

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

    // Strip-relative projected vertices for edge function consistency.
    let p0s = ProjectedVertex {
        screen_x: p0.screen_x,
        screen_y: p0y,
        ndc_z: p0.ndc_z,
    };
    let p1s = ProjectedVertex {
        screen_x: p1.screen_x,
        screen_y: p1y,
        ndc_z: p1.ndc_z,
    };
    let p2s = ProjectedVertex {
        screen_x: p2.screen_x,
        screen_y: p2y,
        ndc_z: p2.ndc_z,
    };

    for y in min_y..=max_y {
        let row = match fb.row_mut(y as usize) {
            Some(r) => r,
            None => continue,
        };
        for x in min_x..=max_x {
            let w0 = edge(p0s, p1s, ScreenPoint::new(x, y));
            let w1 = edge(p1s, p2s, ScreenPoint::new(x, y));
            let w2 = edge(p2s, p0s, ScreenPoint::new(x, y));
            let area_f = area2 as f32;
            let b0 = w1 as f32 / area_f; // opposite edge (p1, p2) -> vertex 0
            let b1 = w2 as f32 / area_f; // opposite edge (p2, p0) -> vertex 1
            let b2 = w0 as f32 / area_f; // opposite edge (p0, p1) -> vertex 2
            if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                continue; // Outside the triangle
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

            // Depth: NDC z is affine in 1/w, linear in screen space over a
            // planar triangle.
            let ndc0 = v0.position.z * inv_w0;
            let ndc1 = v1.position.z * inv_w1;
            let ndc2 = v2.position.z * inv_w2;
            let depth_val = b0 * ndc0 + b1 * ndc1 + b2 * ndc2;

            // Depth test uses strip-framebuffer coordinates (y is strip-relative).
            if !depth.test(x as usize, y as usize, depth_val) {
                continue;
            }
            row[x as usize] = color.pack(format);
            depth.set_depth(x as usize, y as usize, depth_val);
        }
    }
}

/// Projects a clip-space vertex to screen space using the full framebuffer
/// height for the viewport transform.
fn project_full(v: &TriVertex, full_width: usize, full_height: usize) -> Option<ProjectedVertex> {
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
    let width = full_width as f32;
    let height = full_height as f32;
    let screen_x = roundf((ndc_x + 1.0) * 0.5 * width) as i32;
    let screen_y = roundf((1.0 - ndc_y) * 0.5 * height) as i32;

    Some(ProjectedVertex {
        screen_x,
        screen_y,
        ndc_z,
    })
}

/// A vertex projected to screen-space integer coordinates.
#[allow(dead_code)]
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

/// Twice the signed area of the triangle `(a, b, p)` using the 2D cross
/// product (edge function).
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::PixelFormat;
    use crate::framebuffer::OwnedFramebuffer;

    /// Builds a view-projection matrix for a camera at (0,0,5) looking at the
    /// origin, and projects world-space points to clip space. Uses std-gated
    /// `Mat4::look_at`/`perspective`, so this helper is `std`-only.
    #[cfg(feature = "std")]
    fn mvp() -> crate::math::Mat4 {
        let view = crate::math::Mat4::look_at(
            crate::math::Vec3::new(0.0, 0.0, 5.0),
            crate::math::Vec3::ZERO,
            crate::math::Vec3::Y,
        );
        let proj = crate::math::Mat4::perspective(
            60.0_f32.to_radians(),
            640.0 / 360.0,
            0.1,
            100.0,
        );
        proj * view
    }

    /// Projects a world-space point to clip space (std-only; see `mvp`).
    #[cfg(feature = "std")]
    fn clip(p: crate::math::Vec3) -> Vec4 {
        mvp() * Vec4::from_point(p)
    }

    /// Renders the same triangles single-threaded and multi-threaded and
    /// verifies the pixel buffers are byte-identical.
    #[test]
    #[cfg(feature = "std")]
    fn parallel_matches_single_threaded() {
        use crate::depth::DepthBuffer;
        use crate::rasterizer::{Rasterizer, Vertex};

        let texture = Texture::solid(4, 4, Color::WHITE).unwrap();

        // Three triangles forming a simple scene.
        let tris: [(TriVertex, TriVertex, TriVertex); 3] = [
            (
                TriVertex {
                    position: clip(crate::math::Vec3::new(-2.0, -2.0, 0.0)),
                    color: Color::RED,
                    uv: Vec2::ZERO,
                },
                TriVertex {
                    position: clip(crate::math::Vec3::new(2.0, -2.0, 0.0)),
                    color: Color::GREEN,
                    uv: Vec2::ZERO,
                },
                TriVertex {
                    position: clip(crate::math::Vec3::new(0.0, 2.0, 0.0)),
                    color: Color::BLUE,
                    uv: Vec2::ZERO,
                },
            ),
            (
                TriVertex {
                    position: clip(crate::math::Vec3::new(-1.0, -1.0, 2.0)),
                    color: Color::rgba(255, 255, 0, 255),
                    uv: Vec2::ZERO,
                },
                TriVertex {
                    position: clip(crate::math::Vec3::new(1.0, -1.0, 2.0)),
                    color: Color::rgba(0, 255, 255, 255),
                    uv: Vec2::ZERO,
                },
                TriVertex {
                    position: clip(crate::math::Vec3::new(0.0, 1.0, 2.0)),
                    color: Color::rgba(255, 0, 255, 255),
                    uv: Vec2::ZERO,
                },
            ),
            (
                TriVertex {
                    position: clip(crate::math::Vec3::new(-1.5, 1.5, 1.0)),
                    color: Color::WHITE,
                    uv: Vec2::ZERO,
                },
                TriVertex {
                    position: clip(crate::math::Vec3::new(1.5, 1.5, 1.0)),
                    color: Color::WHITE,
                    uv: Vec2::ZERO,
                },
                TriVertex {
                    position: clip(crate::math::Vec3::new(0.0, -0.5, 1.0)),
                    color: Color::WHITE,
                    uv: Vec2::ZERO,
                },
            ),
        ];

        // Single-threaded reference render.
        let mut fb1 = OwnedFramebuffer::new(320, 240, PixelFormat::Argb8888).unwrap();
        let mut depth1 = DepthBuffer::new(320, 240).unwrap();
        let mut fb1_view = fb1.as_framebuffer_mut();
        fb1_view.clear(Color::BLACK);
        depth1.clear();
        let mut rasterizer = Rasterizer::new(&mut depth1);
        for (v0, v1, v2) in &tris {
            rasterizer.draw_triangle_textured(
                &mut fb1_view,
                &Vertex {
                    position: v0.position,
                    color: v0.color,
                    uv: v0.uv,
                },
                &Vertex {
                    position: v1.position,
                    color: v1.color,
                    uv: v1.uv,
                },
                &Vertex {
                    position: v2.position,
                    color: v2.color,
                    uv: v2.uv,
                },
                &texture,
                false,
            );
        }
        let pixels1 = fb1_view.pixels().to_vec();

        // Multi-threaded render (4 threads).
        let mut fb2 = OwnedFramebuffer::new(320, 240, PixelFormat::Argb8888).unwrap();
        let mut fb2_view = fb2.as_framebuffer_mut();
        let tri_refs: Vec<_> = tris
            .iter()
            .map(|(a, b, c)| (*a, *b, *c))
            .collect();
        let submitted = render_triangles_parallel(
            &mut fb2_view,
            &tri_refs,
            &texture,
            false,
            4,
        );
        assert_eq!(submitted, 3, "all 3 triangles submitted");
        let pixels2 = fb2_view.pixels().to_vec();

        // Pixel buffers must be byte-identical.
        assert_eq!(
            pixels1, pixels2,
            "parallel and single-threaded renders must produce identical output"
        );
    }

    /// Parallel rendering with 1 thread produces the same result as 4 threads.
    #[test]
    #[cfg(feature = "std")]
    fn parallel_one_thread_matches_four() {
        // use crate::depth::DepthBuffer;
        // use crate::rasterizer::{Rasterizer, Vertex};

        let texture = Texture::solid(8, 8, Color::RED).unwrap();
        let tri = (
            TriVertex {
                position: clip(crate::math::Vec3::new(-1.0, -1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
            TriVertex {
                position: clip(crate::math::Vec3::new(1.0, -1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
            TriVertex {
                position: clip(crate::math::Vec3::new(0.0, 1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
        );

        // 1 thread.
        let mut fb1 = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb1_view = fb1.as_framebuffer_mut();
        let submitted1 = render_triangles_parallel(
            &mut fb1_view,
            &[tri],
            &texture,
            false,
            1,
        );
        assert_eq!(submitted1, 1);
        let pixels1 = fb1_view.pixels().to_vec();

        // 4 threads.
        let mut fb2 = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb2_view = fb2.as_framebuffer_mut();
        let submitted2 = render_triangles_parallel(
            &mut fb2_view,
            &[tri],
            &texture,
            false,
            4,
        );
        assert_eq!(submitted2, 1);
        let pixels2 = fb2_view.pixels().to_vec();

        assert_eq!(
            pixels1, pixels2,
            "1-thread and 4-thread renders must produce identical output"
        );
    }

    /// Backface culling works in parallel mode.
    #[test]
    #[cfg(feature = "std")]
    fn parallel_backface_culling() {
        // use crate::depth::DepthBuffer;
        // use crate::rasterizer::{Rasterizer, Vertex};

        let texture = Texture::solid(4, 4, Color::RED).unwrap();

        // Front-facing (CCW) and back-facing (CW) versions of the same triangle.
        let front = (
            TriVertex {
                position: clip(crate::math::Vec3::new(-1.0, -1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
            TriVertex {
                position: clip(crate::math::Vec3::new(1.0, -1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
            TriVertex {
                position: clip(crate::math::Vec3::new(0.0, 1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
        );
        let back = (
            TriVertex {
                position: clip(crate::math::Vec3::new(-1.0, -1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
            TriVertex {
                position: clip(crate::math::Vec3::new(0.0, 1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
            TriVertex {
                position: clip(crate::math::Vec3::new(1.0, -1.0, 0.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
        );

        // With culling: front renders, back is skipped.
        let mut fb = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb_view = fb.as_framebuffer_mut();
        let submitted = render_triangles_parallel(
            &mut fb_view,
            &[front, back],
            &texture,
            true, // cull backfaces
            2,
        );
        assert_eq!(submitted, 2, "both triangles submitted (before culling)");
        let center = fb_view.get_pixel(80, 60).unwrap();
        assert_eq!(
            center.r, 255,
            "front face should render red at center with culling on"
        );

        // Without culling: both render.
        let mut fb2 = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb2_view = fb2.as_framebuffer_mut();
        fb2_view.clear(Color::BLACK);
        let _submitted = render_triangles_parallel(
            &mut fb2_view,
            &[back],
            &texture,
            false, // no culling
            2,
        );
        let center2 = fb2_view.get_pixel(80, 60).unwrap();
        assert_eq!(
            center2.r, 255,
            "back face should render red at center with culling off"
        );
    }

    /// Near-plane clipping works in parallel mode: entirely-behind geometry is skipped.
    #[test]
    #[cfg(feature = "std")]
    fn parallel_near_plane_clipping() {
        let texture = Texture::solid(4, 4, Color::RED).unwrap();

        // Triangle entirely behind the camera.
        let behind = (
            TriVertex {
                position: clip(crate::math::Vec3::new(-2.0, -2.0, 20.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
            TriVertex {
                position: clip(crate::math::Vec3::new(2.0, -2.0, 20.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
            TriVertex {
                position: clip(crate::math::Vec3::new(0.0, 2.0, 20.0)),
                color: Color::WHITE,
                uv: Vec2::ZERO,
            },
        );

        let mut fb = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb_view = fb.as_framebuffer_mut();
        fb_view.clear(Color::BLACK);
        let submitted = render_triangles_parallel(
            &mut fb_view,
            &[behind],
            &texture,
            false,
            2,
        );
        assert_eq!(submitted, 1, "triangle submitted (before clipping)");
        let center = fb_view.get_pixel(80, 60).unwrap();
        assert_eq!(
            center, Color::BLACK,
            "behind-near triangle should be clipped to black"
        );
    }
}
