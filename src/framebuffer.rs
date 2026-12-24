//! Framebuffer and image-buffer management.
//!
//! [`Framebuffer`] borrows a caller-supplied `&mut [u32]` slice so Aether can
//! render directly into externally owned memory (for example, a display buffer
//! provided by a host application or a custom OS kernel) with zero allocations.
//!
//! When the `alloc` feature is enabled, [`OwnedFramebuffer`] provides a
//! convenient heap-allocated backing buffer for development and testing.

use core::fmt;

#[cfg(feature = "alloc")]
use alloc::{vec, vec::Vec};

use crate::color::{Color, PixelFormat};

/// Errors returned when constructing or validating a [`Framebuffer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferError {
    /// Width or height was zero.
    ZeroDimension,
    /// `stride` (in pixels) is smaller than `width`.
    StrideTooSmall,
    /// `stride * height` overflowed `usize`.
    SizeOverflow,
    /// The supplied pixel slice is shorter than `stride * height`.
    BufferTooSmall { expected: usize, actual: usize },
}

impl fmt::Display for BufferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroDimension => write!(f, "framebuffer width and height must be non-zero"),
            Self::StrideTooSmall => write!(f, "framebuffer stride must be >= width"),
            Self::SizeOverflow => write!(f, "framebuffer size overflowed usize"),
            Self::BufferTooSmall { expected, actual } => {
                write!(
                    f,
                    "framebuffer slice too small: expected at least {expected} pixels, got {actual}"
                )
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for BufferError {}

/// A borrowed 2D pixel buffer with explicit stride and pixel format.
///
/// Pixels are stored row-major from top-left `(0, 0)` to bottom-right
/// `(width - 1, height - 1)`. Each scanline is separated by `stride` pixels,
/// allowing padded rows commonly encountered in hardware framebuffers.
#[derive(Debug)]
pub struct Framebuffer<'a> {
    pixels: &'a mut [u32],
    width: usize,
    height: usize,
    stride: usize,
    format: PixelFormat,
}

impl<'a> Framebuffer<'a> {
    /// Wraps an existing pixel slice as a framebuffer.
    pub fn from_slice(
        pixels: &'a mut [u32],
        width: usize,
        height: usize,
        stride: usize,
        format: PixelFormat,
    ) -> Result<Self, BufferError> {
        if width == 0 || height == 0 {
            return Err(BufferError::ZeroDimension);
        }
        if stride < width {
            return Err(BufferError::StrideTooSmall);
        }
        let expected = stride.checked_mul(height).ok_or(BufferError::SizeOverflow)?;
        if pixels.len() < expected {
            return Err(BufferError::BufferTooSmall {
                expected,
                actual: pixels.len(),
            });
        }

        Ok(Self {
            pixels,
            width,
            height,
            stride,
            format,
        })
    }

    #[inline]
    pub const fn width(&self) -> usize {
        self.width
    }

    #[inline]
    pub const fn height(&self) -> usize {
        self.height
    }

    /// Distance between consecutive rows in pixels.
    #[inline]
    pub const fn stride(&self) -> usize {
        self.stride
    }

    #[inline]
    pub const fn format(&self) -> PixelFormat {
        self.format
    }

    /// Returns the entire underlying pixel slice, including any row padding.
    #[inline]
    pub fn pixels(&self) -> &[u32] {
        self.pixels
    }

    /// Returns the entire underlying pixel slice mutably, including any row padding.
    #[inline]
    pub fn pixels_mut(&mut self) -> &mut [u32] {
        self.pixels
    }

    /// Returns the visible pixels of scanline `y`, or `None` if `y >= height`.
    #[inline]
    pub fn row(&self, y: usize) -> Option<&[u32]> {
        if y >= self.height {
            return None;
        }
        let start = y * self.stride;
        Some(&self.pixels[start..start + self.width])
    }

    /// Returns the visible pixels of scanline `y` mutably, or `None` if `y >= height`.
    #[inline]
    pub fn row_mut(&mut self, y: usize) -> Option<&mut [u32]> {
        if y >= self.height {
            return None;
        }
        let start = y * self.stride;
        Some(&mut self.pixels[start..start + self.width])
    }

    /// Clears all visible pixels to `color`, leaving any stride padding untouched.
    pub fn clear(&mut self, color: Color) {
        let packed = color.pack(self.format);
        if self.stride == self.width {
            let len = self.width * self.height;
            self.pixels[..len].fill(packed);
        } else {
            for y in 0..self.height {
                let start = y * self.stride;
                self.pixels[start..start + self.width].fill(packed);
            }
        }
    }

    /// Writes a single pixel if `(x, y)` is inside the framebuffer bounds.
    #[inline]
    pub fn set_pixel(&mut self, x: usize, y: usize, color: Color) {
        if x < self.width && y < self.height {
            let packed = color.pack(self.format);
            self.pixels[y * self.stride + x] = packed;
        }
    }

    /// Writes a pre-packed pixel value if `(x, y)` is inside the framebuffer bounds.
    #[inline]
    pub fn set_pixel_packed(&mut self, x: usize, y: usize, packed: u32) {
        if x < self.width && y < self.height {
            self.pixels[y * self.stride + x] = packed;
        }
    }

    /// Reads a single pixel if `(x, y)` is inside the framebuffer bounds.
    #[inline]
    pub fn get_pixel(&self, x: usize, y: usize) -> Option<Color> {
        if x < self.width && y < self.height {
            let packed = self.pixels[y * self.stride + x];
            Some(Color::unpack(packed, self.format))
        } else {
            None
        }
    }

    /// Fills an axis-aligned rectangle clipped to the framebuffer bounds.
    pub fn fill_rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: Color) {
        if x >= self.width || y >= self.height || w == 0 || h == 0 {
            return;
        }
        let x_end = x.saturating_add(w).min(self.width);
        let y_end = y.saturating_add(h).min(self.height);
        let packed = color.pack(self.format);

        for row_y in y..y_end {
            let start = row_y * self.stride;
            self.pixels[start + x..start + x_end].fill(packed);
        }
    }
}

/// A heap-allocated pixel buffer owning its memory.
///
/// Available when the `alloc` (or `std`) feature is enabled.
#[cfg(feature = "alloc")]
#[derive(Debug, Clone)]
pub struct OwnedFramebuffer {
    pixels: Vec<u32>,
    width: usize,
    height: usize,
    format: PixelFormat,
}

#[cfg(feature = "alloc")]
impl OwnedFramebuffer {
    /// Allocates a tightly packed framebuffer initialized to opaque black.
    pub fn new(width: usize, height: usize, format: PixelFormat) -> Result<Self, BufferError> {
        if width == 0 || height == 0 {
            return Err(BufferError::ZeroDimension);
        }
        let len = width.checked_mul(height).ok_or(BufferError::SizeOverflow)?;
        let clear_pixel = Color::BLACK.pack(format);

        Ok(Self {
            pixels: vec![clear_pixel; len],
            width,
            height,
            format,
        })
    }

    #[inline]
    pub const fn width(&self) -> usize {
        self.width
    }

    #[inline]
    pub const fn height(&self) -> usize {
        self.height
    }

    #[inline]
    pub const fn format(&self) -> PixelFormat {
        self.format
    }

    /// Borrows this buffer as a mutable [`Framebuffer`] view.
    #[inline]
    pub fn as_framebuffer_mut(&mut self) -> Framebuffer<'_> {
        Framebuffer {
            pixels: &mut self.pixels,
            width: self.width,
            height: self.height,
            stride: self.width,
            format: self.format,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stride_padding_is_preserved_on_clear() {
        let width = 4;
        let height = 2;
        let stride = 6;
        let mut backing = [0xDEAD_BEEFu32; 12];

        let mut fb =
            Framebuffer::from_slice(&mut backing, width, height, stride, PixelFormat::Argb8888)
                .unwrap();

        fb.clear(Color::RED);

        assert_eq!(fb.get_pixel(0, 0), Some(Color::RED));
        assert_eq!(fb.get_pixel(3, 1), Some(Color::RED));
        assert_eq!(fb.get_pixel(4, 0), None);
        // Padding pixels remain untouched.
        assert_eq!(backing[4], 0xDEAD_BEEF);
        assert_eq!(backing[5], 0xDEAD_BEEF);
        assert_eq!(backing[10], 0xDEAD_BEEF);
        assert_eq!(backing[11], 0xDEAD_BEEF);
    }

    #[test]
    fn fill_rect_clips_to_bounds() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Rgba8888).unwrap();

        fb.clear(Color::BLACK);
        fb.fill_rect(2, 2, 10, 10, Color::GREEN);

        assert_eq!(fb.get_pixel(1, 1), Some(Color::BLACK));
        assert_eq!(fb.get_pixel(2, 2), Some(Color::GREEN));
        assert_eq!(fb.get_pixel(3, 3), Some(Color::GREEN));
    }

    #[test]
    fn rejects_invalid_dimensions() {
        let mut backing = [0u32; 8];
        assert_eq!(
            Framebuffer::from_slice(&mut backing, 0, 2, 2, PixelFormat::Argb8888).unwrap_err(),
            BufferError::ZeroDimension
        );
        assert_eq!(
            Framebuffer::from_slice(&mut backing, 4, 2, 3, PixelFormat::Argb8888).unwrap_err(),
            BufferError::StrideTooSmall
        );
        assert_eq!(
            Framebuffer::from_slice(&mut backing, 4, 3, 4, PixelFormat::Argb8888).unwrap_err(),
            BufferError::BufferTooSmall {
                expected: 12,
                actual: 8,
            }
        );
    }
}
