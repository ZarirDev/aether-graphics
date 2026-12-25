//! Test: detect isolated dark pixels on the floor (true shadow artifacts).
//!
//! Renders a blue cube on a grey floor with shadows. Then finds pixels on the
//! floor that are dark but surrounded by bright pixels — these are isolated
//! shadow artifacts, not part of the cube's legitimate shadow region.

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

    // Project floor corners to find the diagonal edge in screen space.
    let aspect = WIDTH as f32 / HEIGHT as f32;
    let view_proj = camera.view_projection(aspect);

    let h = 10.0f32;
    let v0 = Vec3::new(-h, 0.0, -h);
    let v2 = Vec3::new(h, 0.0, h);

    let clip0 = view_proj * Vec4::from_point(v0);
    let clip2 = view_proj * Vec4::from_point(v2);
    let inv_w0 = 1.0 / clip0.w;
    let inv_w2 = 1.0 / clip2.w;
    let x0 = ((clip0.x * inv_w0 + 1.0) * 0.5 * WIDTH as f32).round() as i32;
    let y0 = ((1.0 - clip0.y * inv_w0) * 0.5 * HEIGHT as f32).round() as i32;
    let x2 = ((clip2.x * inv_w2 + 1.0) * 0.5 * WIDTH as f32).round() as i32;
    let y2 = ((1.0 - clip2.y * inv_w2) * 0.5 * HEIGHT as f32).round() as i32;

    println!(
        "Diagonal edge on screen: ({}, {}) to ({}, {})",
        x0, y0, x2, y2
    );

    // ── Render with shadows ──
    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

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
    )?;

    let submitted = scene.draw_lit_with_shadows(&mut fb, &mut depth, &camera, &light, &mut shadow_map);
    println!("Rendered {} triangles", submitted);

    save_ppm(&fb, "out/isolated_artifact_test.ppm")?;

    // Build a brightness grid
    let mut grid: Vec<Vec<u32>> = Vec::new();
    for y in 0..HEIGHT {
        let row = fb.row(y).unwrap();
        let mut row_bright = Vec::new();
        for x in 0..WIDTH {
            let packed = row[x];
            if packed == 0 {
                row_bright.push(0); // background
            } else {
                let (r, g, b) = unpack_argb(packed);
                row_bright.push(brightness(r, g, b));
            }
        }
        grid.push(row_bright);
    }

    // Find isolated dark pixels: dark pixel with all 8 neighbors bright
    // Dark = brightness < 80, Bright = brightness > 100
    let mut isolated_dark = 0;
    let mut isolated_pixels: Vec<(i32, i32, u32)> = Vec::new();

    for y in 1..(HEIGHT - 1) {
        for x in 1..(WIDTH - 1) {
            let center = grid[y][x];
            if center == 0 || center >= 80 {
                continue; // background or not dark
            }

            // Check all 8 neighbors
            let mut all_neighbors_bright = true;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nb = grid[y + dy as usize][x + dx as usize];
                    if nb == 0 || nb <= 100 {
                        all_neighbors_bright = false;
                        break;
                    }
                }
                if !all_neighbors_bright {
                    break;
                }
            }

            if all_neighbors_bright {
                isolated_dark += 1;
                if isolated_pixels.len() < 20 {
                    isolated_pixels.push((x as i32, y as i32, center));
                }
            }
        }
    }

    println!("\nIsolated dark pixel analysis:");
    println!("  Isolated dark pixels (dark with all bright neighbors): {}", isolated_dark);
    for (x, y, br) in &isolated_pixels {
        println!("  Isolated dark at ({}, {}): brightness={}", x, y, br);
    }

    // Check for dark pixels near the diagonal edge that are isolated
    let mut edge_dark = 0;
    let steps = 100;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = (x0 as f32 + (x2 as f32 - x0 as f32) * t) as i32;
        let y = (y0 as f32 + (y2 as f32 - y0 as f32) * t) as i32;

        if x >= 2 && x < WIDTH as i32 - 2 && y >= 2 && y < HEIGHT as i32 {
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let px = x + dx;
                    let py = y + dy;
                    if px < WIDTH as i32 && py < HEIGHT as i32 {
                        let br = grid[py as usize][px as usize];
                        if br > 0 && br < 80 {
                            // Check if this dark pixel has bright neighbors (isolated artifact)
                            let mut isolated = true;
                            for ddy in -1..=1 {
                                for ddx in -1..=1 {
                                    if ddx == 0 && ddy == 0 {
                                        continue;
                                    }
                                    let npx = px + ddx;
                                    let npy = py + ddy;
                                    if npx >= 0 && npx < WIDTH as i32 && npy >= 0 && npy < HEIGHT as i32 {
                                        let nbr = grid[npy as usize][npx as usize];
                                        if nbr == 0 || nbr <= 100 {
                                            isolated = false;
                                        }
                                    }
                                }
                            }
                            if isolated {
                                edge_dark += 1;
                                if edge_dark <= 10 {
                                    println!("  Isolated dark on diagonal edge at ({}, {}): brightness={}", px, py, br);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    println!("  Isolated dark pixels on diagonal edge: {}", edge_dark);

    if isolated_dark == 0 && edge_dark == 0 {
        println!("\nOK: No isolated shadow artifacts found.");
    } else {
        println!("\nISSUE: {} isolated shadow artifacts found.", isolated_dark + edge_dark);
    }

    Ok(())
}
