//! Differential shadow artifact detection.
//!
//! Renders the same scene twice: once with shadows, once without.
//! Pixels that are dark with shadows but bright without are shadow artifacts.
//! This isolates shadow-specific issues from general rendering issues.

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::Vec3;
use aether::mesh::{Camera, Material, Mesh, Scene, Transform};
use aether::output::ppm::save_ppm;
use aether::shading::DirectionalLight;
use aether::shadow::ShadowMap;

const WIDTH: usize = 800;
const HEIGHT: usize = 600;
const SHADOW_RES: usize = 1024;

fn build_scene() -> (Scene, Camera, DirectionalLight) {
    let mut scene = Scene::new();

    // Grey floor plane.
    scene.object(
        Mesh::plane(20.0),
        Transform::translation(Vec3::ZERO),
        Material::new(Color::rgb(128, 128, 128)),
    );

    // Blue cube above the floor.
    scene.object(
        Mesh::cube(2.0),
        Transform::translation(Vec3::new(0.0, 1.0, 0.0)),
        Material::new(Color::rgb(0, 0, 255)),
    );

    let camera = Camera::new(
        Vec3::new(0.0, 8.0, 12.0),
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::Y,
        45.0_f32.to_radians(),
        0.1,
        100.0,
    );

    let light = DirectionalLight::new(
        Vec3::new(-0.5, -1.0, -0.5),
        Color::rgb(40, 40, 50),
        Color::rgb(255, 240, 220),
        Color::rgb(255, 255, 255),
    );

    (scene, camera, light)
}

fn unpack_argb(packed: u32) -> (u8, u8, u8) {
    (
        ((packed >> 16) & 0xFF) as u8,
        ((packed >> 8) & 0xFF) as u8,
        (packed & 0xFF) as u8,
    )
}

fn render_scene(
    fb: &mut aether::framebuffer::Framebuffer,
    depth: &mut DepthBuffer,
    scene: &Scene,
    camera: &Camera,
    light: &DirectionalLight,
    shadow_map: Option<&mut ShadowMap>,
) {
    match shadow_map {
        Some(sm) => {
            scene.draw_lit_with_shadows(fb, depth, camera, light, sm);
        }
        None => {
            // Render without shadows using draw (no shadow map)
            let aspect = fb.width() as f32 / fb.height() as f32;
            let _ = scene.draw(fb, depth, camera);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (scene, camera, light) = build_scene();

    // ── Render WITH shadows ──
    let mut owned_shadow = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb_shadow = owned_shadow.as_framebuffer_mut();
    let mut depth_shadow = DepthBuffer::new(WIDTH, HEIGHT)?;
    fb_shadow.clear(Color::BLACK);
    depth_shadow.clear();

    let mut shadow_map = ShadowMap::from_directional_light(
        SHADOW_RES, SHADOW_RES, &light,
        Vec3::new(0.0, 0.5, 0.0), 12.0, 20.0, 1.0, 40.0,
    )?;

    render_scene(&mut fb_shadow, &mut depth_shadow, &scene, &camera, &light, Some(&mut shadow_map));
    save_ppm(&fb_shadow, "out/differential_with_shadows.ppm")?;

    // ── Render WITHOUT shadows ──
    let mut owned_noshadow = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb_noshadow = owned_noshadow.as_framebuffer_mut();
    let mut depth_noshadow = DepthBuffer::new(WIDTH, HEIGHT)?;
    fb_noshadow.clear(Color::BLACK);
    depth_noshadow.clear();

    render_scene(&mut fb_noshadow, &mut depth_noshadow, &scene, &camera, &light, None);
    save_ppm(&fb_noshadow, "out/differential_without_shadows.ppm")?;

    // ── Differential analysis ──
    println!("Differential shadow analysis:");
    println!("  Comparing pixel-by-pixel: with_shadows vs without_shadows");
    println!("  A shadow artifact = pixel that is dark with shadows but bright without");
    println!();

    let mut artifact_count = 0;
    let mut total_floor_pixels = 0;
    let mut max_brightness_diff = 0u32;

    for y in 0..HEIGHT {
        let row_shadow = fb_shadow.row(y).unwrap();
        let row_noshadow = fb_noshadow.row(y).unwrap();
        for x in 0..WIDTH {
            let (rs, gs, bs) = unpack_argb(row_shadow[x]);
            let (rn, gn, bn) = unpack_argb(row_noshadow[x]);

            // Floor is grey (128,128,128). Identify floor pixels
            // (where without-shadows is near grey).
            let floor_brightness = (rn as u32 + gn as u32 + bn as u32) / 3;
            if floor_brightness > 80 && floor_brightness < 200 {
                // This is a floor pixel (not cube, not background)
                total_floor_pixels += 1;

                let shadow_brightness = (rs as u32 + gs as u32 + bs as u32) / 3;
                let diff = if floor_brightness > shadow_brightness {
                    floor_brightness - shadow_brightness
                } else {
                    0
                };

                if diff > max_brightness_diff {
                    max_brightness_diff = diff;
                }

                // Shadow artifact: floor pixel that is significantly darker
                // with shadows than without, but not in the cube's shadow region
                // (cube shadow is expected; artifacts are unexpected dark spots)
                if diff > 60 {
                    artifact_count += 1;
                    if artifact_count <= 20 {
                        println!(
                            "  Artifact at ({}, {}): no_shadow=({}, {}, {}) brightness={}, with_shadow=({}, {}, {}) brightness={}, diff={}",
                            x, y, rn, gn, bn, floor_brightness, rs, gs, bs, shadow_brightness, diff
                        );
                    }
                }
            }
        }
    }

    println!();
    println!("Total floor pixels: {}", total_floor_pixels);
    println!("Shadow artifacts (dark with shadows, bright without): {}", artifact_count);
    println!("Max brightness difference: {}", max_brightness_diff);

    if artifact_count > 0 {
        println!("\nSHADOW ARTIFACTS DETECTED!");
    } else {
        println!("\nNo shadow artifacts detected.");
    }

    Ok(())
}
