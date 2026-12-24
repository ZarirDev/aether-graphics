use aether::output::ppm::save_ppm;
use aether::{Color, OwnedFramebuffer, PixelFormat};

fn main() -> Result<(), Box<dyn std::error::Error>> {
	let mut owned = OwnedFramebuffer::new(1920, 1080, PixelFormat::Argb8888)?;
	let mut fb = owned.as_framebuffer_mut();

	fb.clear(Color::BLACK);
	fb.fill_rect(100, 80, 200, 120, Color::RED);
	save_ppm(&fb, "out/frame.ppm")?;
	Ok(())
}