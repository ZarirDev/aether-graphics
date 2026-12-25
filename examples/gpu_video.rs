//! Hardware-accelerated (`wgpu`) 3D orbiting scene video renderer.
//!
//! Renders 120 frames at 1280×720 with:
//! - Directional key light + 2048×2048 hardware shadow map
//! - 3×3 PCF soft shadow filtering with slope-scaled bias
//! - Per-fragment Blinn-Phong shading and bilinear texture sampling
//!
//! Run with:
//!   cargo run --release --features gpu --example gpu_video
//!
//! Encode to MP4 with ffmpeg:
//!   ffmpeg -y -framerate 30 -i out/gpu_frames/frame_%04d.ppm \
//!     -c:v libx264 -pix_fmt yuv420p out/gpu_shaded_orbit.mp4

use aether::color::Color;
use aether::gpu::{GpuContext, GpuRenderer};
use aether::math::{Vec2, Vec3};
use aether::mesh::{Camera, IndexBuffer, Material, Mesh, MeshVertex, Scene, Transform};
use aether::output::ppm::save_ppm;
use aether::shading::DirectionalLight;
use aether::texture::Texture;
use std::fs;
use std::time::Instant;

fn checker_texture(size: usize, squares: usize, light: Color, dark: Color) -> Texture {
    let mut pixels = Vec::with_capacity(size * size);
    let cell = size / squares;
    for y in 0..size {
        for x in 0..size {
            let parity = ((x / cell) + (y / cell)) % 2;
            pixels.push(if parity == 0 { light } else { dark });
        }
    }
    Texture::new(size, size, pixels).expect("checker texture")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 720;
    const SHADOW_RES: u32 = 2048;
    const FRAMES: usize = 120;

    let ctx = pollster::block_on(GpuContext::new())?;
    println!("GPU adapter: {}", ctx.adapter_name());

    let mut renderer = GpuRenderer::new(&ctx, WIDTH, HEIGHT, SHADOW_RES)?;
    renderer.clear_color = [0.05, 0.07, 0.12];

    let ground_checker = checker_texture(
        256,
        16,
        Color::rgb(215, 210, 200),
        Color::rgb(95, 102, 112),
    );
    let cube_checker = checker_texture(
        256,
        8,
        Color::rgb(235, 238, 245),
        Color::rgb(52, 84, 130),
    );

    let ground_mesh = Mesh::plane(24.0);
    let cube_mesh = Mesh::cube(2.0);
    let tetra_mesh = Mesh::from_triangles(&[
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(1.0, -1.0, -1.0)),
        (Vec3::new(-1.0, -1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(1.0, -1.0, -1.0)),
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, -1.0, 1.0)),
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, -1.0, -1.0), Vec3::new(-1.0, 1.0, -1.0)),
    ]);
    let sign_mesh = Mesh::new(
        vec![
            MeshVertex::new(Vec3::new(-1.4, -1.4, 0.0), Vec3::Z, Vec2::new(0.0, 1.0), Color::rgb(75, 200, 255)),
            MeshVertex::new(Vec3::new(1.4, -1.4, 0.0), Vec3::Z, Vec2::new(1.0, 1.0), Color::rgb(75, 200, 255)),
            MeshVertex::new(Vec3::new(1.4, 1.4, 0.0), Vec3::Z, Vec2::new(1.0, 0.0), Color::rgb(75, 200, 255)),
            MeshVertex::new(Vec3::new(-1.4, 1.4, 0.0), Vec3::Z, Vec2::new(0.0, 0.0), Color::rgb(75, 200, 255)),
        ],
        IndexBuffer::from_slice(&[0, 1, 2, 0, 2, 3]),
    );

    let light = DirectionalLight::new(
        Vec3::new(-0.55, -0.78, -0.35),
        Color::rgb(52, 58, 72),
        Color::rgb(255, 245, 228),
        Color::rgb(255, 250, 240),
    );

    let dir = "out/gpu_frames";
    fs::create_dir_all(dir)?;

    let start = Instant::now();
    for frame in 0..FRAMES {
        let t = frame as f32 / FRAMES as f32;
        let angle = t * std::f32::consts::TAU;

        let camera = Camera::new(
            Vec3::new(12.5 * angle.cos(), 5.0, 12.5 * angle.sin()),
            Vec3::new(0.0, 0.8, 0.0),
            Vec3::Y,
            52.0_f32.to_radians(),
            0.1,
            100.0,
        );

        let mut scene = Scene::new();
        scene.object(
            ground_mesh.clone(),
            Transform::translation(Vec3::ZERO),
            Material::with_texture_and_specular(
                Color::WHITE,
                ground_checker.clone(),
                Color::rgb(30, 30, 30),
                8.0,
            ),
        );
        scene.object(
            cube_mesh.clone(),
            Transform::new(
                Vec3::new(-2.8, 1.0, 0.2),
                Vec3::new(0.0, angle, 0.0),
                Vec3::ONE,
            ),
            Material::with_texture_and_specular(
                Color::WHITE,
                cube_checker.clone(),
                Color::rgb(220, 220, 225),
                48.0,
            ),
        );
        scene.object(
            tetra_mesh.clone(),
            Transform::new(
                Vec3::new(2.8, 1.0, 0.8),
                Vec3::new(angle * 0.5, angle * 1.5, 0.0),
                Vec3::ONE,
            ),
            Material::with_specular(Color::rgb(235, 130, 42), Color::rgb(180, 160, 140), 24.0),
        );
        scene.object(
            sign_mesh.clone(),
            Transform::new(
                Vec3::new(0.0, 2.3, -1.2),
                Vec3::new(0.0, 0.15, 0.0),
                Vec3::ONE,
            ),
            Material::with_specular(Color::WHITE, Color::rgb(130, 150, 170), 16.0),
        );

        let mut owned = renderer.render_scene(
            &scene,
            &camera,
            &light,
            Vec3::new(0.0, 0.5, 0.0),
            12.0,
        )?;
        let path = format!("{dir}/frame_{frame:04}.ppm");
        save_ppm(&owned.as_framebuffer_mut(), &path)?;

        if frame % 20 == 0 || frame == FRAMES - 1 {
            println!("  rendered frame {frame:03}/{FRAMES}");
        }
    }

    let elapsed = start.elapsed();
    let avg_ms = elapsed.as_secs_f64() * 1000.0 / FRAMES as f64;
    println!(
        "GPU render complete: {FRAMES} frames @ {WIDTH}x{HEIGHT} (shadow {SHADOW_RES}x{SHADOW_RES}) in {:.2}s ({avg_ms:.2} ms/frame, {:.1} FPS)",
        elapsed.as_secs_f64(),
        1000.0 / avg_ms.max(0.001)
    );
    println!("Frames saved to {dir}/");

    Ok(())
}
