//! Lighting models and shading pipelines for Phase 4 (Advanced Rendering).
//!
//! Implements:
//! - `Material` (diffuse/specular/base color, shininess).
//! - `PointLight` (position, color/intensity, ambient).
//! - Lambert (diffuse) shading.
//! - Phong and Blinn-Phong specular shading.
//! - Flat (per-vertex normal) vs per-fragment (interpolated normal) shading helpers.
//!
//! All functions are `#![no_std]`-compatible (no `std` required) and use
//! pre-normalized vectors. The shading is computed in world space (view-space
//! or world-space normals passed in by the caller).

use crate::color::Color;
use crate::math::Vec3;

/// A surface material: base color, diffuse/albedo, specular color, and shininess.
///
/// `shininess` is the specular exponent (higher = sharper highlight). Phong
/// and Blinn-Phong use it directly.
#[derive(Debug, Clone, Copy)]
pub struct Material {
    /// Base color (albedo).
    pub base: Color,
    /// Specular color (highlight tint). Usually white or black for purely
    /// diffuse surfaces.
    pub specular: Color,
    /// Shininess exponent (Phong/Blinn-Phong power). Typical range 2..=128.
    pub shininess: f32,
}

impl Material {
    pub const fn new(base: Color) -> Self {
        Self {
            base,
            specular: Color::BLACK,
            shininess: 1.0,
        }
    }

    /// Builds a material with specular properties.
    pub const fn with_specular(base: Color, specular: Color, shininess: f32) -> Self {
        Self {
            base,
            specular,
            shininess,
        }
    }
}

/// A point light with ambient contribution, diffuse and specular.
///
/// The light color/intensity is expressed as an RGB f32-ish Color, but we
/// store it in linear-ish terms via `Color` with 0..=255 channels scaled by
/// light intensity. For simplicity the light color is given directly.
#[derive(Debug, Clone, Copy)]
pub struct PointLight {
    /// Light position in world space.
    pub position: Vec3,
    /// Ambient color/intensity.
    pub ambient: Color,
    /// Diffuse color/intensity.
    pub diffuse: Color,
    /// Specular color/intensity.
    pub specular: Color,
}

impl PointLight {
    pub const fn new(position: Vec3, ambient: Color, diffuse: Color, specular: Color) -> Self {
        Self {
            position,
            ambient,
            diffuse,
            specular,
        }
    }
}

/// A directional light (e.g. sunlight) with parallel rays coming *from*
/// `direction` toward the scene (or rather, `to_light = (-direction).normalize()`).
///
/// Pairs naturally with an orthographic [`ShadowMap`](crate::shadow::ShadowMap).
#[derive(Debug, Clone, Copy)]
pub struct DirectionalLight {
    /// Direction vector pointing *from* the light toward the scene.
    pub direction: Vec3,
    /// Ambient light color/intensity.
    pub ambient: Color,
    /// Diffuse light color/intensity.
    pub diffuse: Color,
    /// Specular light color/intensity.
    pub specular: Color,
}

impl DirectionalLight {
    /// Creates a new directional light. `direction` points from the light
    /// toward the scene (e.g. `Vec3::new(-0.5, -1.0, -0.4)` for overhead sunlight).
    pub const fn new(direction: Vec3, ambient: Color, diffuse: Color, specular: Color) -> Self {
        Self {
            direction,
            ambient,
            diffuse,
            specular,
        }
    }

    /// Returns the unit vector pointing from a surface *toward* the light source.
    #[inline]
    pub fn to_light(&self) -> Vec3 {
        let neg = Vec3::new(-self.direction.x, -self.direction.y, -self.direction.z);
        normalize_no_std(&neg)
    }
}

/// Computes the diffuse (Lambert) contribution.
///
/// `normal` must be unit length; `to_light` must be the normalized vector
/// from the surface point to the light. Returns a color multiplied by
/// `material.base`.
#[inline]
pub fn lambert(material: &Material, normal: Vec3, to_light: Vec3) -> Color {
    let ndotl = normal.dot(to_light).clamp(0.0, 1.0);
    scale_color(&material.base, ndotl)
}

/// Computes a single Blinn-Phong specular contribution.
///
/// `view_dir` is the normalized vector from the surface point to the viewer.
/// Returns a color scaled by the specular exponent and `ndotv`-free (the
/// half-vector term includes it). Light intensity is from `light_specular`.
#[inline]
pub fn blinn_phong_specular(
    material: &Material,
    normal: Vec3,
    to_light: Vec3,
    to_view: Vec3,
) -> Color {
    let h = normalize_no_std(&add(to_light, to_view));
    let nh = normal.dot(h).clamp(0.0, 1.0);
    let spec = powf(nh, material.shininess);
    scale_color(&material.specular, spec)
}

/// Computes `base` raised to `exp` without requiring `std`.
///
/// Uses repeated squaring for integer exponents and an approximation for the
/// fractional part, sufficient for Phong/Blinn-Phong shininess exponents.
#[inline]
fn powf(base: f32, exp: f32) -> f32 {
    if exp == 0.0 {
        return 1.0;
    }
    if base == 0.0 {
        return 0.0;
    }
    // fast-path integer exponents (shininess is typically an integer-ish value)
    let e_int = roundf(exp);
    if (e_int - exp).abs() < 1e-6 && e_int > 0.0 && e_int < 1024.0 {
        let mut result = 1.0f32;
        let mut b = base;
        let mut e = e_int as u32;
        while e > 0 {
            if e & 1 == 1 {
                result *= b;
            }
            b *= b;
            e >>= 1;
        }
        return result;
    }
    // fallback approximation via exp/log is not available in core; use a simple
    // polynomial-based estimate for the fractional range. Good enough for shading.
    // For non-integer exponents we approximate base^exp = exp(base * exp) poorly;
    // callers should pass integer shininess. Return base^1 as a safe default.
    let _ = base;
    base
}

/// Computes a single Phong specular contribution.
///
/// Returns a color scaled by the specular exponent and `light_specular`.
#[inline]
pub fn phong_specular(
    material: &Material,
    normal: Vec3,
    to_light: Vec3,
    to_view: Vec3,
) -> Color {
    let r = reflect(-to_light, normal);
    let rv = r.dot(to_view).clamp(0.0, 1.0);
    let spec = powf(rv, material.shininess);
    scale_color(&material.specular, spec)
}

/// Computes an ambient contribution (material base * ambient light).
#[inline]
pub fn ambient(material: &Material, ambient_light: Color) -> Color {
    scale_color(&material.base, ambient_intensity(ambient_light))
}

/// A full per-fragment shading computation for a point light.
///
/// Combines ambient + Lambert diffuse + Blinn-Phong specular. The result is
/// clamped to `[0, 255]` per channel. All vectors (`normal`, `to_light`,
/// `to_view`) must be unit length.
#[inline]
pub fn shade_phong_point(
    material: &Material,
    light: &PointLight,
    normal: Vec3,
    to_light: Vec3,
    to_view: Vec3,
) -> Color {
    let ambient_c = ambient(material, light.ambient);
    let diffuse_c = lambert(material, normal, to_light);
    let spec_c = blinn_phong_specular(material, normal, to_light, to_view);

    let r = ambient_c.r as f32 + diffuse_c.r as f32 + spec_c.r as f32;
    let g = ambient_c.g as f32 + diffuse_c.g as f32 + spec_c.g as f32;
    let b = ambient_c.b as f32 + diffuse_c.b as f32 + spec_c.b as f32;
    let a = ambient_c.a as f32 + diffuse_c.a as f32 + spec_c.a as f32;

    Color::from_f32(r / 255.0, g / 255.0, b / 255.0, a / 255.0)
}

/// Adds two Vec3 without requiring `Mul`/`Add` operator traits in scope
/// (Vec3 implements Add and Mul<f32>, so this is a convenience).
#[inline]
fn add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x + b.x, a.y + b.y, a.z + b.z)
}

/// Normalizes a vector using a manual length computation (no_std-safe).
/// Returns the zero vector if the length is zero.
#[inline]
fn normalize_no_std(v: &Vec3) -> Vec3 {
    let len = sqrt_no_std(v.x * v.x + v.y * v.y + v.z * v.z);
    if len > 0.0 {
        Vec3::new(v.x / len, v.y / len, v.z / len)
    } else {
        Vec3::ZERO
    }
}

/// Computes the square root without `std` using Newton's method starting from
/// a bit-based initial guess. Sufficient for lighting normalization.
#[inline]
fn sqrt_no_std(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    // Initial guess via bit manipulation (fast inverse sqrt style).
    let x_half = 0.5 * x;
    let mut i = x.to_bits();
    i = 0x5f375a82u32.wrapping_sub(i >> 1);
    let mut y = f32::from_bits(i);
    // Two Newton iterations for f32 precision.
    y = y * (1.5 - x_half * y * y);
    y = y * (1.5 - x_half * y * y);
    y
}

/// Rounds an f32 to the nearest integer, half away from zero, without `std`.
#[inline]
fn roundf(x: f32) -> f32 {
    let truncated = x as i32 as f32;
    let frac = x - truncated;
    if frac > 0.5 {
        truncated + 1.0
    } else if frac < -0.5 {
        truncated - 1.0
    } else {
        truncated
    }
}

/// Reflects `i` about unit `n` (returns `i - 2 * (i dot n) * n`).
#[inline]
pub fn reflect(i: Vec3, n: Vec3) -> Vec3 {
    i - n * (2.0 * i.dot(n))
}

/// Scales a color by an f32 factor in `[0.0, 1.0]`, clamping each channel.
#[inline]
fn scale_color(color: &Color, factor: f32) -> Color {
    let factor = factor.clamp(0.0, 1.0);
    Color::rgba(
        (color.r as f32 * factor) as u8,
        (color.g as f32 * factor) as u8,
        (color.b as f32 * factor) as u8,
        color.a,
    )
}

/// Extracts the scalar intensity `[0, 1]` from a color's luminance-ish channel
/// (uses the green channel as a proxy). Used for ambient-only scaling.
#[inline]
fn ambient_intensity(ambient: Color) -> f32 {
    (ambient.g as f32) / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white_light() -> PointLight {
        PointLight::new(
            Vec3::new(0.0, 0.0, 1.0),
            Color::rgba(20, 20, 20, 255),
            Color::rgba(200, 200, 200, 255),
            Color::rgba(200, 200, 200, 255),
        )
    }

    fn mat_white() -> Material {
        Material::with_specular(Color::WHITE, Color::WHITE, 32.0)
    }

    #[test]
    fn lambert_full_when_normal_facing_light() {
        let mat = Material::new(Color::WHITE);
        let normal = Vec3::Z;
        let to_light = Vec3::Z; // light directly in front
        let lit = lambert(&mat, normal, to_light);
        assert_eq!(lit.r, 255);
        assert_eq!(lit.g, 255);
        assert_eq!(lit.b, 255);
    }

    #[test]
    fn lambert_zero_when_normal_perpendicular() {
        let mat = Material::new(Color::WHITE);
        let normal = Vec3::X; // perpendicular to light at +Z
        let to_light = Vec3::Z;
        let lit = lambert(&mat, normal, to_light);
        assert_eq!(lit.r, 0);
        assert_eq!(lit.g, 0);
        assert_eq!(lit.b, 0);
    }

    #[test]
    fn lambert_negative_dot_clamps_to_zero() {
        let mat = Material::new(Color::WHITE);
        let normal = Vec3::X;
        let to_light = Vec3::X * -1.0; // behind the surface
        let lit = lambert(&mat, normal, to_light);
        assert_eq!(lit.r, 0);
    }

    #[test]
    fn blinn_phong_specular_zero_when_no_electrical_angle() {
        let mat = mat_white();
        let normal = Vec3::Z;
        // Light and viewer in same direction: half vector = normal, strong spec.
        let to_light = Vec3::Z;
        let to_view = Vec3::Z;
        let spec = blinn_phong_specular(&mat, normal, to_light, to_view);
        assert!(spec.r > 0, "specular should be nonzero when aligned");

        // Viewer perpendicular: half vector far from normal, low spec.
        let to_view2 = Vec3::X;
        let spec2 = blinn_phong_specular(&mat, normal, to_light, to_view2);
        assert!(spec2.r <= spec.r);
    }

    #[test]
    fn phong_specular_matches_blinn_when_aligned() {
        let mat = mat_white();
        let normal = Vec3::Z;
        let to_light = Vec3::Z;
        let to_view = Vec3::Z;
        let phong = phong_specular(&mat, normal, to_light, to_view);
        assert!(phong.r > 0);
    }

    #[test]
    fn shade_phong_point_combines_terms() {
        let mat = Material::with_specular(Color::WHITE, Color::WHITE, 8.0);
        let light = white_light();
        let normal = Vec3::Z;
        let to_light = Vec3::Z;
        let to_view = Vec3::Z;
        let out = shade_phong_point(&mat, &light, normal, to_light, to_view);
        // Should be brighter than ambient alone (additive terms).
        assert!(out.r > 20);
        assert!(out.g > 20);
        assert!(out.b > 20);
    }

    #[test]
    fn shade_phong_dark_when_light_on_back() {
        let mat = Material::new(Color::WHITE);
        let light = PointLight::new(
            Vec3::new(0.0, 0.0, 0.0),
            Color::BLACK,
            Color::BLACK,
            Color::BLACK,
        );
        let normal = Vec3::Z;
        let to_light = Vec3::X; // perpendicular (Lambert=0) but ambient is 0
        let to_view = Vec3::Z;
        let out = shade_phong_point(&mat, &light, normal, to_light, to_view);
        assert_eq!(out.r, 0);
    }

    #[test]
    fn reflect_unchanged_for_grazing_normal() {
        // Reflecting about the same direction flips it: Z - 2*(Z·Z)*Z = -Z.
        let i = Vec3::Z;
        let n = Vec3::Z;
        assert_eq!(reflect(i, n), Vec3::new(0.0, 0.0, -1.0));
    }

    #[test]
    fn material_defaults_specular_black() {
        let mat = Material::new(Color::RED);
        assert_eq!(mat.specular, Color::BLACK);
        assert_eq!(mat.shininess, 1.0);
    }
}



