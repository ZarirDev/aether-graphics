//! Stable rendering facade for Phase 6 (Engine Maturity).
//!
//! Provides a small, stable, high-level entry point (`Renderer`) that decouples
//! *rendering* from *platform output*:
//!
//! - The renderer holds a [`Camera`] and draws indexed triangles into a
//!   caller-owned [`Framebuffer`] with a [`crate::depth::DepthBuffer`], using
//!   the tested perspective-correct [`crate::rasterizer::Rasterizer`] underneath.
//! - Platform-specific output (saving PPM, presenting to a display, writing to
//!   a kernel framebuffer device) lives entirely OUTSIDE this module and is fed
//!   the finished framebuffer. The renderer has no I/O or OS dependencies.
//! - The API is designed to be stable and suitable for external integration
//!   (e.g. an OS kernel supplying a linear framebuffer via
//!   `Framebuffer::from_slice`).
//!
//! This module requires the `alloc` feature (it uses `DepthBuffer`), but the
//! `Renderer` itself only writes into the caller-supplied `Framebuffer` and does
//! not allocate.

use crate::color::Color;
use crate::depth::DepthBuffer;
use crate::framebuffer::Framebuffer;
use crate::math::{Mat4, Vec2, Vec3, Vec4};
use crate::rasterizer::{Rasterizer, Vertex};

/// A camera descriptor for a simple perspective setup.
///
/// Lightweight stable value type; matrices come from
/// [`Mat4::look_at`] / [`Mat4::perspective`].
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    /// Eye position in world space.
    pub eye: Vec3,
    /// Point the camera looks at.
    pub target: Vec3,
    /// World-up hint.
    pub up: Vec3,
    /// Vertical field of view in radians.
    pub fovy_radians: f32,
    /// Near plane distance.
    pub near: f32,
    /// Far plane distance.
    pub far: f32,
}

impl Camera {
    pub const fn new(
        eye: Vec3,
        target: Vec3,
        up: Vec3,
        fovy_radians: f32,
        near: f32,
        far: f32,
    ) -> Self {
        Self {
            eye,
            target,
            up,
            fovy_radians,
            near,
            far,
        }
    }

    /// A default camera looking at the origin from +Z.
    pub fn default_front() -> Self {
        Self::new(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::ZERO,
            Vec3::Y,
            60.0_f32.to_radians(),
            0.1,
            100.0,
        )
    }

    /// Builds the combined view-projection matrix for a given aspect ratio.
    #[inline]
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_at(self.eye, self.target, self.up);
        let proj = Mat4::perspective(self.fovy_radians, aspect, self.near, self.far);
        proj * view
    }
}

/// A single triangle with three 3D world-space positions and per-vertex colors.
#[derive(Debug, Clone, Copy)]
pub struct Triangle {
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
    pub color_a: Color,
    pub color_b: Color,
    pub color_c: Color,
}

impl Triangle {
    pub const fn new(
        a: Vec3,
        b: Vec3,
        c: Vec3,
        color_a: Color,
        color_b: Color,
        color_c: Color,
    ) -> Self {
        Self {
            a,
            b,
            c,
            color_a,
            color_b,
            color_c,
        }
    }
}

/// A stable rendering facade: camera + indexed triangle rendering into a
/// caller-owned framebuffer with depth buffering.
///
/// Holds no platform-specific state and performs no I/O. The finished frame is
/// handed to whatever output backend the host chooses (see `output::ppm` for a
/// std-only example).
pub struct Renderer {
    camera: Camera,
}

impl Renderer {
    /// Creates a renderer with the given camera.
    pub fn new(camera: Camera) -> Self {
        Self { camera }
    }

    /// Creates a renderer with the default front-facing camera.
    pub fn default_camera() -> Self {
        Self::new(Camera::default_front())
    }

    /// Returns the underlying camera.
    #[inline]
    pub const fn camera(&self) -> &Camera {
        &self.camera
    }

    /// Sets the camera.
    #[inline]
    pub fn set_camera(&mut self, camera: Camera) {
        self.camera = camera;
    }

    /// Draws a single `Triangle` into `fb` with depth testing against `depth`.
    ///
    /// The triangle's world-space vertices are transformed by the camera's
    /// view-projection matrix and rasterized with perspective-correct
    /// interpolation. Pixels failing the depth test are left untouched.
    pub fn draw_triangle(&self, fb: &mut Framebuffer<'_>, depth: &mut DepthBuffer, tri: &Triangle) {
        let aspect = fb.width() as f32 / fb.height() as f32;
        let mvp = self.camera.view_projection(aspect);

        let v = |p: Vec3, color: Color| Vertex {
            position: mvp * Vec4::from_point(p),
            color,
            uv: Vec2::ZERO,
        };

        let mut rasterizer = Rasterizer::new(depth);
        rasterizer.draw_triangle(fb, &v(tri.a, tri.color_a), &v(tri.b, tri.color_b), &v(tri.c, tri.color_c));
    }

    /// Draws multiple triangles into `fb` with depth testing against `depth`.
    pub fn draw_triangles(
        &self,
        fb: &mut Framebuffer<'_>,
        depth: &mut DepthBuffer,
        tris: &[Triangle],
    ) {
        for tri in tris {
            self.draw_triangle(fb, depth, tri);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::PixelFormat;
    use crate::framebuffer::OwnedFramebuffer;

    #[test]
    fn default_camera_points_at_origin() {
        let cam = Camera::default_front();
        assert_eq!(cam.eye, Vec3::new(0.0, 0.0, 5.0));
        assert_eq!(cam.target, Vec3::ZERO);
    }

    #[test]
    fn view_projection_keeps_origin_in_front() {
        let cam = Camera::default_front();
        let mvp = cam.view_projection(16.0 / 9.0);
        let v = mvp * Vec4::from_point(Vec3::ZERO);
        assert!(v.w.is_finite() && v.w > 0.0);
    }

    #[test]
    fn renderer_draws_front_facing_triangle() {
        let mut owned = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        let mut depth = DepthBuffer::new(160, 120).unwrap();
        fb.clear(Color::BLACK);
        depth.clear();

        let renderer = Renderer::default_camera();
        let tri = Triangle::new(
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Color::RED,
            Color::GREEN,
            Color::BLUE,
        );
        renderer.draw_triangle(&mut fb, &mut depth, &tri);

        // Interior pixel should be shaded (not black).
        let center = fb.get_pixel(80, 60).unwrap();
        assert!(
            center.r + center.g + center.b > 0,
            "center should be shaded, got {center:?}"
        );
    }

    #[test]
    fn renderer_degenerate_triangle_is_safe() {
        let mut owned = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        let mut depth = DepthBuffer::new(160, 120).unwrap();
        fb.clear(Color::BLACK);
        depth.clear();

        let renderer = Renderer::default_camera();
        // Collinear vertices => zero-area, must be skipped without panic.
        let tri = Triangle::new(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(2.0, 2.0, 0.0),
            Color::RED,
            Color::RED,
            Color::RED,
        );
        renderer.draw_triangle(&mut fb, &mut depth, &tri);
        // Nothing panicked; frame stays black (or at least valid).
        assert_eq!(fb.get_pixel(80, 60), Some(Color::BLACK));
    }

    #[test]
    fn renderer_works_with_padded_stride() {
        let width = 100usize;
        let height = 100usize;
        let stride = 128usize;
        let mut backing = vec![0u32; stride * height];
        let mut fb =
            Framebuffer::from_slice(&mut backing, width, height, stride, PixelFormat::Argb8888)
                .unwrap();
        let mut depth = DepthBuffer::new(width, height).unwrap();
        fb.clear(Color::BLACK);
        depth.clear();

        let renderer = Renderer::default_camera();
        let tri = Triangle::new(
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Color::RED,
            Color::GREEN,
            Color::BLUE,
        );
        renderer.draw_triangle(&mut fb, &mut depth, &tri);
        let center = fb.get_pixel(50, 50).unwrap();
        assert!(
            center.r + center.g + center.b > 0,
            "padded framebuffer center should be shaded"
        );
    }

    #[test]
    fn depth_test_hides_far_triangle() {
        let mut owned = OwnedFramebuffer::new(200, 150, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        let mut depth = DepthBuffer::new(200, 150).unwrap();
        fb.clear(Color::BLACK);
        depth.clear();

        let renderer = Renderer::default_camera();
        // Far triangle (z = -1) red, drawn first; near triangle (z = +1) blue.
        // Perspective projection flips Z, so verify by which one survives at center.
        let far = Triangle::new(
            Vec3::new(-2.0, -2.0, -1.0),
            Vec3::new(2.0, -2.0, -1.0),
            Vec3::new(0.0, 2.0, -1.0),
            Color::RED,
            Color::RED,
            Color::RED,
        );
        let near = Triangle::new(
            Vec3::new(-0.5, -0.5, 1.0),
            Vec3::new(0.5, -0.5, 1.0),
            Vec3::new(0.0, 0.5, 1.0),
            Color::BLUE,
            Color::BLUE,
            Color::BLUE,
        );
        renderer.draw_triangle(&mut fb, &mut depth, &far);
        renderer.draw_triangle(&mut fb, &mut depth, &near);

        // Center should be the near (blue) triangle.
        let center = fb.get_pixel(100, 75).unwrap();
        assert_eq!(center.b, 255, "near blue should win depth test");
        assert_eq!(center.r, 0);
    }
}
