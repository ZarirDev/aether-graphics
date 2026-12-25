//! Phase 8 smoke test: Meshes and Scene Management — full-scene demo.
//!
//! Renders a multi-object 3D scene where every object is visible (nothing is
//! fully hidden behind another), flexing:
//!
//! - **Textures:** checkerboard on the ground plane and the rotating cube, a
//!   solid cyan "sign" quad showing untextured color.
//! - **Shadows (baked per-vertex Lambert):** each vertex color is lit by a
//!   directional light, so faces pointing toward the light are bright and
//!   faces turned away fall into shadow — no separate shadow pass needed.
//! - **Specular (baked per-vertex Blinn-Phong):** the tetrahedron gets a
//!   sharp highlight on the face angled toward the viewer/light.
//! - **Structured meshes:** `Mesh::cube`, `Mesh::plane`, `Mesh::from_triangles`
//!   (tetrahedron) and a hand-built `MeshVertex`/`IndexBuffer` quad.
//! - **Transforms:** per-object translation, Euler rotation and scale.
//! - **Scene + Camera:** one `Scene::draw` pass with depth testing and
//!   backface culling, driven by a `mesh::Camera`.
//!
//! Run with:
//!   cargo run --release --example phase8
//!
//! Output: `out/phase8_test.ppm`

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Vec2, Vec3};
use aether::mesh::{Camera, IndexBuffer, Material, Mesh, MeshVertex, Scene, Transform};
use aether::texture::Texture;

/// Directional light: where the light is (surface -> light), plus ambient.
struct Light {
    dir: Vec3,
    ambient: f32,
}

/// Bakes per-vertex lighting (Lambert diffuse + Blinn-Phong specular) into a
/// mesh's vertex colors, keeping positions/normals/UVs intact. Faces pointing
/// at the light brighten; faces turned away go dark (the "shadow" look).
fn bake_lighting(
    mesh: &Mesh,
    light: &Light,
    view_dir: Vec3,
    base: Color,
    specular: Color,
    shininess: f32,
) -> Mesh {
    let light_dir = light.dir.normalize_or_zero();
    let view_dir = view_dir.normalize_or_zero();
    let mut vertices = Vec::with_capacity(mesh.vertex_count());
    for v in mesh.vertices() {
        let n = v.normal.normalize_or_zero();

        // Lambert diffuse: faces toward the light are bright.
        let ndotl = n.dot(light_dir).clamp(0.0, 1.0);
        let dr = (base.r as f32 * ndotl) as u32;
        let dg = (base.g as f32 * ndotl) as u32;
        let db = (base.b as f32 * ndotl) as u32;

        // Ambient fill so shadowed faces aren't pure black.
        let ar = (base.r as f32 * light.ambient) as u32;
        let ag = (base.g as f32 * light.ambient) as u32;
        let ab = (base.b as f32 * light.ambient) as u32;

        // Blinn-Phong specular highlight.
        let h = (light_dir + view_dir).normalize_or_zero();
        let nh = n.dot(h).clamp(0.0, 1.0);
        let spec = nh.powf(shininess).clamp(0.0, 1.0);
        let sr = (specular.r as f32 * spec) as u32;
        let sg = (specular.g as f32 * spec) as u32;
        let sb = (specular.b as f32 * spec) as u32;

        let r = (ar + dr + sr).min(255) as u8;
        let g = (ag + dg + sg).min(255) as u8;
        let b = (ab + db + sb).min(255) as u8;

        vertices.push(MeshVertex::new(v.position, v.normal, v.uv, Color::rgb(r, g, b)));
    }
    Mesh::new(vertices, mesh.indices().clone())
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 800;
    const HEIGHT: usize = 450;

    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

    let checker = checker_texture(128, 16);

    // Light from upper-left-front; modest ambient so shadows read clearly.
    let light = Light {
        dir: Vec3::new(-0.5, 0.9, -0.4),
        ambient: 0.25,
    };
    // Approximate view direction (surface -> camera) for the specular bake.
    let view_dir = Vec3::new(0.0, 0.3, 1.0);

    // --- Geometry -----------------------------------------------------------
    // Ground plane: big floor, checker texture, lit (front rows brighter,
    // rear rows fall into shadow as they turn away from the light).
    let ground = bake_lighting(
        &Mesh::plane(22.0),
        &light,
        view_dir,
        Color::WHITE,
        Color::BLACK,
        1.0,
    );

    // Rotating checker cube: multiple faces visible, each lit differently.
    let cube = bake_lighting(
        &Mesh::cube(2.0),
        &light,
        view_dir,
        Color::WHITE,
        Color::WHITE,
        1.0,
    );

    // Orange tetrahedron with a specular highlight (shiny plastic look).
    let tetra = bake_lighting(
        &Mesh::from_triangles(&[
            // Outward-winding tetrahedron (A,B,C,D).
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(1.0, -1.0, -1.0)),
            (Vec3::new(-1.0, -1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(1.0, -1.0, -1.0)),
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, -1.0, 1.0)),
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, -1.0, -1.0), Vec3::new(-1.0, 1.0, -1.0)),
        ]),
        &light,
        view_dir,
        Color::rgb(230, 130, 40),
        Color::WHITE,
        48.0,
    );

    // Hand-built floating cyan sign (explicit MeshVertex + IndexBuffer).
    // Winding is chosen so the +Z normal faces the high-angle camera.
    let sign = Mesh::new(
        vec![
            MeshVertex::new(Vec3::new(-1.5, -1.5, 0.0), Vec3::Z, Vec2::new(0.0, 1.0), Color::rgb(80, 200, 255)),
            MeshVertex::new(Vec3::new(1.5, -1.5, 0.0), Vec3::Z, Vec2::new(1.0, 1.0), Color::rgb(80, 200, 255)),
            MeshVertex::new(Vec3::new(1.5, 1.5, 0.0), Vec3::Z, Vec2::new(1.0, 0.0), Color::rgb(80, 200, 255)),
            MeshVertex::new(Vec3::new(-1.5, 1.5, 0.0), Vec3::Z, Vec2::new(0.0, 0.0), Color::rgb(80, 200, 255)),
        ],
        // Reversed winding so the face is front-facing for this camera.
        IndexBuffer::from_slice(&[0, 2, 1, 0, 3, 2]),
    );

    // --- Scene objects (spread out so nothing fully occludes another) ------
    let mut scene = Scene::new();

    // Ground floor at y = 0.
    scene.object(
        ground,
        Transform::translation(Vec3::ZERO),
        Material::with_texture(Color::WHITE, checker.clone()),
    );

    // Checker cube, left, on the ground, rotated so 2-3 faces show.
    scene.object(
        cube,
        Transform::new(
            Vec3::new(-3.0, 1.0, 0.0),
            Vec3::new(0.4, 0.9, 0.2),
            Vec3::ONE,
        ),
        Material::with_texture(Color::WHITE, checker.clone()),
    );

    // Orange shiny tetrahedron, right, on the ground.
    scene.object(
        tetra,
        Transform::new(
            Vec3::new(3.2, 1.0, 0.6),
            Vec3::new(0.2, -0.5, 0.1),
            Vec3::ONE,
        ),
        Material::new(Color::rgb(230, 130, 40)),
    );

    // Floating cyan sign, center-back, facing the camera.
    scene.object(
        sign,
        Transform::new(
            Vec3::new(0.0, 2.5, 1.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::ONE,
        ),
        Material::new(Color::WHITE),
    );

    // --- Camera: high angle looking down, so the ground is a floor and every
    // object stands in front of it rather than behind it. -------------------
    let camera = Camera::new(
        Vec3::new(0.0, 9.0, 14.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::Y,
        60.0_f32.to_radians(),
        0.1,
        200.0,
    );

    fb.clear(Color::BLACK);
    depth.clear();
    let submitted = scene.draw(&mut fb, &mut depth, &camera);

    let out_path = "out/phase8_test.ppm";
    aether::output::ppm::save_ppm(&fb, out_path)?;
    println!(
        "Rendered {WIDTH}x{HEIGHT}: {} objects, {submitted} triangles submitted -> {out_path}",
        scene.len()
    );

    Ok(())
}
