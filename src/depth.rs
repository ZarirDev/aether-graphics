//! Depth buffer (Z-buffer) for visibility determination.
//!
//! Depth values are stored in normalized device coordinates (NDC), where
//! `-1.0` is the near plane and `+1.0` is the far plane. The buffer is
//! cleared to `+1.0` (farthest) and a fragment passes the depth test when
//! its depth is strictly less than the stored value (closer to the camera).

use crate::framebuffer::BufferError;

use alloc::vec;
use alloc::vec::Vec;

/// A heap-allocated depth buffer owning its memory.
///
/// Available when the `alloc` (or `std`) feature is enabled.
#[cfg(feature = "alloc")]
#[derive(Debug, Clone)]
pub struct DepthBuffer {
    depth: Vec<f32>,
    width: usize,
    height: usize,
    stride: usize,
}

#[cfg(feature = "alloc")]
impl DepthBuffer {
    /// Allocates a depth buffer initialized to `+1.0` (the far plane).
    pub fn new(width: usize, height: usize) -> Result<Self, BufferError> {
        if width == 0 || height == 0 {
            return Err(BufferError::ZeroDimension);
        }
        let len = width.checked_mul(height).ok_or(BufferError::SizeOverflow)?;

        Ok(Self {
            depth: vec![1.0; len],
            width,
            height,
            stride: width,
        })
    }

    /// Allocates a depth buffer with explicit stride (row padding in pixels).
    pub fn with_stride(
        width: usize,
        height: usize,
        stride: usize,
    ) -> Result<Self, BufferError> {
        if width == 0 || height == 0 {
            return Err(BufferError::ZeroDimension);
        }
        if stride < width {
            return Err(BufferError::StrideTooSmall);
        }
        let expected = stride.checked_mul(height).ok_or(BufferError::SizeOverflow)?;

        Ok(Self {
            depth: vec![1.0; expected],
            width,
            height,
            stride,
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
    pub const fn stride(&self) -> usize {
        self.stride
    }

    /// Clears all visible depth values to `+1.0` (farthest), leaving stride padding untouched.
    pub fn clear(&mut self) {
        if self.stride == self.width {
            let len = self.width * self.height;
            self.depth[..len].fill(1.0);
        } else {
            for y in 0..self.height {
                let start = y * self.stride;
                self.depth[start..start + self.width].fill(1.0);
            }
        }
    }

    /// Returns the stored depth value at `(x, y)`, or `None` if out of bounds.
    #[inline]
    pub fn depth(&self, x: usize, y: usize) -> Option<f32> {
        if x < self.width && y < self.height {
            Some(self.depth[y * self.stride + x])
        } else {
            None
        }
    }

    /// Performs a depth test: returns `true` if `value` is closer than or equal
    /// to the stored depth at `(x, y)`. Does not modify the buffer.
    ///
    /// Uses `<=` so that when two coplanar triangles produce the same depth at
    /// a shared edge pixel, the second triangle consistently overwrites the
    /// first. This makes shared-edge rendering deterministic and avoids one
    /// triangle's shadow lookup being arbitrarily discarded.
    #[inline]
    pub fn test(&self, x: usize, y: usize, value: f32) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        value <= self.depth[y * self.stride + x]
    }

    /// Writes `value` to the depth buffer at `(x, y)` if it passes the depth
    /// test (`value <= current`). Returns `true` if the write occurred.
    #[inline]
    pub fn set_depth(&mut self, x: usize, y: usize, value: f32) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let idx = y * self.stride + x;
        if value <= self.depth[idx] {
            self.depth[idx] = value;
            true
        } else {
            false
        }
    }
}
