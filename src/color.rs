//! Pixel formats and RGBA color representation.

/// Memory layout for a 32-bit packed pixel stored in a `u32`.
///
/// Shifts are defined in terms of the logical `u32` value (not raw byte order),
/// matching how software framebuffers and linear OS video memory typically
/// expose 32-bit pixels on little-endian x86-64.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// `0xAARRGGBB` (commonly used by Linux/UEFI/custom OS framebuffers as BGRA bytes in LE).
    Argb8888,
    /// `0xXXRRGGBB` (alpha ignored when unpacking; set to `0x00` when packing).
    Xrgb8888,
    /// `0xRRGGBBAA`.
    Rgba8888,
    /// `0xBBGGRRAA`.
    Bgra8888,
}

/// An 8-bit-per-channel RGBA color in logical (unpacked) order.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const RED: Self = Self::rgb(255, 0, 0);
    pub const GREEN: Self = Self::rgb(0, 255, 0);
    pub const BLUE: Self = Self::rgb(0, 0, 255);
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    /// Creates an opaque color from red, green, and blue channels.
    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Creates a color from red, green, blue, and alpha channels.
    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Creates a color from normalized floating-point channels in `[0.0, 1.0]`.
    #[inline]
    pub fn from_f32(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r: to_u8(r),
            g: to_u8(g),
            b: to_u8(b),
            a: to_u8(a),
        }
    }

    /// Packs this color into a 32-bit word according to `format`.
    #[inline]
    pub const fn pack(self, format: PixelFormat) -> u32 {
        let r = self.r as u32;
        let g = self.g as u32;
        let b = self.b as u32;
        let a = self.a as u32;

        match format {
            PixelFormat::Argb8888 => (a << 24) | (r << 16) | (g << 8) | b,
            PixelFormat::Xrgb8888 => (r << 16) | (g << 8) | b,
            PixelFormat::Rgba8888 => (r << 24) | (g << 16) | (b << 8) | a,
            PixelFormat::Bgra8888 => (b << 24) | (g << 16) | (r << 8) | a,
        }
    }

    /// Unpacks a 32-bit word into a [`Color`] according to `format`.
    #[inline]
    pub const fn unpack(packed: u32, format: PixelFormat) -> Self {
        match format {
            PixelFormat::Argb8888 => Self {
                a: (packed >> 24) as u8,
                r: (packed >> 16) as u8,
                g: (packed >> 8) as u8,
                b: packed as u8,
            },
            PixelFormat::Xrgb8888 => Self {
                a: 255,
                r: (packed >> 16) as u8,
                g: (packed >> 8) as u8,
                b: packed as u8,
            },
            PixelFormat::Rgba8888 => Self {
                r: (packed >> 24) as u8,
                g: (packed >> 16) as u8,
                b: (packed >> 8) as u8,
                a: packed as u8,
            },
            PixelFormat::Bgra8888 => Self {
                b: (packed >> 24) as u8,
                g: (packed >> 16) as u8,
                r: (packed >> 8) as u8,
                a: packed as u8,
            },
        }
    }
}

#[inline]
fn to_u8(v: f32) -> u8 {
    let clamped = v.clamp(0.0, 1.0);
    (clamped * 255.0 + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_unpack_roundtrip_all_formats() {
        let c = Color::rgba(0x12, 0x34, 0x56, 0x78);

        for format in [
            PixelFormat::Argb8888,
            PixelFormat::Rgba8888,
            PixelFormat::Bgra8888,
        ] {
            let packed = c.pack(format);
            assert_eq!(Color::unpack(packed, format), c);
        }

        let xrgb = c.pack(PixelFormat::Xrgb8888);
        assert_eq!(
            Color::unpack(xrgb, PixelFormat::Xrgb8888),
            Color::rgb(0x12, 0x34, 0x56)
        );
    }

    #[test]
    fn from_f32_clamps_bounds() {
        assert_eq!(Color::from_f32(-0.5, 0.5, 1.5, 1.0), Color::rgb(0, 128, 255));
    }
}
