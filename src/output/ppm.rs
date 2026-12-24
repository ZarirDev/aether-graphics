//! Binary PPM (`P6`) image writer.
//!
//! PPM requires zero external dependencies and is useful for inspecting
//! rendered frames directly from the CPU pipeline during development.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use crate::color::Color;
use crate::framebuffer::Framebuffer;

/// Writes `fb` in binary PPM (`P6`) RGB format to any [`Write`] sink.
pub fn write_ppm<W: Write>(fb: &Framebuffer<'_>, writer: &mut W) -> io::Result<()> {
    let width = fb.width();
    let height = fb.height();
    let format = fb.format();

    write!(writer, "P6\n{width} {height}\n255\n")?;

    let mut row_rgb = Vec::with_capacity(width * 3);
    for y in 0..height {
        row_rgb.clear();
        if let Some(row) = fb.row(y) {
            for &packed in row {
                let c = Color::unpack(packed, format);
                row_rgb.push(c.r);
                row_rgb.push(c.g);
                row_rgb.push(c.b);
            }
            writer.write_all(&row_rgb)?;
        }
    }

    Ok(())
}

/// Saves `fb` as a binary PPM (`P6`) file at `path`, creating parent directories if needed.
pub fn save_ppm(fb: &Framebuffer<'_>, path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let file = File::create(path)?;
    let mut writer = BufWriter::new(file);
    write_ppm(fb, &mut writer)?;
    writer.flush()
}
