//! End-to-end test: CPU renderer shadow artifacts at floor diagonal edge.
//!
//! Renders a blue cube on a grey floor with directional lighting and shadows,
//! then examines pixels along the floor's shared diagonal edge for
//! inconsistencies between adjacent triangles.
//!
//! Run with:
//!   cargo run --release --example shadow_edge_test

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec3, Vec4};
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

fn build_scene() -> (Scene, Camera, DirectionalLight, ShadowMap) {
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

    let shadow_map = ShadowMap::from_directional_light(
        SHADOW_RES,
        SHADOW_RES,
        &light,
        Vec3::new(0.0, 0.5, 0.0),
        12.0,
        20.0,
        1.0,
        40.0,
    ).expect("shadow map");

    (scene, camera, light, shadow_map)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

    fb.clear(Color::BLACK);
    depth.clear();

    let (mut scene, camera, light, mut shadow_map) = build_scene();

    // Project floor corners to find the diagonal edge in screen space.
    let aspect = WIDTH as f32 / HEIGHT as f32;
    let view_proj = camera.view_projection(aspect);

    let h = 10.0f32;
    let corners = [
        Vec3::new(-h, 0.0, -h), // v0
        Vec3::new(-h, 0.0, h),  // v1
        Vec3::new(h, 0.0, h),   // v2
        Vec3::new(h, 0.0, -h),  // v3
    ];

    let mut screen_corners = [(0i32, 0i32); 4];
    for (i, &corner) in corners.iter().enumerate() {
        let clip = view_proj * Vec4::from_point(corner);
        if clip.w == 0.0 {
            continue;
        }
        let inv_w = 1.0 / clip.w;
        let ndc_x = clip.x * inv_w;
        let ndc_y = clip.y * inv_w;
        let sx = ((ndc_x + 1.0) * 0.5 * WIDTH as f32).round() as i32;
        let sy = ((1.0 - ndc_y) * 0.5 * HEIGHT as f32).round() as i32;
        screen_corners[i] = (sx, sy);
    }

    // Render the scene
    let submitted = scene.draw_lit_with_shadows(&mut fb, &mut depth, &camera, &light, &mut shadow_map);
    println!("Rendered {} triangles", submitted);

    save_ppm(&fb, "out/shadow_edge_test.ppm")?;
    println!("Saved to out/shadow_edge_test.ppm");

    // Analyze pixels along the diagonal edge (v0 to v2).
    // The diagonal is the shared edge between the two floor triangles.
    let (x0, y0) = screen_corners[0];
    let (x2, y2) = screen_corners[2];

    println!(
        "Diagonal edge: ({}, {}) to ({}, {})",
        x0, y0, x2, y2
    );

    // Sample points along the diagonal and check for brightness discontinuities.
    // An artifact = sudden brightness change between adjacent pixels on the edge.
    let mut artifacts = 0;
    let mut prev_brightness: Option<u32> = None;
    let steps = 50;

    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = (x0 as f32 + (x2 as f32 - x0 as f32) * t) as i32;
        let y = (y0 as f32 + (y2 as f32 - y0 as f32) * t) as i32;

        if x >= 0 && x < WIDTH as i32 && y >= 0 && y < HEIGHT as i32 {
            // Check a small neighborhood around the edge point
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let px = x + dx;
                    let py = y + dy;
                    if px >= 0 && px < WIDTH as i32 && py >= 0 && py < HEIGHT as i32 {
                        let row = fb.row(py as usize).unwrap();
                        let packed = row[px as usize];
                        if packed == 0 {
                            continue; // background
                        }
                        let (r, g, b) = unpack_argb(packed);
                        let br = brightness(r, g, b);

                        if let Some(prev) = prev_brightness {
                            let diff = if br > prev { br - prev } else { prev - br };
                            if diff > 60 {
                                artifacts += 1;
                                if artifacts <= 10 {
                                    println!(
                                        "  Edge brightness jump at ({}, {}): {} -> {} (diff={})",
                                        px, py, prev, br, diff
                                    );
                                }
                            }
                        }
                        prev_brightness = Some(br);
                    }
                }
            }
        }
    }

    println!("\nEdge analysis:");
    println!("  Brightness jumps > 60 along diagonal edge: {}", artifacts);

    if artifacts == 0 {
        println!("OK: No brightness discontinuities at floor diagonal edge.");
    } else {
        println!("ISSUE: {} brightness discontinuities found at diagonal edge.", artifacts);
    }

    // Also save a comparison: render without shadows for reference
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
    scene_ns.object(
        Mesh::cube(2.0),
        Transform::translation(Vec3::new(0.0, 1.0, 0.0)),
        Material::new(Color::rgb(0, 0, 255)),
    );
    scene_ns.draw(&mut fb_ns, &mut depth_ns, &camera);
    save_ppm(&fb_ns, "out/shadow_edge_test_noshadows.ppm")?;

    // Differential: find pixels that are bright without shadows but dark with shadows
    // on the floor (not the cube). These are potential shadow artifacts.
    let mut diff_artifacts = 0;
    for y in 0..HEIGHT {
        let row_ns = fb_ns.row(y).unwrap();
        let row_ws = fb.row(y).unwrap();
        for x in 0..WIDTH {
            let (rn, gn, bn) = unpack_argb(row_ns[x]);
            let (rs, gs, bs) = unpack_argb(row_ws[x]);

            // Skip background
            let ns_bright = brightness(rn, gn, bn);
            if ns_bright < 50 {
                continue;
            }

            // Floor pixels without shadows should be around brightness 128 (base albedo)
            // With shadows, lit floor should be around brightness 115 (slightly darker due to lighting)
            // Shadowed floor should be around brightness 21 (just ambient)
            let ws_bright = brightness(rs, gs, bs);
            let diff = if ns_bright > ws_bright { ns_bright - ws_bright } else { 0 };

            // Significant darkening = shadow (expected from cube) or artifact
            if diff > 80 {
                diff_artifacts += 1;
            }
        }
    }

    println!("\nDifferential analysis:");
    println!("  Pixels darkened by >80 (shadow or artifact): {}", diff_artifacts);

    Ok(())
}
