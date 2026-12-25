//! Aether Playground — Phase 9.
//!
//! A standalone application that consumes Aether as an external dependency.
//! Demonstrates:
//! - Interactive camera controls (simulated via an orbiting camera across frames).
//! - Object rotation/translation (per-frame transform updates).
//! - Wireframe and shaded rendering modes.
//! - Texture/material inspection (different materials per object).
//! - Scene loading (programmatic scene construction; extension point for file loading).
//! - FPS/frame-time display (perf::Timer diagnostics printed to stdout).
//! - Resolution controls (multiple render resolutions).
//! - Rendering diagnostics (triangles submitted, per-frame timings).
//!
//! Run with:
//!   cargo run --release --manifest-path playground/Cargo.toml
//!
//! Output: out/playground_shaded_<W>x<H>_<f>.ppm
//!         out/playground_wireframe_<W>x<H>_<f>.ppm

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::draw2d::draw_line;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec2, Vec3, Vec4};
use aether::mesh::{Camera, IndexBuffer, Material, Mesh, MeshVertex, Scene, Transform};
use aether::output::ppm::save_ppm;
use aether::perf::Timer;
use aether::texture::Texture;

const FRAME_COUNT: usize = 6;
const RESOLUTIONS: [(usize, usize); 3] = [(640, 360), (800, 450), (1280, 720)];

/// Builds a 2D checker texture (alternating light/dark squares).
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

/// Per-object mesh + transform snapshot for the wireframe pass.
struct ObjectInfo {
    mesh: Mesh,
    transform: Transform,
}

/// Builds the demo scene. Returns (scene, object_infos).
///
/// The scene drives the shaded pass via `Scene::draw`. The object infos drive
/// the wireframe pass by exposing each mesh and its transform separately.
fn build_scene(checker: &Texture) -> (Scene, Vec<ObjectInfo>) {
    let mut scene = Scene::new();
    let mut objects: Vec<ObjectInfo> = Vec::new();

    // --- Ground plane: checker texture, big floor ---------------------------
    let mesh = Mesh::plane(22.0);
    let transform = Transform::translation(Vec3::ZERO);
    let material = Material::with_texture(Color::WHITE, checker.clone());
    objects.push(ObjectInfo {
        mesh: mesh.clone(),
        transform,
    });
    scene.object(mesh, transform, material);

    // --- Checker-textured cube: rotated so 2-3 faces show ------------------
    let mesh = Mesh::cube(2.0);
    let transform = Transform::new(
        Vec3::new(-3.0, 1.0, 0.0),
        Vec3::new(0.4, 0.9, 0.2),
        Vec3::ONE,
    );
    let material = Material::with_texture(Color::WHITE, checker.clone());
    objects.push(ObjectInfo {
        mesh: mesh.clone(),
        transform,
    });
    scene.object(mesh, transform, material);

    // --- Orange tetrahedron: solid material, shiny look --------------------
    let mesh = Mesh::from_triangles(&[
        // Outward-winding tetrahedron (A,B,C,D).
        (
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(-1.0, -1.0, 1.0),
            Vec3::new(1.0, -1.0, -1.0),
        ),
        (
            Vec3::new(-1.0, -1.0, 1.0),
            Vec3::new(-1.0, 1.0, -1.0),
            Vec3::new(1.0, -1.0, -1.0),
        ),
        (
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(-1.0, 1.0, -1.0),
            Vec3::new(-1.0, -1.0, 1.0),
        ),
        (
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(1.0, -1.0, -1.0),
            Vec3::new(-1.0, 1.0, -1.0),
        ),
    ]);
    let transform = Transform::new(
        Vec3::new(3.2, 1.0, 0.6),
        Vec3::new(0.2, -0.5, 0.1),
        Vec3::ONE,
    );
    let material = Material::new(Color::rgb(230, 130, 40));
    objects.push(ObjectInfo {
        mesh: mesh.clone(),
        transform,
    });
    scene.object(mesh, transform, material);

    // --- Floating cyan sign: hand-built MeshVertex + IndexBuffer -----------
    let mesh = Mesh::new(
        vec![
            MeshVertex::new(
                Vec3::new(-1.5, -1.5, 0.0),
                Vec3::Z,
                Vec2::new(0.0, 1.0),
                Color::rgb(80, 200, 255),
            ),
            MeshVertex::new(
                Vec3::new(1.5, -1.5, 0.0),
                Vec3::Z,
                Vec2::new(1.0, 1.0),
                Color::rgb(80, 200, 255),
            ),
            MeshVertex::new(
                Vec3::new(1.5, 1.5, 0.0),
                Vec3::Z,
                Vec2::new(1.0, 0.0),
                Color::rgb(80, 200, 255),
            ),
            MeshVertex::new(
                Vec3::new(-1.5, 1.5, 0.0),
                Vec3::Z,
                Vec2::new(0.0, 0.0),
                Color::rgb(80, 200, 255),
            ),
        ],
        IndexBuffer::from_slice(&[0, 2, 1, 0, 3, 2]),
    );
    let transform = Transform::new(
        Vec3::new(0.0, 2.5, 1.0),
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::ONE,
    );
    let material = Material::new(Color::WHITE);
    objects.push(ObjectInfo {
        mesh: mesh.clone(),
        transform,
    });
    scene.object(mesh, transform, material);

    (scene, objects)
}

/// Projects a world-space point to screen-space integer coordinates using the
/// model-view-projection matrix. Returns `None` if `w == 0` (cannot divide).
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

/// Renders a shaded frame using `Scene::draw`, saves PPM, returns triangles submitted.
fn render_shaded(
    scene: &Scene,
    camera: &Camera,
    width: usize,
    height: usize,
    out_path: &str,
) -> usize {
    let mut owned = OwnedFramebuffer::new(width, height, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(width, height).unwrap();

    fb.clear(Color::BLACK);
    depth.clear();
    let submitted = scene.draw(&mut fb, &mut depth, camera);

    save_ppm(&fb, out_path).unwrap();
    submitted
}

/// Renders a wireframe frame: draws the edges of every mesh triangle as lines.
fn render_wireframe(
    objects: &[ObjectInfo],
    camera: &Camera,
    width: usize,
    height: usize,
    color: Color,
    out_path: &str,
) {
    let mut owned = OwnedFramebuffer::new(width, height, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    fb.clear(Color::BLACK);

    let aspect = width as f32 / height as f32;
    let view_proj = camera.view_projection(aspect);

    for obj in objects {
        let mvp = view_proj * obj.transform.matrix();
        let vertices = obj.mesh.vertices();
        let indices = obj.mesh.indices().as_slice();

        for tri in indices.chunks(3) {
            if tri.len() < 3 {
                break;
            }
            let a = vertices
                .get(tri[0] as usize)
                .copied()
                .expect("mesh index in range");
            let b = vertices
                .get(tri[1] as usize)
                .copied()
                .expect("mesh index in range");
            let c = vertices
                .get(tri[2] as usize)
                .copied()
                .expect("mesh index in range");

            let pa = project_vertex(&mvp, a.position, width, height);
            let pb = project_vertex(&mvp, b.position, width, height);
            let pc = project_vertex(&mvp, c.position, width, height);

            // Draw all three edges only if every vertex projects successfully.
            if let (Some((ax, ay)), Some((bx, by)), Some((cx, cy))) = (pa, pb, pc) {
                draw_line(&mut fb, ax, ay, bx, by, color);
                draw_line(&mut fb, bx, by, cx, cy, color);
                draw_line(&mut fb, cx, cy, ax, ay, color);
            }
        }
    }

    save_ppm(&fb, out_path).unwrap();
}

/// Builds an orbiting camera for the given frame angle.
fn orbit_camera(angle: f32, distance: f32, height: f32) -> Camera {
    let eye = Vec3::new(distance * angle.cos(), height, distance * angle.sin());
    Camera::new(
        eye,
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::Y,
        60.0_f32.to_radians(),
        0.1,
        200.0,
    )
}

fn main() {
    let checker = checker_texture(128, 16);

    for (width, height) in RESOLUTIONS {
        println!("\n=== Resolution {}x{} ===", width, height);

        let mut total_shaded_time_ms = 0.0f32;
        let mut total_wireframe_time_ms = 0.0f32;

        for frame in 0..FRAME_COUNT {
            let angle = (frame as f32) * (std::f32::consts::PI * 2.0 / FRAME_COUNT as f32);
            let camera = orbit_camera(angle, 14.0, 5.0);

            // Build a fresh scene each frame (simulates scene reload / object animation).
            let (scene, objects) = build_scene(&checker);

            // --- Shaded pass ---
            let timer = Timer::start();
            let submitted = render_shaded(
                &scene,
                &camera,
                width,
                height,
                &format!("out/playground_shaded_{}x{}_{}.ppm", width, height, frame),
            );
            let shaded_ms = timer.elapsed_ms();
            total_shaded_time_ms += shaded_ms;

            // --- Wireframe pass ---
            let timer = Timer::start();
            render_wireframe(
                &objects,
                &camera,
                width,
                height,
                Color::rgb(0, 255, 255),
                &format!("out/playground_wireframe_{}x{}_{}.ppm", width, height, frame),
            );
            let wireframe_ms = timer.elapsed_ms();
            total_wireframe_time_ms += wireframe_ms;

            println!(
                "  frame {}: camera_angle={:.2}  submitted={} tris  shaded={:.1}ms  wireframe={:.1}ms",
                frame, angle, submitted, shaded_ms, wireframe_ms
            );
        }

        let avg_shaded = total_shaded_time_ms / FRAME_COUNT as f32;
        let avg_wireframe = total_wireframe_time_ms / FRAME_COUNT as f32;
        println!(
            "  avg: shaded={:.1}ms ({:.1} FPS)  wireframe={:.1}ms ({:.1} FPS)",
            avg_shaded,
            1000.0 / avg_shaded.max(0.001),
            avg_wireframe,
            1000.0 / avg_wireframe.max(0.001),
        );
    }

    println!("\nPlayground complete. Outputs written to out/playground_*.ppm");
}
