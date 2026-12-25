use aether::color::Color;
use aether::gpu::{GpuContext, GpuRenderer};
use aether::math::Vec3;
use aether::mesh::{Camera, Material, Mesh, Scene, Transform};
use aether::output::ppm::save_ppm;
use aether::shading::DirectionalLight;
use std::fs;
use std::time::Instant;

/// Minimal GPU scene "editor": builds a small scene programmatically, renders
/// it with the hardware-accelerated shadow/lighting pipeline, and writes each
/// frame to its own file.
fn main() {
    let ctx = pollster::block_on(GpuContext::new()).unwrap();
    println!("GPU adapter: {}", ctx.adapter_name());

    let mut scene = Scene::new();
    scene.object(
        Mesh::cube(1.0),
        Transform::translation(Vec3::new(0.0, 0.5, 0.0)),
        Material::new(Color::rgb(200, 120, 60)),
    );
    scene.object(
        Mesh::plane(10.0),
        Transform::translation(Vec3::new(0.0, -0.5, 0.0)),
        Material::new(Color::rgb(60, 80, 120)),
    );

    let light = DirectionalLight::new(
        Vec3::new(-0.5, -1.0, -0.8),
        Color::rgb(40, 40, 50),
        Color::rgb(255, 240, 220),
        Color::rgb(255, 255, 255),
    );

    let (w, h) = (480u32, 320u32);
    let mut renderer = GpuRenderer::new(&ctx, w, h, 512).unwrap();
    let camera = Camera::new(
        Vec3::new(4.0, 3.0, 6.0),
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::Y,
        60.0_f32.to_radians(),
        0.1,
        100.0,
    );

    let dir = "out/gpu_editor_frames";
    fs::create_dir_all(dir).unwrap();

    let frames = 90u32;
    let start = Instant::now();
    for i in 0..frames {
        let t = i as f32 / frames as f32;
        let rot = 0.6 * t * std::f32::consts::TAU;
        let mut animated = scene.clone();
        animated.object(
            Mesh::cube(1.0),
            Transform::new(
                Vec3::new(0.0, 0.5, 0.0),
                Vec3::new(0.0, rot, 0.0),
                Vec3::new(1.0, 1.0, 1.0),
            ),
            Material::new(Color::rgb(200, 120, 60)),
        );

        let mut fb = renderer
            .render_scene(
                &animated,
                &camera,
                &light,
                Vec3::new(0.0, 0.5, 0.0),
                8.0,
            )
            .unwrap();
        save_ppm(&mut fb.as_framebuffer_mut(), &format!("{}/frame_{:04}.ppm", dir, i)).unwrap();
    }
    let elapsed = start.elapsed();
    println!(
        "GPU editor frames: {} in {:?} (avg {:.2} ms/frame)",
        frames,
        elapsed,
        elapsed.as_secs_f64() * 1000.0 / frames as f64
    );
    println!("frames saved to {}/", dir);
}