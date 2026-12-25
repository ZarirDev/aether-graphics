//! Minimal texture mapping test — renders a single textured quad filling
//! most of the screen and verifies pixel-by-pixel that UVs map correctly.
//!
//! Run with:
//!   cargo run --example texture_test

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec2, Vec3, Vec4};
use aether::rasterizer::{Rasterizer, Vertex};
use aether::texture::Texture;
use aether::output::ppm::save_ppm;

const W: usize = 320;
const H: usize = 240;

/// Builds a 2-color checker texture: even squares are light, odd squares are dark.
fn checker_tex(size: usize, squares: usize) -> Texture {
    let mut pixels = Vec::with_capacity(size * size);
    let cell = size / squares;
    for y in 0..size {
        for x in 0..size {
            let parity = ((x / cell) + (y / cell)) % 2;
            pixels.push(if parity == 0 { Color::rgb(200, 200, 200) } else { Color::rgb(60, 60, 60) });
        }
    }
    Texture::new(size, size, pixels).unwrap()
}

fn is_light(c: Color) -> bool {
    c.r > 150 && c.g > 150 && c.b > 150
}

fn is_dark(c: Color) -> bool {
    c.r < 100 && c.g < 100 && c.b < 100
}

fn main() {
    let mut texture = checker_tex(64, 8); // 64x64, 8x8 squares
    texture.set_bilinear(false); // nearest sampling for crisp verification

    let mut owned = OwnedFramebuffer::new(W, H, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(W, H).unwrap();

    fb.clear(Color::BLACK);
    depth.clear();

    // Camera at (0,0,1) with 90° FOV: at Z=0 the frustum spans [-1,1] in both
    // axes. The quad from (-1,-1,0) to (1,1,0) projects to screen approx
    // (40,0)-(280,240), filling the center of the screen.
    let view = Mat4::look_at(Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective(90.0_f32.to_radians(), W as f32 / H as f32, 0.1, 10.0);
    let mvp = proj * view;

    // A quad from world (-1,-1,0) to (1,1,0), UVs map full texture to quad.
    // Aether's sampler: V=0 is top of texture, V=1 is bottom.
    let v0 = Vertex {
        position: mvp * Vec4::from_point(Vec3::new(-1.0, -1.0, 0.0)),
        color: Color::WHITE,
        uv: Vec2::new(0.0, 1.0), // bottom-left of texture
    };
    let v1 = Vertex {
        position: mvp * Vec4::from_point(Vec3::new(1.0, -1.0, 0.0)),
        color: Color::WHITE,
        uv: Vec2::new(1.0, 1.0), // bottom-right
    };
    let v2 = Vertex {
        position: mvp * Vec4::from_point(Vec3::new(1.0, 1.0, 0.0)),
        color: Color::WHITE,
        uv: Vec2::new(1.0, 0.0), // top-right
    };
    let v3 = Vertex {
        position: mvp * Vec4::from_point(Vec3::new(-1.0, 1.0, 0.0)),
        color: Color::WHITE,
        uv: Vec2::new(0.0, 0.0), // top-left
    };

    let mut rasterizer = Rasterizer::new(&mut depth);
    rasterizer.draw_triangle_textured(&mut fb, &v0, &v1, &v2, &texture, false);
    rasterizer.draw_triangle_textured(&mut fb, &v0, &v2, &v3, &texture, false);

    save_ppm(&fb, "out/texture_test_output.ppm").unwrap();

    // Read back the PPM and verify.
    let data = std::fs::read("out/texture_test_output.ppm").unwrap();
    // Skip P6 header (3 lines).
    let mut idx = 0;
    for _ in 0..3 {
        while idx < data.len() && data[idx] != b'\n' { idx += 1; }
        idx += 1;
    }
    let pixels = &data[idx..];

    let get = |x: usize, y: usize| {
        let i = (y * W + x) * 3;
        Color::rgb(pixels[i], pixels[i + 1], pixels[i + 2])
    };

    // Center of screen = center of quad -> light gray checker square
    let center = get(W / 2, H / 2);
    println!("Center ({},{}): ({}, {}, {}) {}", W/2, H/2, center.r, center.g, center.b, if is_light(center) { "LIGHT" } else { "OTHER" });
    assert!(is_light(center), "center should be light gray");

    // Below center -> should alternate to dark (checker pattern)
    let below = get(W / 2, H / 2 + 20);
    println!("Below center: ({}, {}, {}) {}", below.r, below.g, below.b, if is_light(below) { "LIGHT" } else if is_dark(below) { "DARK" } else { "OTHER" });
    assert!(is_dark(below), "below center should be dark gray (checker alternation)");

    // Right further -> should alternate to dark (cross square boundary)
    let right = get(W / 2 + 40, H / 2);
    println!("Right of center: ({}, {}, {}) {}", right.r, right.g, right.b, if is_light(right) { "LIGHT" } else if is_dark(right) { "DARK" } else { "OTHER" });
    assert!(is_dark(right), "right of center should be dark gray (checker alternation)");

    // Diagonal down-right -> should be light (same checker parity as center)
    let diag = get(W / 2 + 20, H / 2 + 20);
    println!("Diagonal: ({}, {}, {}) {}", diag.r, diag.g, diag.b, if is_light(diag) { "LIGHT" } else if is_dark(diag) { "DARK" } else { "OTHER" });
    assert!(is_light(diag), "diagonal should be light gray (same checker parity)");

    // Verify quad bounds: corners of screen should be black (outside quad)
    let tl = get(0, 0);
    println!("Top-left screen corner: ({}, {}, {}) (expect black - outside quad)", tl.r, tl.g, tl.b);
    assert_eq!(tl, Color::BLACK, "screen corner should be black (outside quad)");

    println!("\nTexture test PASSED. Output: out/texture_test_output.ppm");
}
