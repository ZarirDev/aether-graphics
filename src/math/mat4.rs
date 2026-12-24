//! 4x4 column-major transformation matrix.

use core::ops::Mul;

use crate::math::{Vec3, Vec4};

/// A 4x4 matrix stored in column-major order (`cols[col][row]`).
///
/// Column-major storage aligns naturally with column-vector multiplication
/// (`M * v`) and contiguous SIMD column operations.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4 {
    pub cols: [[f32; 4]; 4],
}

impl Default for Mat4 {
    #[inline]
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat4 {
    pub const IDENTITY: Self = Self {
        cols: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    #[inline]
    pub const fn from_cols(c0: [f32; 4], c1: [f32; 4], c2: [f32; 4], c3: [f32; 4]) -> Self {
        Self {
            cols: [c0, c1, c2, c3],
        }
    }

    #[inline]
    pub const fn translation(t: Vec3) -> Self {
        Self::from_cols(
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [t.x, t.y, t.z, 1.0],
        )
    }

    #[inline]
    pub const fn scale(s: Vec3) -> Self {
        Self::from_cols(
            [s.x, 0.0, 0.0, 0.0],
            [0.0, s.y, 0.0, 0.0],
            [0.0, 0.0, s.z, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        )
    }

    #[cfg(feature = "std")]
    #[inline]
    pub fn rotation_x(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self::from_cols(
            [1.0, 0.0, 0.0, 0.0],
            [0.0, c, s, 0.0],
            [0.0, -s, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        )
    }

    #[cfg(feature = "std")]
    #[inline]
    pub fn rotation_y(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self::from_cols(
            [c, 0.0, -s, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [s, 0.0, c, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        )
    }

    #[cfg(feature = "std")]
    #[inline]
    pub fn rotation_z(radians: f32) -> Self {
        let (s, c) = radians.sin_cos();
        Self::from_cols(
            [c, s, 0.0, 0.0],
            [-s, c, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        )
    }

    /// Transforms a 4D vector (`self * v`).
    #[inline]
    pub fn mul_vec4(self, v: Vec4) -> Vec4 {
        let c = self.cols;
        Vec4::new(
            c[0][0] * v.x + c[1][0] * v.y + c[2][0] * v.z + c[3][0] * v.w,
            c[0][1] * v.x + c[1][1] * v.y + c[2][1] * v.z + c[3][1] * v.w,
            c[0][2] * v.x + c[1][2] * v.y + c[2][2] * v.z + c[3][2] * v.w,
            c[0][3] * v.x + c[1][3] * v.y + c[2][3] * v.z + c[3][3] * v.w,
        )
    }

    /// Transforms a 3D point (`w = 1.0`) and returns the resulting 3D point.
    #[inline]
    pub fn transform_point(self, p: Vec3) -> Vec3 {
        self.mul_vec4(Vec4::from_point(p)).perspective_divide()
    }

    /// Transforms a 3D direction vector (`w = 0.0`), ignoring translation.
    #[inline]
    pub fn transform_vector(self, v: Vec3) -> Vec3 {
        self.mul_vec4(Vec4::from_vector(v)).truncate()
    }

    /// Builds a right-handed look-at view matrix.
    ///
    /// `eye` is the camera position, `center` is the point the camera looks at,
    /// and `up` is the world-up direction. The resulting matrix transforms world
    /// space into camera space (camera looks down the negative Z axis).
    #[cfg(feature = "std")]
    #[inline]
    pub fn look_at(eye: Vec3, center: Vec3, up: Vec3) -> Self {
        let f = (center - eye).normalize_or_zero();
        let s = f.cross(up).normalize_or_zero();
        let u = s.cross(f);

        Self::from_cols(
            [s.x, u.x, -f.x, 0.0],
            [s.y, u.y, -f.y, 0.0],
            [s.z, u.z, -f.z, 0.0],
            [-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
        )
    }

    /// Builds a right-handed perspective projection matrix.
    ///
    /// `fovy_radians` is the vertical field of view, `aspect` is width/height,
    /// and `near`/`far` are the clip plane distances.
    #[cfg(feature = "std")]
    #[inline]
    pub fn perspective(fovy_radians: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fovy_radians / 2.0).tan();
        let nf = 1.0 / (near - far);
        Self::from_cols(
            [f / aspect, 0.0, 0.0, 0.0],
            [0.0, f, 0.0, 0.0],
            [0.0, 0.0, (far + near) * nf, -1.0],
            [0.0, 0.0, far * near * nf * 2.0, 0.0],
        )
    }

    /// Builds a right-handed orthographic projection matrix.
    ///
    /// `left`, `right`, `bottom`, `top` define the viewing box, and `near`/`far`
    /// are the clip plane distances. No transcendental functions are used, so
    /// this is `#![no_std]`-compatible.
    #[inline]
    pub fn orthographic(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Self {
        let rl = 1.0 / (right - left);
        let tb = 1.0 / (top - bottom);
        let fn_ = 1.0 / (far - near);
        Self::from_cols(
            [2.0 * rl, 0.0, 0.0, 0.0],
            [0.0, 2.0 * tb, 0.0, 0.0],
            [0.0, 0.0, -2.0 * fn_, 0.0],
            [
                -(right + left) * rl,
                -(top + bottom) * tb,
                -(far + near) * fn_,
                1.0,
            ],
        )
    }
}

impl Mul for Mat4 {
    type Output = Self;

    #[inline]
    fn mul(self, rhs: Self) -> Self {
        let mut out = [[0.0f32; 4]; 4];
        for col in 0..4 {
            let v = Vec4::new(
                rhs.cols[col][0],
                rhs.cols[col][1],
                rhs.cols[col][2],
                rhs.cols[col][3],
            );
            let r = self.mul_vec4(v);
            out[col] = [r.x, r.y, r.z, r.w];
        }
        Self { cols: out }
    }
}

impl Mul<Vec4> for Mat4 {
    type Output = Vec4;

    #[inline]
    fn mul(self, rhs: Vec4) -> Vec4 {
        self.mul_vec4(rhs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_leaves_vector_unchanged() {
        let v = Vec4::new(1.0, 2.0, 3.0, 1.0);
        assert_eq!(Mat4::IDENTITY * v, v);
    }

    #[test]
    fn translation_and_scale_compose() {
        let t = Mat4::translation(Vec3::new(10.0, 20.0, 30.0));
        let s = Mat4::scale(Vec3::new(2.0, 3.0, 4.0));
        let m = t * s;
        assert_eq!(
            m.transform_point(Vec3::new(1.0, 1.0, 1.0)),
            Vec3::new(12.0, 23.0, 34.0)
        );
        // Directions ignore translation.
        assert_eq!(
            m.transform_vector(Vec3::new(1.0, 1.0, 1.0)),
            Vec3::new(2.0, 3.0, 4.0)
        );
    }
}
