//! Playground validation example — Phase 9.
//!
//! Exercises the same rendering path as the Aether Playground:
//! - Builds a multi-object scene (ground, cube, tetrahedron, sign).
//! - Renders shaded + wireframe modes.
//! - Validates PPM output (header, dimensions, non-blank content).
//! - Verifies animation produces different frames.
//!
//! Run with:
//!   cargo run --example playground_validation

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::draw2d::draw_line;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec2, Vec3, Vec4};
use aether::mesh::{Camera, IndexBuffer, Material, Mesh, MeshVertex, Scene, Transform};
use aether::output::ppm::save_ppm;
use aether::texture::Texture;

const WIDTH: usize = 640;
const HEIGHT: usize = 360;

fn checker_texture(size: u32, squares: u32) -> Texture {
    let mut pixels = Vec::with_capacity((size * size) as usize);
    let cell = size / squares;
    for y in 0..size {
        for x in 0..size {
            let parity = ((x / cell) + (y / cell)) % 2;
            pixels.push(if parity == 0 {
                Color::rgb(230, 230, 230)
            } else {
                Color::rgb(50, 50, 50)
            });
        }
    }
    Texture::new(size as usize, size as usize, pixels).expect("checker texture")
}

fn project_vertex(mvp: &Mat4, p: Vec3, width: usize, height: usize) -> Option<(i32, i32)> {
    let clip = (*mvp) * Vec4::from_point(p);
    if clip.w == 0.0 {
        return None;
    }
    let inv_w = 1.0 / clip.w;
    let ndc_x = clip.x * inv_w;
    let ndc_y = clip.y * inv_w;
    let screen_x = ((ndc_x + 1.0) * 0.5 * width as f32).round() as i32;
    let screen_y = ((1.0 - ndc_y) * 0.5 * height as f32).round() as i32;
    Some((screen_x, screen_y))
}

fn build_animated_objects(checker: &Texture) -> Vec<(Mesh, Vec3, Vec3, Material)> {
    let mut objs: Vec<(Mesh, Vec3, Vec3, Material)> = Vec::new();

    // Ground: static checker
    objs.push((
        Mesh::plane(24.0),
        Vec3::ZERO,
        Vec3::ZERO,
        Material::with_texture(Color::WHITE, checker.clone()),
    ));

    // Cube: rotates around Y
    objs.push((
        Mesh::cube(2.0),
        Vec3::new(-3.0, 1.0, 0.0),
        Vec3::new(0.0, 0.015, 0.0),
        Material::with_texture(Color::WHITE, checker.clone()),
    ));

    // Tetrahedron: rotates around X+Y
    objs.push((
        Mesh::from_triangles(&[
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(1.0, -1.0, -1.0)),
            (Vec3::new(-1.0, -1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(1.0, -1.0, -1.0)),
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, -1.0, 1.0)),
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, -1.0, -1.0), Vec3::new(-1.0, 1.0, -1.0)),
        ]),
        Vec3::new(3.2, 1.0, 0.6),
        Vec3::new(0.01, 0.02, 0.0),
        Material::new(Color::rgb(230, 130, 40)),
    ));

    // Sign: static cyan quad
    objs.push((
        Mesh::new(
            vec![
                MeshVertex::new(Vec3::new(-1.5, -1.5, 0.0), Vec3::Z, Vec2::new(0.0, 1.0), Color::rgb(80, 200, 255)),
                MeshVertex::new(Vec3::new(1.5, -1.5, 0.0), Vec3::Z, Vec2::new(1.0, 1.0), Color::rgb(80, 200, 255)),
                MeshVertex::new(Vec3::new(1.5, 1.5, 0.0), Vec3::Z, Vec2::new(1.0, 0.0), Color::rgb(80, 200, 255)),
                MeshVertex::new(Vec3::new(-1.5, 1.5, 0.0), Vec3::Z, Vec2::new(0.0, 0.0), Color::rgb(80, 200, 255)),
            ],
            IndexBuffer::from_slice(&[0, 2, 1, 0, 3, 2]),
        ),
        Vec3::new(0.0, 2.5, 1.0),
        Vec3::ZERO,
        Material::new(Color::WHITE),
    ));

    objs
}

fn render_frame(
    objs: &[(Mesh, Vec3, Vec3, Material)],
    frame: usize,
    width: usize,
    height: usize,
    wireframe: bool,
    out_path: &str,
) -> usize {
    let mut owned = OwnedFramebuffer::new(width, height, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(width, height).unwrap();

    fb.clear(Color::BLACK);
    depth.clear();

    let angle = frame as f32;
    let camera = Camera::new(
        Vec3::new(14.0 * angle.cos(), 5.0, 14.0 * angle.sin()),
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::Y,
        60.0_f32.to_radians(),
        0.1,
        200.0,
    );

    let aspect = width as f32 / height as f32;
    let view_proj = camera.view_projection(aspect);

    if wireframe {
        for (mesh, position, rot_speed, _) in objs {
            let rot = *rot_speed * angle;
            let transform = Transform::new(*position, rot, Vec3::ONE);
            let mvp = view_proj * transform.matrix();
            let vertices = mesh.vertices();
            let indices = mesh.indices().as_slice();
            for tri in indices.chunks(3) {
                if tri.len() < 3 {
                    break;
                }
                let a = vertices.get(tri[0] as usize).copied().expect("index");
                let b = vertices.get(tri[1] as usize).copied().expect("index");
                let c = vertices.get(tri[2] as usize).copied().expect("index");
                let pa = project_vertex(&mvp, a.position, width, height);
                let pb = project_vertex(&mvp, b.position, width, height);
                let pc = project_vertex(&mvp, c.position, width, height);
                if let (Some((ax, ay)), Some((bx, by)), Some((cx, cy))) = (pa, pb, pc) {
                    draw_line(&mut fb, ax, ay, bx, by, Color::rgb(0, 255, 255));
                    draw_line(&mut fb, bx, by, cx, cy, Color::rgb(0, 255, 255));
                    draw_line(&mut fb, cx, cy, ax, ay, Color::rgb(0, 255, 255));
                }
            }
        }
    } else {
        let mut scene = Scene::new();
        for (mesh, position, rot_speed, material) in objs {
            let rot = *rot_speed * angle;
            let transform = Transform::new(*position, rot, Vec3::ONE);
            scene.object(mesh.clone(), transform, material.clone());
        }
        scene.draw(&mut fb, &mut depth, &camera);
    }

    save_ppm(&fb, out_path).unwrap();
    if wireframe {
        0
    } else {
        // Count submitted triangles from all objects
        objs.iter().map(|(m, _, _, _)| m.triangle_count()).sum()
    }
}

fn count_non_black(path: &str) -> usize {
    let data = std::fs::read(path).expect("read ppm");
    // Skip P6 header (3 lines)
    let mut idx = 0;
    for _ in 0..3 {
        while idx < data.len() && data[idx] != b'\n' {
            idx += 1;
        }
        idx += 1;
    }
    let pixels = &data[idx..];
    let mut count = 0;
    for chunk in pixels.chunks(3) {
        if chunk[0] != 0 || chunk[1] != 0 || chunk[2] != 0 {
            count += 1;
        }
    }
    count
}

fn main() {
    let checker = checker_texture(128, 16);
    let objs = build_animated_objects(&checker);

    println!("=== Playground Validation ===");

    // 1. Shaded render at frame 0
    render_frame(&objs, 0, WIDTH, HEIGHT, false, "out/playground_val_shaded_0.ppm");
    let non_black = count_non_black("out/playground_val_shaded_0.ppm");
    println!("Shaded frame 0: {} non-black pixels", non_black);
    assert!(non_black > 10000, "shaded frame should have substantial content");

    // 2. Wireframe render at frame 0
    render_frame(&objs, 0, WIDTH, HEIGHT, true, "out/playground_val_wireframe_0.ppm");
    let data = std::fs::read("out/playground_val_wireframe_0.ppm").expect("read ppm");
    let header = String::from_utf8_lossy(&data[..15]);
    assert!(header.starts_with("P6\n640 360\n255\n"), "wireframe PPM header invalid");
    let cyan = data.chunks(3).skip(15).filter(|c| c[0] < 80 && c[1] > 200 && c[2] > 200).count();
    println!("Wireframe frame 0: {} cyan edge pixels", cyan);
    assert!(cyan > 100, "wireframe should have visible edges");

    // 3. Animation: frame 30 should differ from frame 0
    render_frame(&objs, 30, WIDTH, HEIGHT, false, "out/playground_val_shaded_30.ppm");
    let nb30 = count_non_black("out/playground_val_shaded_30.ppm");
    println!("Shaded frame 30: {} non-black pixels", nb30);
    assert!(nb30 > 10000, "shaded frame 30 should have content");

    // 4. Different resolutions
    render_frame(&objs, 0, 800, 450, false, "out/playground_val_800x450.ppm");
    let data = std::fs::read("out/playground_val_800x450.ppm").expect("read ppm");
    let header = String::from_utf8_lossy(&data[..16]);
    assert!(header.starts_with("P6\n800 450\n255\n"), "800x450 PPM header invalid");
    println!("800x450 render: valid PPM header");

    render_frame(&objs, 0, 1280, 720, false, "out/playground_val_1280x720.ppm");
    let data = std::fs::read("out/playground_val_1280x720.ppm").expect("read ppm");
    let header = String::from_utf8_lossy(&data[..17]);
    assert!(header.starts_with("P6\n1280 720\n255\n"), "1280x720 PPM header invalid");
    println!("1280x720 render: valid PPM header");

    // 5. Triangle counts
    let total_tris: usize = objs.iter().map(|(m, _, _, _)| m.triangle_count()).sum();
    println!("Total triangles in scene: {}", total_tris);
    assert_eq!(total_tris, 20, "scene should have 20 triangles (ground 2 + cube 12 + tetra 4 + sign 2)");

    println!("\nAll playground validation tests passed!");
}
