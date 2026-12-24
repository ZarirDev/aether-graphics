//! Phase 2 smoke test: 2D software rendering.
//!
//! Renders lines, a transformed rectangle (as two triangles), and a
//! gradient-filled triangle to a PPM file, demonstrating Bresenham lines,
//! edge-function triangle rasterization, barycentric color interpolation,
//! and Mat3 2D transformations.
//!
//! Run with:
//!   cargo run --example phase2

use aether::color::{Color, PixelFormat};
use aether::draw2d::{draw_line, draw_triangle, Vertex2D};
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat3, Vec2};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 640;
    const HEIGHT: usize = 360;

    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();

    // Clear to black.
    fb.clear(Color::BLACK);

    // --- Bresenham lines: a wireframe star around the center ---
    let cx = WIDTH as i32 / 4;
    let cy = HEIGHT as i32 / 2;
    let radius = 120i32;

    for i in 0..6 {
        let angle0 = i as f32 * std::f32::consts::PI / 3.0;
        let angle1 = ((i + 2) % 6) as f32 * std::f32::consts::PI / 3.0;
        let x0 = (cx as f32 + angle0.cos() * radius as f32) as i32;
        let y0 = (cy as f32 + angle0.sin() * radius as f32) as i32;
        let x1 = (cx as f32 + angle1.cos() * radius as f32) as i32;
        let y1 = (cy as f32 + angle1.sin() * radius as f32) as i32;
        draw_line(&mut fb, x0, y0, x1, y1, Color::WHITE);
    }

    // --- Mat3 2D transformations: translate + rotate + scale ---
    let transform = Mat3::translation(Vec2::new(420.0, 200.0))
        * Mat3::rotation(0.5)
        * Mat3::scale(Vec2::new(1.5, 1.0));

    let square = [
        Vec2::new(-40.0, -40.0),
        Vec2::new(40.0, -40.0),
        Vec2::new(40.0, 40.0),
        Vec2::new(-40.0, 40.0),
    ];

    let transformed: Vec<Vec2> = square.iter().map(|p| transform * *p).collect();

    // Draw the transformed square as two triangles with barycentric color interpolation.
    draw_triangle(
        &mut fb,
        &Vertex2D {
            position: transformed[0],
            color: Color::RED,
        },
        &Vertex2D {
            position: transformed[1],
            color: Color::GREEN,
        },
        &Vertex2D {
            position: transformed[2],
            color: Color::BLUE,
        },
    );
    draw_triangle(
        &mut fb,
        &Vertex2D {
            position: transformed[0],
            color: Color::RED,
        },
        &Vertex2D {
            position: transformed[2],
            color: Color::BLUE,
        },
        &Vertex2D {
            position: transformed[3],
            color: Color::rgba(255, 255, 0, 255),
        },
    );

    // --- Gradient triangle: per-vertex colors interpolated across the face ---
    draw_triangle(
        &mut fb,
        &Vertex2D {
            position: Vec2::new(100.0, 300.0),
            color: Color::rgba(255, 0, 0, 255),
        },
        &Vertex2D {
            position: Vec2::new(250.0, 300.0),
            color: Color::rgba(0, 255, 0, 255),
        },
        &Vertex2D {
            position: Vec2::new(175.0, 150.0),
            color: Color::rgba(0, 0, 255, 255),
        },
    );

    let out_path = "out/phase2_test.ppm";
    aether::output::ppm::save_ppm(&fb, out_path)?;
    println!("Wrote {WIDTH}x{HEIGHT} frame to {out_path}");

    Ok(())
}
