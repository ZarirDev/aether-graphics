//! 3x3 column-major transformation matrix for 2D affine transforms.

use core::ops::Mul;

use crate::math::Vec2;

/// A 3x3 matrix stored in column-major order (`cols[col][row]`).
///
/// Column-major storage aligns naturally with column-vector multiplication
/// (`M * v`) and is consistent with [`Mat4`](crate::math::Mat4).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat3 {
    pub cols: [[f32; 3]; 3],
}

impl Default for Mat3 {
    #[inline]
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat3 {
    pub const IDENTITY: Self = Self {
        cols: [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
    };

    #[inline]
    pub const fn from_cols(c0: [f32; 3], c1: [f32; 3], c2: [f32; 3]) -> Self {
        Self {
            cols: [c0, c1, c2],
        }
    }

    /// Builds a 2D translation matrix.
    #[inline]
    pub const fn translation(t: Vec2) -> Self {
        Self::from_cols(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [t.x, t.y, 1.0],
        )
    }

    /// Builds a 2D scale matrix.
    #[inline]
    pub const fn scale(s: Vec2) -> Self {
        Self::from_cols(
            [s.x, 0.0, 0.0],
            [0.0, s.y, 0.0],
            [0.0, 0.0, 1.0],
        )
    }

    /// Builds a 2D rotation matrix (radians).
    ///
    /// Requires the `std` feature for `sin`/`cos`.
    #[cfg(feature = "std")]
    #[inline]
    pub fn rotation(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self::from_cols(
            [c, s, 0.0],
            [-s, c, 0.0],
            [0.0, 0.0, 1.0],
        )
    }

    /// Transforms a 2D point (`self * p`), including translation.
    #[inline]
    pub fn transform_point(self, p: Vec2) -> Vec2 {
        let c = self.cols;
        Vec2::new(
            c[0][0] * p.x + c[1][0] * p.y + c[2][0],
            c[0][1] * p.x + c[1][1] * p.y + c[2][1],
        )
    }

    /// Transforms a 2D direction vector, ignoring translation.
    #[inline]
    pub fn transform_vector(self, v: Vec2) -> Vec2 {
        let c = self.cols;
        Vec2::new(
            c[0][0] * v.x + c[1][0] * v.y,
            c[0][1] * v.x + c[1][1] * v.y,
        )
    }
}

impl Mul for Mat3 {
    type Output = Self;

    #[inline]
    fn mul(self, rhs: Self) -> Self {
        let mut out = [[0.0f32; 3]; 3];
        for col in 0..3 {
            out[col][0] = self.cols[0][0] * rhs.cols[col][0]
                + self.cols[1][0] * rhs.cols[col][1]
                + self.cols[2][0] * rhs.cols[col][2];
            out[col][1] = self.cols[0][1] * rhs.cols[col][0]
                + self.cols[1][1] * rhs.cols[col][1]
                + self.cols[2][1] * rhs.cols[col][2];
            out[col][2] = self.cols[0][2] * rhs.cols[col][0]
                + self.cols[1][2] * rhs.cols[col][1]
                + self.cols[2][2] * rhs.cols[col][2];
        }
        Self { cols: out }
    }
}

impl Mul<Vec2> for Mat3 {
    type Output = Vec2;

    #[inline]
    fn mul(self, rhs: Vec2) -> Vec2 {
        self.transform_point(rhs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_leaves_point_unchanged() {
        let p = Vec2::new(3.0, 4.0);
        assert_eq!(Mat3::IDENTITY * p, p);
    }

    #[test]
    fn translation_moves_point() {
        let t = Mat3::translation(Vec2::new(10.0, 20.0));
        assert_eq!(t.transform_point(Vec2::new(1.0, 2.0)), Vec2::new(11.0, 22.0));
        // Directions ignore translation.
        assert_eq!(t.transform_vector(Vec2::new(1.0, 2.0)), Vec2::new(1.0, 2.0));
    }

    #[test]
    fn scale_scales_point() {
        let s = Mat3::scale(Vec2::new(2.0, 3.0));
        assert_eq!(s.transform_point(Vec2::new(3.0, 4.0)), Vec2::new(6.0, 12.0));
    }

    #[cfg(feature = "std")]
    #[test]
    fn rotation_composes_with_translation() {
        let t = Mat3::translation(Vec2::new(5.0, 5.0));
        let r = Mat3::rotation(0.0);
        let m = t * r;
        assert_eq!(m.transform_point(Vec2::new(1.0, 1.0)), Vec2::new(6.0, 6.0));
    }
}
