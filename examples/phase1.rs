//! Phase 1 smoke test: renders a CPU gradient and clipped rectangles to a PPM file.
//!
//! Run with:
//!   cargo run --example hello_gradient

use aether::output::ppm::save_ppm;
use aether::{Color, OwnedFramebuffer, PixelFormat};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 640;
    const HEIGHT: usize = 360;

    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();

    // Fill a smooth RGB gradient across the framebuffer, writing row-by-row for cache locality.
    let inv_w = 1.0 / (WIDTH - 1) as f32;
    let inv_h = 1.0 / (HEIGHT - 1) as f32;
    let format = fb.format();

    for y in 0..HEIGHT {
        let v = y as f32 * inv_h;
        let row = fb.row_mut(y).expect("y is in bounds");
        for (x, pixel) in row.iter_mut().enumerate() {
            let u = x as f32 * inv_w;
            *pixel = Color::from_f32(u, v, 0.35 + 0.5 * (1.0 - u), 1.0).pack(format);
        }
    }

    // Draw a crisp centered rectangle and corner markers using clipped fill_rect.
    fb.fill_rect(220, 120, 200, 120, Color::rgba(20, 24, 34, 255));
    fb.fill_rect(236, 136, 168, 88, Color::rgba(240, 244, 250, 255));

    let out_path = "out/phase1_test.ppm";
    save_ppm(&fb, out_path)?;
    println!("Wrote {WIDTH}x{HEIGHT} frame to {out_path}");

    Ok(())
}
