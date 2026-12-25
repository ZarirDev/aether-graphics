//! Phase 11.1 — Shadow mapping & per-fragment Blinn-Phong material shading.
//!
//! Renders a multi-object 3D scene with:
//! - Directional key light + 1024×1024 orthographic shadow map
//! - 3×3 PCF soft shadow filtering with slope-scaled bias
//! - Per-fragment Blinn-Phong shading (ambient + diffuse + specular)
//! - Perspective-correct textures and normal transformation
//!
//! Run with:
//!   cargo run --release --example phase11_1
//!
//! Outputs:
//!   out/phase11_1_shaded.ppm      — 800×450 lit & shadowed scene
//!   out/phase11_1_shadow_map.ppm  — grayscale visualization of the shadow map

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Vec2, Vec3};
use aether::mesh::{Camera, IndexBuffer, Material, Mesh, MeshVertex, Scene, Transform};
use aether::output::ppm::save_ppm;
use aether::perf::Timer;
use aether::shading::DirectionalLight;
use aether::shadow::ShadowMap;
use aether::texture::Texture;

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

fn save_shadow_map_ppm(sm: &ShadowMap, path: &str) -> std::io::Result<()> {
    let w = sm.width();
    let h = sm.height();
    let mut owned = OwnedFramebuffer::new(w, h, PixelFormat::Argb8888).expect("shadow viz fb");
    let mut fb = owned.as_framebuffer_mut();
    let db = sm.depth_buffer();

    for y in 0..h {
        let row = fb.row_mut(y).unwrap();
        for (x, px) in row.iter_mut().enumerate() {
            let d = db.depth(x, y).unwrap_or(1.0);
            // Map NDC [-1, 1] -> [255 (near), 0 (far)] for intuitive contrast.
            let v = ((1.0 - (d * 0.5 + 0.5)).clamp(0.0, 1.0) * 255.0) as u8;
            *px = Color::rgb(v, v, v).pack(PixelFormat::Argb8888);
        }
    }
    save_ppm(&fb, path)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 800;
    const HEIGHT: usize = 450;
    const SHADOW_RES: usize = 1024;

    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

    // Dark sky gradient background makes lit objects and highlights pop.
    for y in 0..HEIGHT {
        let t = y as f32 / (HEIGHT - 1) as f32;
        let bg = Color::from_f32(
            0.05 + 0.08 * t,
            0.07 + 0.10 * t,
            0.12 + 0.14 * t,
            1.0,
        );
        let packed = bg.pack(PixelFormat::Argb8888);
        fb.row_mut(y).unwrap().fill(packed);
    }
    depth.clear();

    let ground_checker = checker_texture(
        128,
        16,
        Color::rgb(215, 210, 200),
        Color::rgb(95, 102, 112),
    );
    let cube_checker = checker_texture(
        128,
        8,
        Color::rgb(235, 238, 245),
        Color::rgb(52, 84, 130),
    );

    let mut scene = Scene::new();

    // Matte checker ground plane (receives shadows).
    scene.object(
        Mesh::plane(24.0),
        Transform::translation(Vec3::ZERO),
        Material::with_texture_and_specular(Color::WHITE, ground_checker, Color::rgb(30, 30, 30), 8.0),
    );

    // Glossy checker cube.
    scene.object(
        Mesh::cube(2.0),
        Transform::new(
            Vec3::new(-2.8, 1.0, 0.2),
            Vec3::new(0.0, 0.55, 0.0),
            Vec3::ONE,
        ),
        Material::with_texture_and_specular(Color::WHITE, cube_checker, Color::rgb(220, 220, 225), 48.0),
    );

    // Satin orange tetrahedron.
    let tetra = Mesh::from_triangles(&[
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(1.0, -1.0, -1.0)),
        (Vec3::new(-1.0, -1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(1.0, -1.0, -1.0)),
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, -1.0, 1.0)),
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, -1.0, -1.0), Vec3::new(-1.0, 1.0, -1.0)),
    ]);
    scene.object(
        tetra,
        Transform::new(
            Vec3::new(2.8, 1.0, 0.8),
            Vec3::new(0.15, 0.9, 0.0),
            Vec3::ONE,
        ),
        Material::with_specular(Color::rgb(235, 130, 42), Color::rgb(180, 160, 140), 24.0),
    );

    // Floating cyan sign (correct outward +Z CCW winding).
    let sign = Mesh::new(
        vec![
            MeshVertex::new(Vec3::new(-1.4, -1.4, 0.0), Vec3::Z, Vec2::new(0.0, 1.0), Color::rgb(75, 200, 255)),
            MeshVertex::new(Vec3::new(1.4, -1.4, 0.0), Vec3::Z, Vec2::new(1.0, 1.0), Color::rgb(75, 200, 255)),
            MeshVertex::new(Vec3::new(1.4, 1.4, 0.0), Vec3::Z, Vec2::new(1.0, 0.0), Color::rgb(75, 200, 255)),
            MeshVertex::new(Vec3::new(-1.4, 1.4, 0.0), Vec3::Z, Vec2::new(0.0, 0.0), Color::rgb(75, 200, 255)),
        ],
        IndexBuffer::from_slice(&[0, 1, 2, 0, 2, 3]),
    );
    scene.object(
        sign,
        Transform::new(
            Vec3::new(0.0, 2.3, -1.2),
            Vec3::new(0.0, 0.15, 0.0),
            Vec3::ONE,
        ),
        Material::with_specular(Color::WHITE, Color::rgb(130, 150, 170), 16.0),
    );

    let camera = Camera::new(
        Vec3::new(2.5, 4.8, 10.5),
        Vec3::new(0.0, 0.8, 0.0),
        Vec3::Y,
        52.0_f32.to_radians(),
        0.1,
        100.0,
    );

    // Warm overhead directional sunlight angled from upper-left-front.
    let light = DirectionalLight::new(
        Vec3::new(-0.55, -0.78, -0.35),
        Color::rgb(52, 58, 72),    // cool ambient fill in shadows
        Color::rgb(255, 245, 228), // warm key diffuse
        Color::rgb(255, 250, 240), // specular highlight color
    );

    let mut shadow_map = ShadowMap::from_directional_light(
        SHADOW_RES,
        SHADOW_RES,
        &light,
        Vec3::new(0.0, 0.5, 0.0),
        10.0,
        18.0,
        1.0,
        40.0,
    )?;

    let timer = Timer::start();
    let submitted = scene.draw_lit_with_shadows(&mut fb, &mut depth, &camera, &light, &mut shadow_map);
    let ms = timer.elapsed_ms();

    let out_img = "out/phase11_1_shaded.ppm";
    let out_sm = "out/phase11_1_shadow_map.ppm";
    save_ppm(&fb, out_img)?;
    save_shadow_map_ppm(&shadow_map, out_sm)?;

    println!(
        "Phase 11.1 rendered {submitted} triangles at {WIDTH}x{HEIGHT} (shadow map {SHADOW_RES}x{SHADOW_RES}) in {ms:.1} ms"
    );
    println!("  Shaded frame: {out_img}");
    println!("  Shadow map:   {out_sm}");

    Ok(())
}
