//! Aether Playground — Phase 9 (Debug Build).
//!
//! A standalone application that consumes Aether as an external dependency.
//! Demonstrates a cohesive, animated 3D scene rendered in both shaded and
//! wireframe modes, with a diagnostics HUD drawn into every frame and
//! per-object debug output for individual log-level inspection.
//!
//! Features:
//! - Smooth orbiting camera across 120 frames (full 360° rotation).
//! - Per-object animated rotation (cube and tetrahedron spin at different rates).
//! - Shaded mode: textured, perspective-correct, depth-tested via `Scene::draw`.
//! - Wireframe mode: triangle edges drawn with `draw2d::draw_line` per object,
//!   each object in a distinct color.
//! - Diagnostics HUD overlaid on every frame (mode, progress, frame counter).
//! - Individual object renders: each object rendered alone to its own PPM.
//! - Companion JSON diagnostics with per-frame, per-object timings and counts.
//! - Multiple resolutions: 640×360, 800×450, 1280×720.
//!
//! Run with:
//!   cargo run --release --manifest-path playground/Cargo.toml
//!
//! Output:
//!   out/playground_shaded_<W>x<H>_<F:03>.ppm      — full shaded scene
//!   out/playground_wireframe_<W>x<H>_<F:03>.ppm   — full wireframe scene
//!   out/playground_obj_<NAME>_<W>x<H>_<F:03>.ppm   — single object render
//!   out/playground_diagnostics.json              — per-frame, per-object data

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::draw2d::draw_line;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec2, Vec3, Vec4};
use aether::mesh::{Camera, IndexBuffer, Material, Mesh, MeshVertex, Scene, Transform};
use aether::output::ppm::save_ppm;
use aether::perf::Timer;
use aether::texture::Texture;

use std::fs::File;
use std::io::Write;
use std::path::Path;

/// Total frames per orbit (full 360° camera rotation).
const FRAME_COUNT: usize = 120;
/// Render resolutions.
const RESOLUTIONS: [(usize, usize); 3] = [(640, 360), (800, 450), (1280, 720)];
/// Camera orbit distance from the scene center.
const CAM_DIST: f32 = 14.0;
/// Camera orbit height above the scene.
const CAM_HEIGHT: f32 = 5.0;
/// Scene center that the camera orbits around.
const SCENE_CENTER: Vec3 = Vec3::new(0.0, 0.5, 0.0);

/// Named object identity for debug tracking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ObjectName {
    Ground,
    Cube,
    Tetrahedron,
    Sign,
}

impl ObjectName {
    fn label(self) -> &'static str {
        match self {
            ObjectName::Ground => "ground",
            ObjectName::Cube => "cube",
            ObjectName::Tetrahedron => "tetrahedron",
            ObjectName::Sign => "sign",
        }
    }

    fn wireframe_color(self) -> Color {
        match self {
            ObjectName::Ground => Color::rgb(0, 255, 0),      // green
            ObjectName::Cube => Color::rgb(0, 255, 255),      // cyan
            ObjectName::Tetrahedron => Color::rgb(255, 130, 0), // orange
            ObjectName::Sign => Color::rgb(255, 0, 255),      // magenta
        }
    }
}

/// Per-object mesh + identity for the wireframe pass.
struct ObjectInfo {
    _name: ObjectName,
    mesh: Mesh,
}

/// Animated object state: base position + per-axis rotation speeds.
struct AnimatedObject {
    _name: ObjectName,
    mesh: Mesh,
    position: Vec3,
    rot_speed: Vec3, // radians per frame around X, Y, Z
}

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

/// Builds the animated scene objects. Returns (object infos for wireframe,
/// animated objects for shaded).
fn build_objects(_checker: &Texture) -> (Vec<ObjectInfo>, Vec<AnimatedObject>) {
    let mut wireframe_objs: Vec<ObjectInfo> = Vec::new();
    let mut animated_objs: Vec<AnimatedObject> = Vec::new();

    // --- Ground plane: static, checker texture -------------------------------
    let ground_mesh = Mesh::plane(24.0);
    wireframe_objs.push(ObjectInfo {
        _name: ObjectName::Ground,
        mesh: ground_mesh.clone(),
    });
    animated_objs.push(AnimatedObject {
        _name: ObjectName::Ground,
        mesh: ground_mesh,
        position: Vec3::ZERO,
        rot_speed: Vec3::ZERO,
    });

    // --- Checker-textured cube: rotates around Y -----------------------------
    let cube_mesh = Mesh::cube(2.0);
    let cube_pos = Vec3::new(-3.0, 1.0, 0.0);
    wireframe_objs.push(ObjectInfo {
        _name: ObjectName::Cube,
        mesh: cube_mesh.clone(),
    });
    animated_objs.push(AnimatedObject {
        _name: ObjectName::Cube,
        mesh: cube_mesh,
        position: cube_pos,
        rot_speed: Vec3::new(0.0, 0.015, 0.0), // spin around Y
    });

    // --- Orange tetrahedron: rotates around X+Y ------------------------------
    let tetra_mesh = Mesh::from_triangles(&[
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
    let tetra_pos = Vec3::new(3.2, 1.0, 0.6);
    wireframe_objs.push(ObjectInfo {
        _name: ObjectName::Tetrahedron,
        mesh: tetra_mesh.clone(),
    });
    animated_objs.push(AnimatedObject {
        _name: ObjectName::Tetrahedron,
        mesh: tetra_mesh,
        position: tetra_pos,
        rot_speed: Vec3::new(0.01, 0.02, 0.0), // spin around X+Y
    });

    // --- Floating cyan sign: static hand-built quad --------------------------
    let sign_mesh = Mesh::new(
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
        IndexBuffer::from_slice(&[0, 1, 2, 0, 2, 3]),
    );
    let sign_pos = Vec3::new(0.0, 2.5, 1.0);
    wireframe_objs.push(ObjectInfo {
        _name: ObjectName::Sign,
        mesh: sign_mesh.clone(),
    });
    animated_objs.push(AnimatedObject {
        _name: ObjectName::Sign,
        mesh: sign_mesh,
        position: sign_pos,
        rot_speed: Vec3::ZERO,
    });

    (wireframe_objs, animated_objs)
}

/// Builds a `Scene` from animated objects at the given frame, applying per-object
/// rotation animation. Returns the scene plus the per-object transforms used.
fn build_scene_at_frame(
    animated: &[AnimatedObject],
    checker: &Texture,
    frame: usize,
) -> (Scene, Vec<Transform>) {
    let mut scene = Scene::new();
    let mut transforms: Vec<Transform> = Vec::with_capacity(animated.len());

    let angle = frame as f32;

    for obj in animated {
        // Compose transform: translate to position, then rotate by (rot_speed * frame).
        let rot = obj.rot_speed * angle;
        let transform = Transform::new(obj.position, rot, Vec3::ONE);
        transforms.push(transform);

        let material = match obj.position {
            p if p == Vec3::ZERO => Material::with_texture(Color::WHITE, checker.clone()), // ground
            p if p == Vec3::new(-3.0, 1.0, 0.0) => {
                Material::with_texture(Color::WHITE, checker.clone()) // cube
            }
            p if p == Vec3::new(3.2, 1.0, 0.6) => Material::new(Color::rgb(230, 130, 40)), // tetra
            _ => Material::new(Color::WHITE), // sign
        };

        scene.object(obj.mesh.clone(), transform, material);
    }

    (scene, transforms)
}

/// Projects a world-space point to screen-space integer coordinates.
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

/// Draws a diagnostics HUD into the framebuffer.
fn draw_hud(
    fb: &mut aether::framebuffer::Framebuffer,
    mode: &str,
    frame: usize,
    total: usize,
    width: usize,
    height: usize,
) {
    let mode_color = if mode == "shaded" {
        Color::rgb(0, 255, 0)
    } else {
        Color::rgb(0, 255, 255)
    };
    let bar_h = 6;
    let pad = 4;

    // Top mode bar.
    for y in 0..bar_h {
        for x in 0..width {
            fb.set_pixel(x, y, mode_color);
        }
    }

    // Bottom progress bar.
    let progress = (frame as f32 / (total - 1) as f32).clamp(0.0, 1.0);
    let bar_w = (width as f32 * progress) as usize;
    for y in (height - bar_h)..height {
        for x in 0..bar_w {
            fb.set_pixel(x, y, mode_color);
        }
    }

    // Corner brackets (top-left and top-right).
    let bracket_len = 20;
    let bracket_color = Color::WHITE;
    // Top-left corner.
    for i in 0..bracket_len {
        fb.set_pixel(pad + i, pad, bracket_color);
        fb.set_pixel(pad, pad + i, bracket_color);
    }
    // Top-right corner.
    for i in 0..bracket_len {
        fb.set_pixel(width - 1 - pad - i, pad, bracket_color);
        fb.set_pixel(width - 1 - pad, pad + i, bracket_color);
    }

    // Frame counter as vertical pixel bars in bottom-right corner.
    let counter_x = width - pad - 40;
    let counter_y = height - bar_h - 40;
    let digits = frame;
    let mut d = digits;
    let mut col = 0;
    if d == 0 {
        for dy in 0..20 {
            fb.set_pixel(counter_x, counter_y + dy, Color::WHITE);
        }
        for dx in 1..8 {
            fb.set_pixel(counter_x + dx, counter_y, Color::WHITE);
            fb.set_pixel(counter_x + dx, counter_y + 19, Color::WHITE);
        }
    } else {
        while d > 0 {
            let digit = d % 10;
            draw_digit(
                fb,
                (counter_x + col * 12) as i32,
                counter_y as i32,
                digit as u32,
                Color::WHITE,
            );
            col += 1;
            d /= 10;
        }
    }

    // Mode label indicator (small colored square top-left, inside bracket).
    fb.set_pixel(pad + 2, pad + 2, mode_color);
    fb.set_pixel(pad + 3, pad + 2, mode_color);
    fb.set_pixel(pad + 2, pad + 3, mode_color);
    fb.set_pixel(pad + 3, pad + 3, mode_color);
}

/// Draws a single decimal digit (0-9) as a 7-segment-style pixel glyph.
fn draw_digit(
    fb: &mut aether::framebuffer::Framebuffer,
    x0: i32,
    y0: i32,
    digit: u32,
    color: Color,
) {
    // 7-segment encoding: segments a,b,c,d,e,f,g
    let segments: [u8; 10] = [
        0b1111110, // 0
        0b0110000, // 1
        0b1101101, // 2
        0b1111001, // 3
        0b0110011, // 4
        0b1011011, // 5
        0b1011111, // 6
        0b1110000, // 7
        0b1111111, // 8
        0b1111011, // 9
    ];
    let seg = segments[digit as usize];
    let seg_w: i32 = 5;
    let seg_h: i32 = 4;
    let gap: i32 = 1;

    // Segment drawing: (segment index, x, y, w, h)
    let segs: [(usize, i32, i32, i32, i32); 7] = [
        // a: top horizontal
        (0, x0 + seg_w + gap, y0, seg_w, 1),
        // b: top-right vertical
        (1, x0 + seg_w * 2 + gap * 2, y0 + 1, 1, seg_h),
        // c: bottom-right vertical
        (2, x0 + seg_w * 2 + gap * 2, y0 + seg_h + gap + 1, 1, seg_h),
        // d: bottom horizontal
        (3, x0 + seg_w + gap, y0 + seg_h * 2 + gap * 2 + 1, seg_w, 1),
        // e: bottom-left vertical
        (4, x0 + seg_w, y0 + seg_h + gap + 1, 1, seg_h),
        // f: top-left vertical
        (5, x0 + seg_w, y0 + 1, 1, seg_h),
        // g: middle horizontal
        (6, x0 + seg_w + gap, y0 + seg_h + gap, seg_w, 1),
    ];

    for (idx, sx, sy, sw, sh) in &segs {
        if seg & (1 << idx) != 0 {
            for dy in 0..(*sh as usize) {
                for dx in 0..(*sw as usize) {
                    fb.set_pixel(
                        (*sx + dx as i32) as usize,
                        (*sy + dy as i32) as usize,
                        color,
                    );
                }
            }
        }
    }
}

/// Renders a shaded frame using `Scene::draw`, saves PPM. Returns triangles submitted.
fn render_shaded(
    scene: &Scene,
    camera: &Camera,
    width: usize,
    height: usize,
    mode: &str,
    frame: usize,
    total: usize,
    out_path: &str,
) -> usize {
    let mut owned = OwnedFramebuffer::new(width, height, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(width, height).unwrap();

    fb.clear(Color::BLACK);
    depth.clear();
    let submitted = scene.draw(&mut fb, &mut depth, camera);

    // Overlay diagnostics HUD.
    draw_hud(&mut fb, mode, frame, total, width, height);

    save_ppm(&fb, out_path).unwrap();
    submitted
}

/// Renders a wireframe frame: draws triangle edges for every object,
/// each object in its own distinct color.
fn render_wireframe(
    wireframe_objs: &[ObjectInfo],
    transforms: &[Transform],
    camera: &Camera,
    width: usize,
    height: usize,
    mode: &str,
    frame: usize,
    total: usize,
    out_path: &str,
) {
    let mut owned = OwnedFramebuffer::new(width, height, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    fb.clear(Color::BLACK);

    let aspect = width as f32 / height as f32;
    let view_proj = camera.view_projection(aspect);

    for (obj, transform) in wireframe_objs.iter().zip(transforms.iter()) {
        let mvp = view_proj * transform.matrix();
        let vertices = obj.mesh.vertices();
        let indices = obj.mesh.indices().as_slice();
        let color = obj._name.wireframe_color();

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

            if let (Some((ax, ay)), Some((bx, by)), Some((cx, cy))) = (pa, pb, pc) {
                draw_line(&mut fb, ax, ay, bx, by, color);
                draw_line(&mut fb, bx, by, cx, cy, color);
                draw_line(&mut fb, cx, cy, ax, ay, color);
            }
        }
    }

    draw_hud(&mut fb, mode, frame, total, width, height);
    save_ppm(&fb, out_path).unwrap();
}

/// Renders a single object wireframe, for per-object debug inspection.
fn render_object_wireframe(
    obj: &ObjectInfo,
    transform: &Transform,
    camera: &Camera,
    width: usize,
    height: usize,
    out_path: &str,
) {
    let mut owned = OwnedFramebuffer::new(width, height, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    fb.clear(Color::BLACK);

    let aspect = width as f32 / height as f32;
    let view_proj = camera.view_projection(aspect);

    let mvp = view_proj * transform.matrix();
    let vertices = obj.mesh.vertices();
    let indices = obj.mesh.indices().as_slice();
    let color = obj._name.wireframe_color();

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

        if let (Some((ax, ay)), Some((bx, by)), Some((cx, cy))) = (pa, pb, pc) {
            draw_line(&mut fb, ax, ay, bx, by, color);
            draw_line(&mut fb, bx, by, cx, cy, color);
            draw_line(&mut fb, cx, cy, ax, ay, color);
        }
    }

    // Overlay object name as a colored bar at top.
    for y in 0..6 {
        for x in 0..width {
            fb.set_pixel(x, y, color);
        }
    }

    save_ppm(&fb, out_path).unwrap();
}

/// Builds an orbiting camera for the given frame angle.
fn orbit_camera(frame: usize, total: usize) -> Camera {
    let angle = (frame as f32) * (2.0 * std::f32::consts::PI / total as f32);
    let eye = Vec3::new(CAM_DIST * angle.cos(), CAM_HEIGHT, CAM_DIST * angle.sin());
    Camera::new(
        eye,
        SCENE_CENTER,
        Vec3::Y,
        60.0_f32.to_radians(),
        0.1,
        200.0,
    )
}

/// Per-frame diagnostics record.
struct FrameRecord {
    frame: usize,
    resolution: String,
    mode: String,
    triangles_submitted: usize,
    shaded_ms: f32,
    wireframe_ms: f32,
}

fn main() {
    let checker = checker_texture(128, 16);
    let (wireframe_objs, animated_objs) = build_objects(&checker);

    // Print object inventory for debug reference.
    println!("\n=== Object Inventory ===");
    for obj in &wireframe_objs {
        println!(
            "  {}: {} triangles, {} vertices",
            obj._name.label(),
            obj.mesh.triangle_count(),
            obj.mesh.vertex_count()
        );
    }
    let total_tris: usize = wireframe_objs.iter().map(|o| o.mesh.triangle_count()).sum();
    println!("  Total: {} triangles across {} objects", total_tris, wireframe_objs.len());

    let mut records: Vec<FrameRecord> = Vec::new();

    for (width, height) in RESOLUTIONS {
        println!("\n=== Resolution {}x{} ===", width, height);

        let mut total_shaded_ms = 0.0f32;
        let mut total_wire_ms = 0.0f32;

        for frame in 0..FRAME_COUNT {
            let camera = orbit_camera(frame, FRAME_COUNT);
            let (scene, transforms) = build_scene_at_frame(&animated_objs, &checker, frame);

            // --- Shaded pass ---
            let timer = Timer::start();
            let submitted = render_shaded(
                &scene,
                &camera,
                width,
                height,
                "shaded",
                frame,
                FRAME_COUNT,
                &format!("out/playground_shaded_{}x{}_{:03}.ppm", width, height, frame),
            );
            let shaded_ms = timer.elapsed_ms();
            total_shaded_ms += shaded_ms;

            // --- Wireframe pass ---
            let timer = Timer::start();
            render_wireframe(
                &wireframe_objs,
                &transforms,
                &camera,
                width,
                height,
                "wireframe",
                frame,
                FRAME_COUNT,
                &format!("out/playground_wireframe_{}x{}_{:03}.ppm", width, height, frame),
            );
            let wire_ms = timer.elapsed_ms();
            total_wire_ms += wire_ms;

            // --- Per-object debug renders (every 10th frame, 800x450 only) ---
            if frame % 10 == 0 && width == 800 && height == 450 {
                for (obj, transform) in wireframe_objs.iter().zip(transforms.iter()) {
                    render_object_wireframe(
                        obj,
                        transform,
                        &camera,
                        width,
                        height,
                        &format!(
                            "out/playground_obj_{}_{}x{}_{:03}.ppm",
                            obj._name.label(),
                            width,
                            height,
                            frame
                        ),
                    );
                }
            }

            records.push(FrameRecord {
                frame,
                resolution: format!("{}x{}", width, height),
                mode: "shaded+wireframe".to_string(),
                triangles_submitted: submitted,
                shaded_ms,
                wireframe_ms: wire_ms,
            });

            if frame % 10 == 0 {
                println!(
                    "  frame {:03}/{}: submitted={} tris  shaded={:.1}ms  wireframe={:.1}ms",
                    frame, FRAME_COUNT, submitted, shaded_ms, wire_ms
                );
            }
        }

        let avg_shaded = total_shaded_ms / FRAME_COUNT as f32;
        let avg_wire = total_wire_ms / FRAME_COUNT as f32;
        println!(
            "  avg: shaded={:.1}ms ({:.1} FPS)  wireframe={:.1}ms ({:.1} FPS)",
            avg_shaded,
            1000.0 / avg_shaded.max(0.001),
            avg_wire,
            1000.0 / avg_wire.max(0.001),
        );
    }

    // Write companion diagnostics JSON.
    let diag_path = Path::new("out/playground_diagnostics.json");
    if let Some(parent) = diag_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut file = File::create(diag_path).expect("create diagnostics file");
    writeln!(file, "{{").unwrap();
    writeln!(file, "  \"frame_count\": {},", FRAME_COUNT).unwrap();
    writeln!(file, "  \"resolutions\": [{:?}],", RESOLUTIONS).unwrap();
    writeln!(file, "  \"objects\": [").unwrap();
    for (i, obj) in wireframe_objs.iter().enumerate() {
        writeln!(
            file,
            "    {{\"name\": \"{}\", \"triangles\": {}, \"vertices\": {}}}{}",
            obj._name.label(),
            obj.mesh.triangle_count(),
            obj.mesh.vertex_count(),
            if i + 1 < wireframe_objs.len() { "," } else { "" }
        )
        .unwrap();
    }
    writeln!(file, "  ],").unwrap();
    writeln!(file, "  \"frames\": [").unwrap();
    for (i, r) in records.iter().enumerate() {
        writeln!(
            file,
            "    {{\"frame\": {}, \"resolution\": \"{}\", \"mode\": \"{}\", \"triangles_submitted\": {}, \"shaded_ms\": {:.3}, \"wireframe_ms\": {:.3}}}{}",
            r.frame, r.resolution, r.mode, r.triangles_submitted, r.shaded_ms, r.wireframe_ms,
            if i + 1 < records.len() { "," } else { "" }
        )
        .unwrap();
    }
    writeln!(file, "  ]").unwrap();
    writeln!(file, "}}").unwrap();

    println!("\nPlayground complete. Frames and diagnostics written to out/");
}
