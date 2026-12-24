//! Phase 4 smoke test: Advanced rendering.
//!
//! Demonstrates:
//! - Lambert diffuse + Blinn-Phong specular point-light shading on a 3D cube.
//! - Per-face (flat) normals with visibly different face brightness.
//! - A gradient texture with bilinear filtering, blended as albedo.
//!
//! Renders a lit, textured cube to a PPM file.
//!
//! Run with:
//!   cargo run --example phase4

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec3, Vec4};
use aether::rasterizer::{Rasterizer, Vertex};
use aether::shading::{shade_phong_point, Material, PointLight};
use aether::texture::Texture;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 640;
    const HEIGHT: usize = 360;

    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

    // --- Texture: subtle blue-white gradient with bilinear filtering ---
    // Kept subtle so lighting variation dominates the visual.
    let mut pixels = Vec::new();
    for x in 0..64 {
        let t = x as f32 / 63.0;
        // Near-white albedo with a slight blue tint and horizontal variation.
        pixels.push(Color::rgba(
            220 + (t * 35.0) as u8,
            220 + (t * 20.0) as u8,
            235 + (t * 20.0) as u8,
            255,
        ));
    }
    let mut texture = Texture::new(64, 1, pixels).expect("gradient texture");
    texture.set_bilinear(true);

    // --- Lighting (from upper right) ---
    let light = PointLight::new(
        Vec3::new(4.0, 5.0, 6.0),
        Color::rgba(40, 40, 40, 255),      // ambient
        Color::rgba(230, 230, 230, 255),   // diffuse
        Color::rgba(255, 255, 255, 255),   // specular
    );

    // Material: white base, white specular, moderate shininess.
    let material = Material::with_specular(Color::WHITE, Color::WHITE, 32.0);

    // Camera/projection.
    let view = Mat4::look_at(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective(
        60.0_f32.to_radians(),
        WIDTH as f32 / HEIGHT as f32,
        0.1,
        100.0,
    );
    // Rotate the cube so we see three faces and lighting variation.
    let model = Mat4::rotation_y(0.6) * Mat4::rotation_x(0.4);
    let mvp = proj * view * model;

    // Cube geometry: 8 vertices, 12 triangles (counter-clockwise outward).
    let s = 2.0;
    let v = [
        Vec3::new(-s, -s, s),   // 0
        Vec3::new(s, -s, s),    // 1
        Vec3::new(s, s, s),     // 2
        Vec3::new(-s, s, s),    // 3
        Vec3::new(-s, -s, -s),  // 4
        Vec3::new(s, -s, -s),   // 5
        Vec3::new(s, s, -s),    // 6
        Vec3::new(-s, s, -s),   // 7
    ];
    let indices: [(usize, usize, usize); 12] = [
        (0, 1, 2),
        (0, 2, 3), // front (+Z)
        (4, 6, 5),
        (4, 7, 6), // back (-Z)
        (0, 4, 5),
        (0, 5, 1), // bottom (-Y)
        (3, 2, 6),
        (3, 6, 7), // top (+Y)
        (0, 3, 7),
        (0, 7, 4), // left (-X)
        (1, 5, 6),
        (1, 6, 2), // right (+X)
    ];

    fb.clear(Color::BLACK);
    depth.clear();
    let mut rasterizer = Rasterizer::new(&mut depth);

    let transform = |p: Vec3| -> Vec4 { mvp * Vec4::from_point(p) };

    let viewer_pos = Vec3::new(0.0, 0.0, 6.0);

    for &(i0, i1, i2) in &indices {
        let p0 = v[i0];
        let p1 = v[i1];
        let p2 = v[i2];

        // Rotate geometry for the model transform (used for both projection
        // and lighting so shading matches the visible orientation).
        let wp0 = model * Vec4::from_point(p0);
        let wp1 = model * Vec4::from_point(p1);
        let wp2 = model * Vec4::from_point(p2);
        let p0w = wp0.truncate();
        let p1w = wp1.truncate();
        let p2w = wp2.truncate();

        // Face normal in world (rotated) space.
        let normal = (p1w - p0w).cross(p2w - p0w).normalize_or_zero();

        // Shade with the face normal (flat shading).
        let to_light = (light.position - p0w).normalize_or_zero();
        let to_view = (viewer_pos - p0w).normalize_or_zero();
        let lit = shade_phong_point(&material, &light, normal, to_light, to_view);

        // Apply texture albedo (bilinear-sampled).
        let tex = texture.sample(0.5, 0.5);
        let albedo = blend_textured(lit, tex);

        let w0 = transform(p0);
        let w1 = transform(p1);
        let w2 = transform(p2);

        rasterizer.draw_triangle(
            &mut fb,
            &Vertex {
                position: w0,
                color: albedo,
                uv: aether::math::Vec2::new(0.0, 0.0),
            },
            &Vertex {
                position: w1,
                color: albedo,
                uv: aether::math::Vec2::new(1.0, 0.0),
            },
            &Vertex {
                position: w2,
                color: albedo,
                uv: aether::math::Vec2::new(0.5, 1.0),
            },
        );
    }

    let out_path = "out/phase4_test.ppm";
    aether::output::ppm::save_ppm(&fb, out_path)?;
    println!("Wrote {WIDTH}x{HEIGHT} frame to {out_path}");

    Ok(())
}

/// Multiplies a lit color by a texture albedo and clamps the result.
fn blend_textured(lit: Color, tex: Color) -> Color {
    let mul = |a: u8, b: u8| (a as u32 * b as u32 / 255) as u8;
    Color::rgba(mul(lit.r, tex.r), mul(lit.g, tex.g), mul(lit.b, tex.b), 255)
}
