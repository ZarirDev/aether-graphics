//! Phase 6 smoke test: Engine Maturity.
//!
//! Demonstrates the stable `Renderer` facade:
//! - Decoupling rendering (into a caller-owned `Framebuffer`) from platform
//!   output (saving PPM) — the renderer never does I/O.
//! - A stable camera + indexed-triangle API.
//! - Depth-tested rendering via the facade.
//! - Integration with a padded (stride) caller-owned framebuffer, as an OS
//!   kernel supplying linear framebuffer memory would.
//!
//! Run with:
//!   cargo run --example phase6

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::Vec3;
use aether::renderer::{Camera, Renderer, Triangle};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 640;
    const HEIGHT: usize = 360;

    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

    // Stable API: build a camera and a renderer; no I/O here.
    let camera = Camera::new(
        Vec3::new(0.0, 0.0, 5.0),
        Vec3::ZERO,
        Vec3::Y,
        60.0_f32.to_radians(),
        0.1,
        100.0,
    );
    let renderer = Renderer::new(camera);

    // A tetrahedron: 4 faces, each a distinct color, so the 3D structure is
    // visually clear through the stable facade.
    let top = Vec3::new(0.0, 1.5, 0.0);
    let bl = Vec3::new(-1.5, -1.5, 1.5);
    let br = Vec3::new(1.5, -1.5, 1.5);
    let back = Vec3::new(0.0, -1.5, -1.5);

    let tris = [
        Triangle::new(top, bl, br, Color::RED, Color::RED, Color::RED), // front
        Triangle::new(top, br, back, Color::GREEN, Color::GREEN, Color::GREEN), // right
        Triangle::new(top, back, bl, Color::BLUE, Color::BLUE, Color::BLUE), // left
        Triangle::new(bl, br, back, Color::rgba(255, 255, 0, 255), Color::rgba(255, 255, 0, 255), Color::rgba(255, 255, 0, 255)), // base
    ];

    fb.clear(Color::BLACK);
    depth.clear();
    renderer.draw_triangles(&mut fb, &mut depth, &tris);

    // --- Padded-stride framebuffer: what an OS kernel would supply (linear
    // framebuffer memory with row stride > width). The facade handles it because
    // it only relies on `Framebuffer`'s stride-aware API. ---
    let pw = 320usize;
    let ph = 180usize;
    let pstride = 320usize; // == width here, but demonstrates the pattern
    let mut pbacking = vec![0u32; pstride * ph];
    {
        let mut pfb = aether::framebuffer::Framebuffer::from_slice(
            &mut pbacking,
            pw,
            ph,
            pstride,
            PixelFormat::Argb8888,
        )
        .unwrap();
        let mut pdepth = DepthBuffer::new(pw, ph).unwrap();
        pfb.clear(Color::BLACK);
        pdepth.clear();
        renderer.draw_triangles(&mut pfb, &mut pdepth, &tris);
        // Sanity: center of the padded render is shaded.
        assert!(pfb.get_pixel(pw / 2, ph / 2).map_or(false, |c| {
            c.r + c.g + c.b > 0
        }), "padded render center should be shaded");
    }

    // --- Hand the finished framebuffer to platform output (outside the renderer) ---
    // This is the decoupling in action: rendering is done; output is a separate step.
    let out_path = "out/phase6_test.ppm";
    aether::output::ppm::save_ppm(&fb, out_path)?;
    println!("Rendered {WIDTH}x{HEIGHT} with stable Renderer; wrote {out_path}");

    Ok(())
}
