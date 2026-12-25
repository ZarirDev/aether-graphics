//! Test: floor-alone self-shadowing artifact detection via differential rendering.
//!
//! Renders the floor plane twice: once without shadows (base albedo only) and
//! once with shadows. Pixels that are bright without shadows but dark with
//! shadows are self-shadowing artifacts at the shared diagonal edge.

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

fn main() -> Result<(), Box<dyn std::error::Error>> {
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

    // ── Render WITHOUT shadows ──
    let mut owned_ns = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb_ns = owned_ns.as_framebuffer_mut();
    let mut depth_ns = DepthBuffer::new(WIDTH, HEIGHT)?;
    fb_ns.clear(Color::BLACK);
    depth_ns.clear();

    let mut scene_ns = Scene::new();
    scene_ns.object(
        Mesh::plane(20.0),
        Transform::translation(Vec3::ZERO),
        Material::new(Color::rgb(128, 128, 128)),
    );
    scene_ns.draw(&mut fb_ns, &mut depth_ns, &camera);
    save_ppm(&fb_ns, "out/floor_noshadows.ppm")?;

    // ── Render WITH shadows ──
    let mut owned_ws = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb_ws = owned_ws.as_framebuffer_mut();
    let mut depth_ws = DepthBuffer::new(WIDTH, HEIGHT)?;
    fb_ws.clear(Color::BLACK);
    depth_ws.clear();

    let mut scene_ws = Scene::new();
    scene_ws.object(
        Mesh::plane(20.0),
        Transform::translation(Vec3::ZERO),
        Material::new(Color::rgb(128, 128, 128)),
    );
    let mut shadow_map = ShadowMap::from_directional_light(
        SHADOW_RES, SHADOW_RES, &light,
        Vec3::new(0.0, 0.5, 0.0), 12.0, 20.0, 1.0, 40.0,
    )?;
    scene_ws.draw_lit_with_shadows(&mut fb_ws, &mut depth_ws, &camera, &light, &mut shadow_map);
    save_ppm(&fb_ws, "out/floor_withshadows.ppm")?;

    // ── Differential analysis ──
    println!("Floor-alone differential shadow analysis:");
    println!("  Comparing without-shadows vs with-shadows");
    println!("  Artifact = bright without shadows, dark with shadows (self-shadowing)");
    println!();

    let mut artifact_count = 0;
    let mut total_compared = 0;

    for y in 0..HEIGHT {
        let row_ns = fb_ns.row(y).unwrap();
        let row_ws = fb_ws.row(y).unwrap();
        for x in 0..WIDTH {
            let (rn, gn, bn) = unpack_argb(row_ns[x]);
            let (rs, gs, bs) = unpack_argb(row_ws[x]);

            // Only compare pixels that have content in the without-shadows image
            // (i.e., floor pixels, not background)
            let ns_bright = brightness(rn, gn, bn);
            if ns_bright < 50 {
                continue; // background
            }

            total_compared += 1;
            let ws_bright = brightness(rs, gs, bs);
            let diff = if ns_bright > ws_bright {
                ns_bright - ws_bright
            } else {
                0
            };

            // Artifact: floor pixel is bright without shadows but much darker with shadows
            if diff > 50 {
                artifact_count += 1;
                if artifact_count <= 20 {
                    println!(
                        "  Artifact at ({}, {}): no_shadow=({}, {}, {}) b={}, with_shadow=({}, {}, {}) b={}, diff={}",
                        x, y, rn, gn, bn, ns_bright, rs, gs, bs, ws_bright, diff
                    );
                }
            }
        }
    }

    println!("\nTotal compared: {}", total_compared);
    println!("Self-shadowing artifacts: {}", artifact_count);

    if artifact_count == 0 {
        println!("\nOK: No self-shadowing artifacts on the floor's diagonal edge.");
    } else {
        println!("\nISSUE: {} self-shadowing artifacts detected.", artifact_count);
    }

    Ok(())
}
