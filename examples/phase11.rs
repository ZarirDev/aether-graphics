//! Phase 11 smoke test: Performance Engineering — parallel tile-based rendering.
//!
//! Demonstrates:
//! - Multithreaded tile-based rendering via `par_rasterizer::render_triangles_parallel`.
//! - Reproducible benchmarks comparing single-threaded vs multi-threaded rendering.
//! - Correctness: parallel output matches single-threaded output byte-for-byte.
//! - Speedup measurement across 1, 2, and 4 threads.
//!
//! Renders a multi-object 3D scene (ground plane, checker cube, tetrahedron,
//! sign quad) using both the standard single-threaded rasterizer and the
//! parallel strip-based rasterizer, then compares timings and output equality.
//!
//! Run with:
//!   cargo run --release --example phase11
//!
//! Output: out/phase11_single.ppm
//!         out/phase11_parallel_1t.ppm
//!         out/phase11_parallel_2t.ppm
//!         out/phase11_parallel_4t.ppm

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec2, Vec3, Vec4};
use aether::mesh::{IndexBuffer, Mesh, MeshVertex};
use aether::output::ppm::save_ppm;
use aether::par_rasterizer::{render_triangles_parallel, TriVertex};
use aether::perf::Timer;
use aether::rasterizer::{Rasterizer, Vertex};
use aether::texture::Texture;

const WIDTH: usize = 800;
const HEIGHT: usize = 450;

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

/// Builds the animated scene objects as TriVertex lists (world positions).
/// Returns (triangles, object names) for rendering.
fn build_scene_triangles() -> Vec<(TriVertex, TriVertex, TriVertex, &'static str)> {
    let mut tris: Vec<(TriVertex, TriVertex, TriVertex, &'static str)> = Vec::new();

    let camera = Camera::new(
        Vec3::new(0.0, 9.0, 14.0),
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::Y,
        60.0_f32.to_radians(),
        0.1,
        200.0,
    );
    let view_proj = camera.view_projection(WIDTH as f32 / HEIGHT as f32);

    // --- Ground plane: checker texture ---
    let ground = Mesh::plane(22.0);
    let ground_transform = Transform::translation(Vec3::ZERO);
    let ground_mvp = view_proj * ground_transform.matrix();
    for tri in ground.indices().as_slice().chunks(3) {
        if tri.len() < 3 {
            break;
        }
        let vs = ground.vertices();
        let v = |i: u32| {
            let mv = vs[i as usize];
            TriVertex {
                position: ground_mvp * Vec4::from_point(mv.position),
                color: modulate(mv.color, Color::WHITE),
                uv: mv.uv,
            }
        };
        tris.push((
            v(tri[0]),
            v(tri[1]),
            v(tri[2]),
            "ground",
        ));
    }

    // --- Checker-textured cube ---
    let cube = Mesh::cube(2.0);
    let cube_transform = Transform::new(
        Vec3::new(-3.0, 1.0, 0.0),
        Vec3::new(0.4, 0.9, 0.2),
        Vec3::ONE,
    );
    let cube_mvp = view_proj * cube_transform.matrix();
    for tri in cube.indices().as_slice().chunks(3) {
        if tri.len() < 3 {
            break;
        }
        let vs = cube.vertices();
        let v = |i: u32| {
            let mv = vs[i as usize];
            TriVertex {
                position: cube_mvp * Vec4::from_point(mv.position),
                color: modulate(mv.color, Color::WHITE),
                uv: mv.uv,
            }
        };
        tris.push((
            v(tri[0]),
            v(tri[1]),
            v(tri[2]),
            "cube",
        ));
    }

    // --- Orange tetrahedron ---
    let tetra = Mesh::from_triangles(&[
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(1.0, -1.0, -1.0)),
        (Vec3::new(-1.0, -1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(1.0, -1.0, -1.0)),
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, -1.0, 1.0)),
        (Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, -1.0, -1.0), Vec3::new(-1.0, 1.0, -1.0)),
    ]);
    let tetra_transform = Transform::new(
        Vec3::new(3.2, 1.0, 0.6),
        Vec3::new(0.2, -0.5, 0.1),
        Vec3::ONE,
    );
    let tetra_mvp = view_proj * tetra_transform.matrix();
    for tri in tetra.indices().as_slice().chunks(3) {
        if tri.len() < 3 {
            break;
        }
        let vs = tetra.vertices();
        let v = |i: u32| {
            let mv = vs[i as usize];
            TriVertex {
                position: tetra_mvp * Vec4::from_point(mv.position),
                color: modulate(mv.color, Color::rgb(230, 130, 40)),
                uv: mv.uv,
            }
        };
        tris.push((
            v(tri[0]),
            v(tri[1]),
            v(tri[2]),
            "tetrahedron",
        ));
    }

    // --- Floating cyan sign ---
    let sign = Mesh::new(
        vec![
            MeshVertex::new(Vec3::new(-1.5, -1.5, 0.0), Vec3::Z, Vec2::new(0.0, 1.0), Color::rgb(80, 200, 255)),
            MeshVertex::new(Vec3::new(1.5, -1.5, 0.0), Vec3::Z, Vec2::new(1.0, 1.0), Color::rgb(80, 200, 255)),
            MeshVertex::new(Vec3::new(1.5, 1.5, 0.0), Vec3::Z, Vec2::new(1.0, 0.0), Color::rgb(80, 200, 255)),
            MeshVertex::new(Vec3::new(-1.5, 1.5, 0.0), Vec3::Z, Vec2::new(0.0, 0.0), Color::rgb(80, 200, 255)),
        ],
        IndexBuffer::from_slice(&[0, 2, 1, 0, 3, 2]),
    );
    let sign_transform = Transform::new(Vec3::new(0.0, 2.5, 1.0), Vec3::ZERO, Vec3::ONE);
    let sign_mvp = view_proj * sign_transform.matrix();
    for tri in sign.indices().as_slice().chunks(3) {
        if tri.len() < 3 {
            break;
        }
        let vs = sign.vertices();
        let v = |i: u32| {
            let mv = vs[i as usize];
            TriVertex {
                position: sign_mvp * Vec4::from_point(mv.position),
                color: modulate(mv.color, Color::WHITE),
                uv: mv.uv,
            }
        };
        tris.push((
            v(tri[0]),
            v(tri[1]),
            v(tri[2]),
            "sign",
        ));
    }

    tris
}

/// Per-object modulation: tint vertex color by material albedo.
fn modulate(color: Color, albedo: Color) -> Color {
    let mul = |a: u8, b: u8| (a as u32 * b as u32 / 255) as u8;
    Color::rgba(mul(color.r, albedo.r), mul(color.g, albedo.g), mul(color.b, albedo.b), color.a)
}

/// A simple camera for building MVP matrices.
#[derive(Clone, Copy)]
struct Camera {
    eye: Vec3,
    target: Vec3,
    up: Vec3,
    fovy_radians: f32,
    near: f32,
    far: f32,
}

impl Camera {
    fn new(eye: Vec3, target: Vec3, up: Vec3, fovy_radians: f32, near: f32, far: f32) -> Self {
        Self { eye, target, up, fovy_radians, near, far }
    }

    fn view_projection(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_at(self.eye, self.target, self.up);
        let proj = Mat4::perspective(self.fovy_radians, aspect, self.near, self.far);
        proj * view
    }
}

/// A simple transform for building model matrices.
#[derive(Clone, Copy)]
struct Transform {
    position: Vec3,
    rotation: Vec3,
    scale: Vec3,
}

impl Transform {
    fn new(position: Vec3, rotation: Vec3, scale: Vec3) -> Self {
        Self { position, rotation, scale }
    }

    fn translation(position: Vec3) -> Self {
        Self::new(position, Vec3::ZERO, Vec3::ONE)
    }

    fn matrix(&self) -> Mat4 {
        Mat4::translation(self.position)
            * Mat4::rotation_x(self.rotation.x)
            * Mat4::rotation_y(self.rotation.y)
            * Mat4::rotation_z(self.rotation.z)
            * Mat4::scale(self.scale)
    }
}

/// Renders triangles single-threaded using the standard Rasterizer.
fn render_single_threaded(
    tris: &[(TriVertex, TriVertex, TriVertex, &'static str)],
    texture: &Texture,
) -> (Vec<u32>, f32, usize) {
    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT).unwrap();

    fb.clear(Color::BLACK);
    depth.clear();

    let mut rasterizer = Rasterizer::new(&mut depth);
    let mut submitted = 0;

    let timer = Timer::start();
    for (v0, v1, v2, _name) in tris {
        submitted += 1;
        rasterizer.draw_triangle_textured(
            &mut fb,
            &Vertex {
                position: v0.position,
                color: v0.color,
                uv: v0.uv,
            },
            &Vertex {
                position: v1.position,
                color: v1.color,
                uv: v1.uv,
            },
            &Vertex {
                position: v2.position,
                color: v2.color,
                uv: v2.uv,
            },
            &texture,
            true, // cull backfaces
        );
    }
    let elapsed_ms = timer.elapsed_ms();

    let pixels = fb.pixels().to_vec();
    (pixels, elapsed_ms, submitted)
}

/// Renders triangles multi-threaded using par_rasterizer.
fn render_parallel(
    tris: &[(TriVertex, TriVertex, TriVertex, &'static str)],
    texture: &Texture,
    num_threads: usize,
) -> (Vec<u32>, f32, usize) {
    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();

    fb.clear(Color::BLACK);

    let tri_refs: Vec<(TriVertex, TriVertex, TriVertex)> = tris
        .iter()
        .map(|(a, b, c, _)| (*a, *b, *c))
        .collect();

    let timer = Timer::start();
    let submitted = render_triangles_parallel(
        &mut fb,
        &tri_refs,
        texture,
        true, // cull backfaces
        num_threads,
    );
    let elapsed_ms = timer.elapsed_ms();

    let pixels = fb.pixels().to_vec();
    (pixels, elapsed_ms, submitted)
}

fn main() {
    let checker = checker_texture(128, 16);
    let tris = build_scene_triangles();

    let total_triangles: usize = tris.iter().map(|_| 1).sum();
    println!("=== Phase 11: Performance Engineering ===");
    println!("Scene: {} triangles across 4 objects (ground, cube, tetrahedron, sign)", total_triangles);
    println!("Resolution: {}x{}", WIDTH, HEIGHT);
    println!();

    // Single-threaded render (reference).
    let (pixels_single, time_single, submitted_single) = render_single_threaded(&tris, &checker);

    // Save single-threaded output.
    {
        let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        for (i, &p) in pixels_single.iter().enumerate() {
            if let Some(row) = fb.row_mut(i / WIDTH) {
                row[i % WIDTH] = p;
            }
        }
        save_ppm(&fb, "out/phase11_single.ppm").unwrap();
    }
    println!(
        "Single-threaded:  {:6.2} ms  ({} triangles submitted)",
        time_single, submitted_single
    );

    // Multi-threaded renders at different thread counts.
    for &nt in &[1usize, 2, 4] {
        let (pixels_par, time_par, submitted_par) = render_parallel(&tris, &checker, nt);

        // Verify correctness: parallel output matches single-threaded.
        assert_eq!(
            pixels_par, pixels_single,
            "parallel ({} threads) output must match single-threaded output",
            nt
        );

        // Save PPM.
        {
            let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888).unwrap();
            let mut fb = owned.as_framebuffer_mut();
            for (i, &p) in pixels_par.iter().enumerate() {
                if let Some(row) = fb.row_mut(i / WIDTH) {
                    row[i % WIDTH] = p;
                }
            }
            save_ppm(&fb, &format!("out/phase11_parallel_{}t.ppm", nt)).unwrap();
        }

        let speedup = time_single / time_par.max(0.001);
        println!(
            "Parallel ({} thread{}): {:6.2} ms  ({} triangles)  speedup: {:.2}x",
            nt,
            if nt == 1 { "" } else { "s" },
            time_par,
            submitted_par,
            speedup
        );
    }

    println!("\nPhase 11 complete. Outputs written to out/phase11_*.ppm");
}
