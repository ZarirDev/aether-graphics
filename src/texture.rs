//! Texture mapping and filtering for Phase 4 (Advanced Rendering).
//!
//! Provides a simple 2D RGBA texture stored as a flat `Vec<u8>` of packed
//! `Color` values, with bilinear and nearest-neighbor sampling. Bilinear
//! filtering smooths textures at low resolution (texture filtering).

use crate::color::Color;

use alloc::vec;
use alloc::vec::Vec;

/// A 2D texture of RGBA pixels stored as a flat row-major array.
///
/// Dimensions `width x height`, each pixel a [`Color`]. Sampling uses UV
/// coordinates in `[0, 1]` with wrapping (repeat) and either nearest or
/// bilinear filtering.
#[derive(Debug, Clone)]
pub struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<Color>,
    /// Whether to use bilinear (true) or nearest (false) filtering.
    bilinear: bool,
}

impl Texture {
    /// Creates a texture from a flat `Vec<Color>` and dimensions.
    pub fn new(width: usize, height: usize, pixels: Vec<Color>) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        if pixels.len() != width * height {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels,
            bilinear: true,
        })
    }

    /// Creates a solid-color texture.
    pub fn solid(width: usize, height: usize, color: Color) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let pixels = vec![color; width * height];
        Some(Self {
            width,
            height,
            pixels,
            bilinear: true,
        })
    }

    /// Creates a vertical (or horizontal) gradient texture — a quick way to
    /// demonstrate bilinear filtering visually.
    pub fn gradient(width: usize, height: usize, a: Color, b: Color) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            let t = if height > 1 { y as f32 / (height - 1) as f32 } else { 0.0 };
            let c = a.lerp_color(b, t);
            for _ in 0..width {
                pixels.push(c);
            }
        }
        Some(Self {
            width,
            height,
            pixels,
            bilinear: true,
        })
    }

    /// Enables or disables bilinear filtering.
    pub fn set_bilinear(&mut self, on: bool) {
        self.bilinear = on;
    }

    /// Returns whether bilinear filtering is enabled.
    pub fn is_bilinear(&self) -> bool {
        self.bilinear
    }

    #[inline]
    pub const fn width(&self) -> usize {
        self.width
    }

    #[inline]
    pub const fn height(&self) -> usize {
        self.height
    }

    /// Samples the texture at `(u, v)` in `[0, 1]`, wrapping (repeat) out-of-range
    /// coordinates and filtering according to the current mode.
    pub fn sample(&self, u: f32, v: f32) -> Color {
        let w = self.width as f32;
        let h = self.height as f32;

        if self.bilinear {
            // Map [0, 1] -> [0, width-1], wrap pixel indices for repeat.
            let fx = u * (w - 1.0);
            let fy = v * (h - 1.0);
            let x0 = floor_no_std(fx) as isize;
            let y0 = floor_no_std(fy) as isize;
            let tx = fx - x0 as f32;
            let ty = fy - y0 as f32;

            // Wrap pixel indices with Euclidean modulo for correct repeat behavior.
            let x0i = x0.rem_euclid(self.width as isize) as usize;
            let y0i = y0.rem_euclid(self.height as isize) as usize;
            let x1i = (x0 + 1).rem_euclid(self.width as isize) as usize;
            let y1i = (y0 + 1).rem_euclid(self.height as isize) as usize;

            let c00 = self.pixels[y0i * self.width + x0i];
            let c10 = self.pixels[y0i * self.width + x1i];
            let c01 = self.pixels[y1i * self.width + x0i];
            let c11 = self.pixels[y1i * self.width + x1i];

            // Bilinear interpolation per channel.
            let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
            let r = lerp(lerp(c00.r as f32, c10.r as f32, tx), lerp(c01.r as f32, c11.r as f32, tx), ty);
            let g = lerp(lerp(c00.g as f32, c10.g as f32, tx), lerp(c01.g as f32, c11.g as f32, tx), ty);
            let b = lerp(lerp(c00.b as f32, c10.b as f32, tx), lerp(c01.b as f32, c11.b as f32, tx), ty);
            let a = lerp(lerp(c00.a as f32, c10.a as f32, tx), lerp(c01.a as f32, c11.a as f32, tx), ty);

            Color::rgba(r as u8, g as u8, b as u8, a as u8)
        } else {
            // Nearest: map [0, 1] -> [0, width-1], truncate to pixel index, wrap.
            let x0 = floor_no_std(u * (w - 1.0)) as isize;
            let y0 = floor_no_std(v * (h - 1.0)) as isize;
            let xi = x0.rem_euclid(self.width as isize) as usize;
            let yi = y0.rem_euclid(self.height as isize) as usize;
            self.pixels[yi * self.width + xi]
        }
    }
}

/// Floor of an f32, `no_std`-safe (truncation plus correction for negatives).
#[inline]
fn floor_no_std(x: f32) -> f32 {
    let truncated = x as i32 as f32;
    if x < truncated {
        truncated - 1.0
    } else {
        truncated
    }
}

impl Color {
    /// Linear interpolation between two colors, per channel.
    pub fn lerp_color(self, other: Color, t: f32) -> Color {
        let l = |a: u8, b: u8| a as f32 + (b as f32 - a as f32) * t;
        Color::rgba(
            l(self.r, other.r) as u8,
            l(self.g, other.g) as u8,
            l(self.b, other.b) as u8,
            l(self.a, other.a) as u8,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_texture_returns_that_color() {
        let t = Texture::solid(4, 4, Color::RED).unwrap();
        assert_eq!(t.sample(0.0, 0.0), Color::RED);
        assert_eq!(t.sample(0.5, 0.5), Color::RED);
        assert_eq!(t.sample(0.999, 0.999), Color::RED);
    }

    #[test]
    fn nearest_vs_bilinear_gradient() {
        // 4-wide horizontal gradient from black to white.
        let mut pixels = Vec::new();
        for x in 0..4 {
            let v = (x as f32 / 3.0).clamp(0.0, 1.0);
            pixels.push(Color::from_f32(v, 0.0, 0.0, 1.0));
        }
        let mut t = Texture::new(4, 1, pixels).unwrap();

        // Nearest at uv=0.5 -> pixel 1 (gray ~ 0.333).
        t.set_bilinear(false);
        let nearest = t.sample(0.5, 0.0);
        // Bilinear at uv=0.5 between pixel 1 and pixel 2 gives ~0.5.
        t.set_bilinear(true);
        let bilinear = t.sample(0.5, 0.0);

        assert_ne!(nearest.r, bilinear.r, "bilinear should differ from nearest");
        assert!(bilinear.r > nearest.r, "bilinear should average toward middle");
    }

    #[test]
    fn uvs_out_of_range_wrap() {
        let t = Texture::solid(4, 4, Color::BLUE).unwrap();
        assert_eq!(t.sample(-0.5, 0.5), Color::BLUE);
        assert_eq!(t.sample(1.5, 0.5), Color::BLUE);
        assert_eq!(t.sample(0.5, 1.5), Color::BLUE);
    }

    #[test]
    fn gradient_texture_creates_values() {
        // Vertical gradient (v varies along y): bottom black, top white.
        let t = Texture::gradient(8, 8, Color::BLACK, Color::WHITE).unwrap();
        let bottom = t.sample(0.5, 0.0);
        let top = t.sample(0.5, 1.0);
        assert_eq!(bottom.r, 0, "bottom should be black");
        assert_eq!(top.r, 255, "top should be white");
        // Middle is mid-gray.
        let mid = t.sample(0.5, 0.5);
        assert_eq!(mid.r, 127);
    }

    #[test]
    fn solid_rejects_zero_dimensions() {
        assert!(Texture::solid(0, 4, Color::RED).is_none());
        assert!(Texture::solid(4, 0, Color::RED).is_none());
    }

    #[test]
    fn new_rejects_mismatched_length() {
        let pixels = vec![Color::RED; 3];
        assert!(Texture::new(4, 1, pixels).is_none());
    }
}

