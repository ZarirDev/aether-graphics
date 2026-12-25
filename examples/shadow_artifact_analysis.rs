//! Targeted analysis of shadow artifacts at the floor's shared diagonal edge.
//!
//! Renders a blue cube on a grey floor with a camera looking down at the floor,
//! then examines pixels along the floor's diagonal for inconsistencies.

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

fn build_scene(camera: Camera, light: DirectionalLight) -> (Scene, Camera, DirectionalLight, ShadowMap) {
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

fn unpack_argb(packed: u32) -> (u8, u8, u8) {
    let r = ((packed >> 16) & 0xFF) as u8;
    let g = ((packed >> 8) & 0xFF) as u8;
    let b = (packed & 0xFF) as u8;
    (r, g, b)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

    fb.clear(Color::BLACK);
    depth.clear();

    let camera = Camera::new(
        Vec3::new(0.0, 6.0, 8.0),
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::Y,
        55.0_f32.to_radians(),
        0.1,
        100.0,
    );

    let light = DirectionalLight::new(
        Vec3::new(-0.5, -1.0, -0.5),
        Color::rgb(40, 40, 50),
        Color::rgb(255, 240, 220),
        Color::rgb(255, 255, 255),
    );

    let (mut scene, camera, light, mut shadow_map) = build_scene(camera, light);

    // Build MVP to project floor corners to screen space
    let aspect = WIDTH as f32 / HEIGHT as f32;
    let view_proj = camera.view_projection(aspect);

    // Floor corners (plane is 20x20 at y=0, centered at origin)
    let h = 10.0f32;
    let corners = [
        Vec3::new(-h, 0.0, -h), // v0
        Vec3::new(-h, 0.0, h),  // v1
        Vec3::new(h, 0.0, h),   // v2
        Vec3::new(h, 0.0, -h),  // v3
    ];

    println!("Floor diagonal edge: v0=(-10,0,-10) to v2=(10,0,10)");

    let mut screen_corners = [(0i32, 0i32); 4];
    for (i, &corner) in corners.iter().enumerate() {
        let clip = view_proj * Vec4::from_point(corner);
        if clip.w == 0.0 {
            println!("  v{}: behind camera", i);
            continue;
        }
        let inv_w = 1.0 / clip.w;
        let ndc_x = clip.x * inv_w;
        let ndc_y = clip.y * inv_w;
        let sx = ((ndc_x + 1.0) * 0.5 * WIDTH as f32).round() as i32;
        let sy = ((1.0 - ndc_y) * 0.5 * HEIGHT as f32).round() as i32;
        screen_corners[i] = (sx, sy);
        println!("  v{}: screen=({}, {}), ndc=({:.4}, {:.4})", i, sx, sy, ndc_x, ndc_y);
    }

    // Submit the scene
    let submitted = scene.draw_lit_with_shadows(&mut fb, &mut depth, &camera, &light, &mut shadow_map);
    println!("\nRendered {} triangles", submitted);

    // Save the full frame
    save_ppm(&fb, "out/shadow_artifact_analysis.ppm")?;
    println!("Saved full frame to out/shadow_artifact_analysis.ppm");

    // Analyze pixels along the diagonal edge (v0 to v2)
    let (x0, y0) = screen_corners[0];
    let (x2, y2) = screen_corners[2];

    println!("\nAnalyzing pixels along diagonal edge from ({}, {}) to ({}, {}):", x0, y0, x2, y2);

    let mut dark_artifacts = 0;
    let mut total_checked = 0;
    let steps = 40;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = (x0 as f32 + (x2 as f32 - x0 as f32) * t) as i32;
        let y = (y0 as f32 + (y2 as f32 - y0 as f32) * t) as i32;

        if x >= 0 && x < WIDTH as i32 && y >= 0 && y < HEIGHT as i32 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let px = x + dx;
                    let py = y + dy;
                    if px >= 0 && px < WIDTH as i32 && py >= 0 && py < HEIGHT as i32 {
                        let row = fb.row(py as usize).unwrap();
                        let packed = row[px as usize];
                        let (r, g, b) = unpack_argb(packed);
                        let brightness = (r as u32 + g as u32 + b as u32) / 3;
                        total_checked += 1;
                        // Floor grey is 128. Dark artifact = significantly darker
                        if brightness < 100 {
                            dark_artifacts += 1;
                            println!("  Dark pixel at ({}, {}): RGB=({}, {}, {})", px, py, r, g, b);
                        }
                    }
                }
            }
        }
    }

    println!("\nChecked {} pixels along diagonal, found {} dark (<100)", total_checked, dark_artifacts);

    if dark_artifacts > 0 {
        println!("ARTIFACTS DETECTED at floor diagonal edge!");
    } else {
        println!("No dark artifacts found along diagonal edge.");
    }

    // Also check: are there isolated dark pixels on the floor that aren't
    // part of the cube's shadow? Check a grid of floor pixels.
    println!("\nScanning floor region for isolated dark pixels...");
    let mut isolated_dark = 0;
    for y in HEIGHT/3..HEIGHT*2/3 {
        for x in WIDTH/4..WIDTH*3/4 {
            let row = fb.row(y).unwrap();
            let packed = row[x];
            let (r, g, b) = unpack_argb(packed);
            let brightness = (r as u32 + g as u32 + b as u32) / 3;
            if brightness < 80 {
                isolated_dark += 1;
            }
        }
    }
    println!("Dark pixels in floor region: {}", isolated_dark);

    Ok(())
}
