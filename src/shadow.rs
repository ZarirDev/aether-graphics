//! Shadow mapping (depth-buffer shadows with PCF filtering).
//!
//! Renders scene geometry from a directional light's perspective into a
//! [`DepthBuffer`], then tests world-space fragments against that depth map
//! with slope-scaled bias (to avoid shadow acne) and a 3×3 Percentage-Closer
//! Filtering (PCF) kernel (for soft shadow edges).

use crate::depth::DepthBuffer;
use crate::framebuffer::BufferError;
use crate::math::{Vec3, Vec4};

#[cfg(feature = "std")]
use crate::math::Mat4;
#[cfg(feature = "std")]
use crate::shading::DirectionalLight;

/// A directional shadow map backed by a light-space [`DepthBuffer`].
#[derive(Debug, Clone)]
pub struct ShadowMap {
    depth: DepthBuffer,
    light_vp: crate::math::Mat4,
    /// Constant minimum depth bias in NDC units to prevent shadow acne.
    pub bias: f32,
    /// Slope-scaled bias multiplier applied as `slope_bias * (1.0 - ndotl)`.
    pub slope_bias: f32,
}

impl ShadowMap {
    /// Allocates a shadow map with the given resolution and light view-projection matrix.
    pub fn new(
        width: usize,
        height: usize,
        light_vp: crate::math::Mat4,
    ) -> Result<Self, BufferError> {
        Ok(Self {
            depth: DepthBuffer::new(width, height)?,
            light_vp,
            bias: 0.004,
            slope_bias: 0.015,
        })
    }

    /// Convenience constructor building an orthographic shadow map tightly
    /// fitted around `center` for a [`DirectionalLight`].
    ///
    /// - `half_extent`: half-width/height of the orthographic frustum box.
    /// - `distance`: distance from `center` to the virtual light eye.
    /// - `near` / `far`: depth range of the light camera.
    #[cfg(feature = "std")]
    pub fn from_directional_light(
        width: usize,
        height: usize,
        light: &DirectionalLight,
        center: Vec3,
        half_extent: f32,
        distance: f32,
        near: f32,
        far: f32,
    ) -> Result<Self, BufferError> {
        let to_light = light.to_light();
        let eye = center + to_light * distance;
        // Avoid gimbal lock when light points straight down/up along Y.
        let up = if to_light.y.abs() > 0.99 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let view = Mat4::look_at(eye, center, up);
        let proj = Mat4::orthographic(
            -half_extent,
            half_extent,
            -half_extent,
            half_extent,
            near,
            far,
        );
        Self::new(width, height, proj * view)
    }

    /// Width of the shadow map in texels.
    #[inline]
    pub const fn width(&self) -> usize {
        self.depth.width()
    }

    /// Height of the shadow map in texels.
    #[inline]
    pub const fn height(&self) -> usize {
        self.depth.height()
    }

    /// The light-space view-projection matrix.
    #[inline]
    pub const fn light_vp(&self) -> crate::math::Mat4 {
        self.light_vp
    }

    /// Underlying light-space depth buffer (useful for debug visualization).
    #[inline]
    pub const fn depth_buffer(&self) -> &DepthBuffer {
        &self.depth
    }

    /// Clears the shadow map to the far plane (`+1.0`).
    #[inline]
    pub fn clear(&mut self) {
        self.depth.clear();
    }

    /// Rasterizes a single triangle's depth into the shadow map.
    ///
    /// Positions must be in light clip space (`light_vp * model * pos`).
    /// Performs near-plane clipping (`z + w >= 0`) and writes only the closest
    /// NDC depth per texel.
    pub fn rasterize_depth_triangle(&mut self, v0: Vec4, v1: Vec4, v2: Vec4) {
        let mut clipped = [(v0, v1, v2), (v0, v1, v2)];
        let n = clip_pos_near_plane(v0, v1, v2, &mut clipped);
        for &(a, b, c) in &clipped[..n] {
            self.rasterize_depth_unclipped(a, b, c);
        }
    }

    fn rasterize_depth_unclipped(&mut self, v0: Vec4, v1: Vec4, v2: Vec4) {
        if v0.w == 0.0 || v1.w == 0.0 || v2.w == 0.0 {
            return;
        }
        let inv_w0 = 1.0 / v0.w;
        let inv_w1 = 1.0 / v1.w;
        let inv_w2 = 1.0 / v2.w;

        let w = self.depth.width() as f32;
        let h = self.depth.height() as f32;

        let p0x = roundf((v0.x * inv_w0 + 1.0) * 0.5 * w) as i32;
        let p0y = roundf((1.0 - v0.y * inv_w0) * 0.5 * h) as i32;
        let p1x = roundf((v1.x * inv_w1 + 1.0) * 0.5 * w) as i32;
        let p1y = roundf((1.0 - v1.y * inv_w1) * 0.5 * h) as i32;
        let p2x = roundf((v2.x * inv_w2 + 1.0) * 0.5 * w) as i32;
        let p2y = roundf((1.0 - v2.y * inv_w2) * 0.5 * h) as i32;

        let area2 = edge_i64(p0x, p0y, p1x, p1y, p2x, p2y);
        if area2 == 0 {
            return;
        }
        let area_f = area2 as f32;

        let width_i = self.depth.width() as i32;
        let height_i = self.depth.height() as i32;
        let min_x = p0x.min(p1x).min(p2x).clamp(0, width_i - 1);
        let max_x = p0x.max(p1x).max(p2x).clamp(0, width_i - 1);
        let min_y = p0y.min(p1y).min(p2y).clamp(0, height_i - 1);
        let max_y = p0y.max(p1y).max(p2y).clamp(0, height_i - 1);

        let z0 = v0.z * inv_w0;
        let z1 = v1.z * inv_w1;
        let z2 = v2.z * inv_w2;

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let w0 = edge_i64(p0x, p0y, p1x, p1y, x, y);
                let w1 = edge_i64(p1x, p1y, p2x, p2y, x, y);
                let w2 = edge_i64(p2x, p2y, p0x, p0y, x, y);

                let b0 = w1 as f32 / area_f; // opposite (p1, p2) -> vertex 0
                let b1 = w2 as f32 / area_f; // opposite (p2, p0) -> vertex 1
                let b2 = w0 as f32 / area_f; // opposite (p0, p1) -> vertex 2
                if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                    continue;
                }

                let depth = b0 * z0 + b1 * z1 + b2 * z2;
                if depth >= -1.0 && depth <= 1.0 {
                    self.depth.set_depth(x as usize, y as usize, depth);
                }
            }
        }
    }

    /// Samples visibility for a world-space point using 3×3 PCF filtering.
    ///
    /// Returns `1.0` when fully lit, `0.0` when fully shadowed, and
    /// intermediate values along soft shadow edges. Points outside the light
    /// frustum return `1.0` (unshadowed).
    pub fn sample_pcf(&self, world_pos: Vec3, ndotl: f32) -> f32 {
        let clip = self.light_vp * Vec4::from_point(world_pos);
        if clip.w == 0.0 {
            return 1.0;
        }
        let inv_w = 1.0 / clip.w;
        let ndc_x = clip.x * inv_w;
        let ndc_y = clip.y * inv_w;
        let ndc_z = clip.z * inv_w;

        // Outside the light frustum -> unshadowed.
        if ndc_x < -1.0 || ndc_x > 1.0 || ndc_y < -1.0 || ndc_y > 1.0 || ndc_z > 1.0 || ndc_z < -1.0
        {
            return 1.0;
        }

        let w = self.depth.width() as f32;
        let h = self.depth.height() as f32;
        let cx = roundf((ndc_x + 1.0) * 0.5 * w) as i32;
        let cy = roundf((1.0 - ndc_y) * 0.5 * h) as i32;

        // Slope-scaled bias suppresses shadow acne on surfaces angled away from the light.
        let bias = self.bias.max(self.slope_bias * (1.0 - ndotl.clamp(0.0, 1.0)));
        let biased_z = ndc_z - bias;

        let max_x = self.depth.width() as i32 - 1;
        let max_y = self.depth.height() as i32 - 1;

        let mut lit = 0.0f32;
        for dy in -1..=1 {
            let sy = (cy + dy).clamp(0, max_y) as usize;
            for dx in -1..=1 {
                let sx = (cx + dx).clamp(0, max_x) as usize;
                let map_z = self.depth.depth(sx, sy).unwrap_or(1.0);
                // Small epsilon prevents floating-point differences at shadow-map
                // texel boundaries from causing incorrect self-shadowing. Two
                // adjacent triangles that share an edge can interpolate to
                // slightly different world positions, mapping to different
                // shadow-map texels. The epsilon ensures that a fragment whose
                // depth is within epsilon of the stored depth is treated as lit.
                let epsilon = 1e-4;
                if biased_z <= map_z + epsilon {
                    lit += 1.0;
                }
            }
        }
        lit / 9.0
    }
}

#[inline]
fn edge_i64(ax: i32, ay: i32, bx: i32, by: i32, px: i32, py: i32) -> i64 {
    (px as i64 - ax as i64) * (by as i64 - ay as i64)
        - (py as i64 - ay as i64) * (bx as i64 - ax as i64)
}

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

/// Near-plane clipper (`z + w >= 0`) for position-only light-space triangles.
fn clip_pos_near_plane(
    v0: Vec4,
    v1: Vec4,
    v2: Vec4,
    out: &mut [(Vec4, Vec4, Vec4); 2],
) -> usize {
    let inside = |p: Vec4| p.z + p.w >= 0.0;
    let poly = [v0, v1, v2];
    let mut result = [v0; 4];
    let mut rn = 0usize;

    for i in 0..3 {
        let p = poly[i];
        let q = poly[(i + 1) % 3];
        let pin = inside(p);
        let qin = inside(q);
        if pin {
            result[rn] = p;
            rn += 1;
        }
        if pin != qin {
            let denom = (q.z - p.z) + (q.w - p.w);
            let t = if denom.abs() > 1e-12 {
                (-(p.z + p.w) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            result[rn] = Vec4::new(
                p.x + t * (q.x - p.x),
                p.y + t * (q.y - p.y),
                p.z + t * (q.z - p.z),
                p.w + t * (q.w - p.w),
            );
            rn += 1;
        }
    }

    if rn < 3 {
        0
    } else if rn == 3 {
        out[0] = (result[0], result[1], result[2]);
        1
    } else {
        out[0] = (result[0], result[1], result[2]);
        out[1] = (result[0], result[2], result[3]);
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "std")]
    use crate::color::Color;
    #[cfg(feature = "std")]
    use crate::color::PixelFormat;
    #[cfg(feature = "std")]
    use crate::depth::DepthBuffer;
    #[cfg(feature = "std")]
    use crate::framebuffer::OwnedFramebuffer;
    #[cfg(feature = "std")]
    use crate::mesh::{Camera, Material, Mesh, Scene, Transform};

    #[test]
    #[cfg(feature = "std")]
    fn shadow_map_occludes_point_behind_blocker() {
        let light = DirectionalLight::new(
            Vec3::new(0.0, -1.0, 0.0),
            Color::BLACK,
            Color::WHITE,
            Color::WHITE,
        );
        let mut sm = ShadowMap::from_directional_light(
            64,
            64,
            &light,
            Vec3::ZERO,
            5.0,
            10.0,
            0.5,
            25.0,
        )
        .unwrap();
        let vp = sm.light_vp();

        // Horizontal blocker quad at y = 2.0 centered over the origin.
        let a = vp * Vec4::from_point(Vec3::new(-1.0, 2.0, -1.0));
        let b = vp * Vec4::from_point(Vec3::new(-1.0, 2.0, 1.0));
        let c = vp * Vec4::from_point(Vec3::new(1.0, 2.0, 1.0));
        let d = vp * Vec4::from_point(Vec3::new(1.0, 2.0, -1.0));
        sm.rasterize_depth_triangle(a, b, c);
        sm.rasterize_depth_triangle(a, c, d);

        // Ground point directly underneath blocker is shadowed.
        assert!(sm.sample_pcf(Vec3::new(0.0, 0.0, 0.0), 1.0) < 0.1);
        // Ground point outside blocker is fully lit.
        assert!(sm.sample_pcf(Vec3::new(3.5, 0.0, 0.0), 1.0) > 0.9);
    }

    /// End-to-end test: render a floor + cube scene with shadows and verify
    /// there are no isolated shadow artifacts on the floor's diagonal edge
    /// (the shared edge between the two floor triangles).
    ///
    /// Tests multiple camera angles and light directions.
    #[test]
    #[cfg(feature = "std")]
    fn no_isolated_shadow_artifacts_on_floor_diagonal() {
        const WIDTH: usize = 640;
        const HEIGHT: usize = 480;
        const SHADOW_RES: usize = 512;

        fn unpack_argb(packed: u32) -> (u8, u8, u8) {
            (
                ((packed >> 16) & 0xFF) as u8,
                ((packed >> 8) & 0xFF) as u8,
                (packed & 0xFF) as u8,
            )
        }

        fn brightness(r: u8, g: u8, b: u8) -> u32 {
            (r as u32 + g as u32 + b as u32) / 3
        }

        fn render_scene(
            camera: Camera,
            light: DirectionalLight,
        ) -> OwnedFramebuffer {
            let mut owned =
                OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888).unwrap();
            let mut fb = owned.as_framebuffer_mut();
            let mut depth = DepthBuffer::new(WIDTH, HEIGHT).unwrap();
            fb.clear(Color::BLACK);
            depth.clear();

            let mut scene = Scene::new();
            scene.object(
                Mesh::plane(20.0),
                Transform::translation(Vec3::ZERO),
                Material::new(Color::rgb(128, 128, 128)),
            );
            scene.object(
                Mesh::cube(2.0),
                Transform::translation(Vec3::new(0.0, 1.0, 0.0)),
                Material::new(Color::rgb(0, 0, 255)),
            );

            let mut shadow_map = ShadowMap::from_directional_light(
                SHADOW_RES,
                SHADOW_RES,
                &light,
                Vec3::new(0.0, 0.5, 0.0),
                12.0,
                20.0,
                1.0,
                40.0,
            )
            .unwrap();

            scene.draw_lit_with_shadows(
                &mut fb,
                &mut depth,
                &camera,
                &light,
                &mut shadow_map,
            );
            owned
        }

        /// Count isolated dark pixels: dark (< 80) with all 8 neighbors bright (> 100).
        fn count_isolated_dark(fb: &mut OwnedFramebuffer) -> usize {
            let fb_view = fb.as_framebuffer_mut();
            let mut grid: Vec<Vec<u32>> = Vec::new();
            for y in 0..HEIGHT {
                let row = fb_view.row(y).unwrap();
                let mut row_bright = Vec::new();
                for x in 0..WIDTH {
                    let packed = row[x];
                    if packed == 0 {
                        row_bright.push(0);
                    } else {
                        let (r, g, b) = unpack_argb(packed);
                        row_bright.push(brightness(r, g, b));
                    }
                }
                grid.push(row_bright);
            }

            let mut count = 0;
            for y in 1..(HEIGHT - 1) {
                for x in 1..(WIDTH - 1) {
                    let center = grid[y][x];
                    if center == 0 || center >= 80 {
                        continue;
                    }
                    let mut all_bright = true;
                    for dy in -1isize..=1 {
                        for dx in -1isize..=1 {
                            if dx == 0 && dy == 0 {
                                continue;
                            }
                            let nb =
                                grid[(y as isize + dy) as usize][(x as isize + dx) as usize];
                            if nb == 0 || nb <= 100 {
                                all_bright = false;
                                break;
                            }
                        }
                        if !all_bright {
                            break;
                        }
                    }
                    if all_bright {
                        count += 1;
                    }
                }
            }
            count
        }

        // Test configurations: (camera, light) pairs covering different angles.
        let configs: [(Camera, DirectionalLight); 4] = [
            // Camera looking down at floor, light from upper-left-front
            (
                Camera::new(
                    Vec3::new(0.0, 8.0, 12.0),
                    Vec3::new(0.0, 0.0, 0.0),
                    Vec3::Y,
                    45.0_f32.to_radians(),
                    0.1,
                    100.0,
                ),
                DirectionalLight::new(
                    Vec3::new(-0.5, -1.0, -0.5),
                    Color::rgb(40, 40, 50),
                    Color::rgb(255, 240, 220),
                    Color::rgb(255, 255, 255),
                ),
            ),
            // Camera from the side, light from above-right
            (
                Camera::new(
                    Vec3::new(10.0, 6.0, 0.0),
                    Vec3::new(0.0, 0.0, 0.0),
                    Vec3::Y,
                    45.0_f32.to_radians(),
                    0.1,
                    100.0,
                ),
                DirectionalLight::new(
                    Vec3::new(0.5, -1.0, 0.5),
                    Color::rgb(40, 40, 50),
                    Color::rgb(255, 240, 220),
                    Color::rgb(255, 255, 255),
                ),
            ),
            // Camera high above, light from directly above
            (
                Camera::new(
                    Vec3::new(0.0, 15.0, 0.0),
                    Vec3::new(0.0, 0.0, 0.0),
                    Vec3::Z,
                    45.0_f32.to_radians(),
                    0.1,
                    100.0,
                ),
                DirectionalLight::new(
                    Vec3::new(0.0, -1.0, 0.0),
                    Color::rgb(40, 40, 50),
                    Color::rgb(255, 240, 220),
                    Color::rgb(255, 255, 255),
                ),
            ),
            // Camera low angle, light from front
            (
                Camera::new(
                    Vec3::new(0.0, 3.0, 10.0),
                    Vec3::new(0.0, 0.5, 0.0),
                    Vec3::Y,
                    60.0_f32.to_radians(),
                    0.1,
                    100.0,
                ),
                DirectionalLight::new(
                    Vec3::new(0.0, -0.5, -1.0),
                    Color::rgb(40, 40, 50),
                    Color::rgb(255, 240, 220),
                    Color::rgb(255, 255, 255),
                ),
            ),
        ];

        for (i, (camera, light)) in configs.iter().enumerate() {
            let mut fb = render_scene(*camera, *light);
            let artifacts = count_isolated_dark(&mut fb);
            assert_eq!(
                artifacts, 0,
                "Config {}: Found {} isolated shadow artifacts on the floor",
                i, artifacts
            );
        }
    }
}
