//! Phase 3 smoke test: renders a 3D tetrahedron at an angle, with per-face
//! colors and depth buffering, to a PPM file.
//!
//! The model is rotated around Y and X so it sits at an angle — you can see
//! depth rather than a flat face-on triangle. Each face has a distinct color
//! so the 3D structure is visually clear.
//!
//! Run with:
//!   cargo run --example phase3

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec2, Vec3, Vec4};
use aether::rasterizer::{Rasterizer, Vertex};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 640;
    const HEIGHT: usize = 360;

    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

    // Camera looks at the origin from +Z.
    let view = Mat4::look_at(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective(
        60.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    );
    let mvp = proj * view;

    // Tilt the model so it sits at an angle — perspective makes farther parts
    // smaller, and the depth buffer handles occlusion between faces.
    let rot = Mat4::rotation_y(0.5) * Mat4::rotation_x(0.35);

    let transform = |p: Vec3| -> Vec4 { mvp * rot * Vec4::from_point(p) };

    // Tetrahedron vertices.
    let top = Vec3::new(0.0, 1.0, 0.0);
    let bl = Vec3::new(-1.0, -1.0, 1.0);  // bottom-left front
    let br = Vec3::new(1.0, -1.0, 1.0);   // bottom-right front
    let back = Vec3::new(0.0, -1.0, -1.0);// bottom back

    let v = |p: Vec3, color: Color| Vertex {
        position: transform(p),
        color,
        uv: Vec2::ZERO,
    };

    fb.clear(Color::BLACK);
    depth.clear();
    let mut rasterizer = Rasterizer::new(&mut depth);

    // Release the rasterizer's mutable borrow before accessing `depth` again.

    // Each face gets a distinct color so the 3D structure is visually clear.
    // Front face — red
    rasterizer.draw_triangle(
        &mut fb,
        &v(top, Color::RED),
        &v(bl, Color::RED),
        &v(br, Color::RED),
    );
    // Right face — green
    rasterizer.draw_triangle(
        &mut fb,
        &v(top, Color::GREEN),
        &v(br, Color::GREEN),
        &v(back, Color::GREEN),
    );
    // Left face — blue
    rasterizer.draw_triangle(
        &mut fb,
        &v(top, Color::BLUE),
        &v(back, Color::BLUE),
        &v(bl, Color::BLUE),
    );
    // Bottom face — yellow
    let yellow = Color::rgba(255, 255, 0, 255);
    rasterizer.draw_triangle(
        &mut fb,
        &v(bl, yellow),
        &v(br, yellow),
        &v(back, yellow),
    );

    let out_path = "out/phase3_test.ppm";
    aether::output::ppm::save_ppm(&fb, out_path)?;
    println!("Wrote {WIDTH}x{HEIGHT} frame to {out_path}");

    Ok(())
}
