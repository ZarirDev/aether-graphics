# Aether

**A CPU-based software graphics engine written in Rust.**

Aether is a standalone, low-level rendering engine that performs all graphics computations on the CPU without relying on GPU APIs (such as OpenGL, Vulkan, or Direct3D). It is designed as both an engineering exploration of computer graphics fundamentals and a portable, `#![no_std]`-compatible rendering core that can eventually be integrated into a custom operating system.

---

## What Aether Is (and Is Not)

- **In scope:** Software rasterization, graphics mathematics, framebuffer and pixel-format management, memory layout optimization, SIMD/parallel CPU rendering, and decoupled image output.
- **Out of scope:** OS kernels, bootloaders, hardware drivers, display controllers, window managers, or GPU rendering backends.

---

## Quick Start

> **Requires:** Rust (`rustc` / `cargo`, edition 2021).

```bash
# Run unit tests
cargo test

# Verify freestanding (#![no_std]) compilation
cargo check --no-default-features

# Run the Phase 1 smoke test (writes out/phase1_test.ppm)
cargo run --example phase1
cargo run --example phase2   # 2D: lines, triangles, Mat3 transforms
cargo run --example phase3   # 3D: perspective-correct tetrahedron + Z-buffer
cargo run --example phase4   # 4D-adjacent: lit textured cube (lighting + textures)
```

---

## Development Phases: Expectations & Usage

### Phase 1 — Foundations *(Implemented)*

**Expectations:**
- Zero-dependency, `#![no_std]`-compatible Rust crate (`alloc` and `std` are opt-in features; `std` is enabled by default).
- Core graphics math types (`Vec2`, `Vec2i`, `Vec3`, `Vec4`, `Mat4`) with `#[repr(C)]` layout.
- Explicit pixel formats (`PixelFormat`: `Argb8888`, `Xrgb8888`, `Rgba8888`, `Bgra8888`) and `Color` packing/unpacking.
- Stride-aware `Framebuffer<'a>` borrowing caller-owned `&mut [u32]` memory (plus `OwnedFramebuffer` when `alloc` is enabled).
- Decoupled host output (`output::ppm`) to export rendered frames without coupling I/O to the renderer.

**Usage:**
```rust
use aether::output::ppm::save_ppm;
use aether::{Color, OwnedFramebuffer, PixelFormat};

let mut owned = OwnedFramebuffer::new(640, 360, PixelFormat::Argb8888)?;
let mut fb = owned.as_framebuffer_mut();

fb.clear(Color::BLACK);
fb.fill_rect(100, 80, 200, 120, Color::RED);
save_ppm(&fb, "out/frame.ppm")?;
```

---

### Phase 2 — 2D Software Rendering *(Implemented)*

**Expectations:**
- Pixel and line drawing (Bresenham's algorithm).
- 2D triangle rasterization using edge functions / bounding-box traversal.
- 2D transformations (translation, rotation, scaling via `Mat3` / `Mat4`).
- Barycentric color interpolation across primitives.
- Screen-space primitive clipping.

**New public API:**
- `Mat3` — 3x3 column-major matrix for 2D affine transforms (`translation`, `scale`, `rotation`, `transform_point`, `transform_vector`).
- `Vertex2D` — 2D position (`Vec2`) plus `color` attribute.
- `draw_line(fb, x0, y0, x1, y1, color)` — Bresenham's line algorithm with screen-space clipping.
- `draw_triangle(fb, v0, v1, v2)` — edge-function triangle rasterizer with linear barycentric color interpolation and screen-space clipping.

`draw2d` is `#![no_std]`-compatible (no `alloc` or `std` required).

**Usage:**
```rust
use aether::color::{Color, PixelFormat};
use aether::draw2d::{draw_line, draw_triangle, Vertex2D};
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat3, Vec2};

let mut owned = OwnedFramebuffer::new(640, 360, PixelFormat::Argb8888)?;
let mut fb = owned.as_framebuffer_mut();

// Bresenham line
draw_line(&mut fb, 10, 10, 100, 50, Color::RED);

// Transformed, color-interpolated triangle
let transform = Mat3::translation(Vec2::new(300.0, 200.0))
    * Mat3::rotation(0.5)
    * Mat3::scale(Vec2::new(1.5, 1.0));
let p0 = transform * Vec2::new(-40.0, -40.0);
let p1 = transform * Vec2::new(40.0, -40.0);
let p2 = transform * Vec2::new(0.0, 40.0);
draw_triangle(
    &mut fb,
    &Vertex2D { position: p0, color: Color::RED },
    &Vertex2D { position: p1, color: Color::GREEN },
    &Vertex2D { position: p2, color: Color::BLUE },
);
```

---

### Phase 3 — 3D Rendering *(Implemented)*

**Expectations:**
- 3D camera transformations (view matrix / look-at).
- Perspective and orthographic projection matrices.
- 3D triangle rasterization with perspective-correct attribute interpolation.
- Depth buffering (`DepthBuffer` / Z-buffer) for visibility determination.
- Basic texture mapping (UV coordinates and nearest/bilinear sampling).

**New public API:**
- `Mat4::look_at(eye, center, up)` — right-handed look-at view matrix (camera looks down negative Z).
- `Mat4::perspective(fovy_radians, aspect, near, far)` — right-handed perspective projection.
- `Mat4::orthographic(left, right, bottom, top, near, far)` — right-handed orthographic projection (`#![no_std]`-compatible).
- `DepthBuffer` — heap-allocated Z-buffer storing NDC depth (`+1.0` farthest), with depth test (`<`) and conditional write.
- `Vertex` — clip-space position (`Vec4`) plus `color` and `uv` attributes.
- `Rasterizer::draw_triangle(&mut self, fb: &mut Framebuffer, v0, v1, v2)` — perspective-correct edge-function rasterizer with depth testing.

`DepthBuffer`, `Rasterizer`, and `Vertex` require the `alloc` (or `std`) feature.

**Usage:**
```rust
use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::{Framebuffer, OwnedFramebuffer};
use aether::math::{Mat4, Vec3, Vec4};
use aether::rasterizer::{Rasterizer, Vertex};

let mut owned = OwnedFramebuffer::new(640, 360, PixelFormat::Argb8888)?;
let mut fb = owned.as_framebuffer_mut();
let mut depth = DepthBuffer::new(640, 360)?;
let mut rasterizer = Rasterizer::new(&mut depth);

let view = Mat4::look_at(
    Vec3::new(0.0, 0.0, 5.0),   // eye
    Vec3::ZERO,                 // center
    Vec3::Y,                    // up
);
let proj = Mat4::perspective(45.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0);
let mvp = proj * view;

let transform = |p: Vec3| -> Vec4 {
    mvp * Vec4::from_point(p)
};

fb.clear(Color::BLACK);
depth.clear();

let v0 = Vertex {
    position: transform(Vec3::new(-1.0, -1.0, 0.0)),
    color: Color::RED,
    uv: aether::math::Vec2::new(0.0, 0.0),
};
let v1 = Vertex {
    position: transform(Vec3::new(1.0, -1.0, 0.0)),
    color: Color::GREEN,
    uv: aether::math::Vec2::new(1.0, 0.0),
};
let v2 = Vertex {
    position: transform(Vec3::new(0.0, 1.0, 0.0)),
    color: Color::BLUE,
    uv: aether::math::Vec2::new(0.5, 1.0),
};

rasterizer.draw_triangle(&mut fb, &v0, &v1, &v2);
```

Texture mapping: `Vertex.uv` holds texture coordinates and is interpolated perspective-correctly. Sample from a texture (not yet provided by Aether) using the interpolated UV to complete basic texture mapping.

---

### Phase 4 — Advanced Rendering *(Implemented)*

**Expectations:**
- Lighting models (ambient, diffuse, specular / Phong or Blinn-Phong).
- Shading pipelines (flat, Gouraud, and per-pixel/Phong shading).
- Texture filtering (bilinear, mipmapping).
- Improved rasterization and programmable-style vertex/fragment stages in Rust.

**New public API:**
- `Material { base, specular, shininess }` — surface albedo/specular/shininess.
- `PointLight { position, ambient, diffuse, specular }` — point light with per-term color/intensity.
- `lambert(material, normal, to_light)` — diffuse (Lambert) contribution.
- `blinn_phong_specular(...)` / `phong_specular(...)` — specular highlights (Blinn-Phong / Phong).
- `shade_phong_point(material, light, normal, to_light, to_view)` — ambient + diffuse + specular per point.
- `Texture` — 2D RGBA texture with `sample(u, v)` and bilinear (default) or nearest filtering.
- `Color::lerp_color(other, t)` — per-channel linear interpolation.

`shading` and `texture` require the `alloc` (or `std`) feature (they own `Vec` data).

**Important fix:** the 3D `Rasterizer` now interpolates color correctly. Vertex colors are in `0..=255` and the perspective-correct path converts them to `0..=255` `u8` (an earlier version passed them to `Color::from_f32`, which expects `0..=1` and clamped everything to white). A regression test (`rasterizer_preserves_color_with_varying_w`) guards this.

**Usage:**
```rust
use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec3, Vec4};
use aether::rasterizer::{Rasterizer, Vertex};
use aether::shading::{shade_phong_point, Material, PointLight};
use aether::texture::Texture;

let mut owned = OwnedFramebuffer::new(640, 360, PixelFormat::Argb8888)?;
let mut fb = owned.as_framebuffer_mut();
let mut depth = DepthBuffer::new(640, 360)?;
let mut rasterizer = Rasterizer::new(&mut depth);

let light = PointLight::new(
    Vec3::new(4.0, 5.0, 6.0),
    Color::rgba(40, 40, 40, 255),     // ambient
    Color::rgba(230, 230, 230, 255),  // diffuse
    Color::rgba(255, 255, 255, 255),  // specular
);
let material = Material::with_specular(Color::WHITE, Color::WHITE, 32.0);

// Sample a texture with bilinear filtering.
let tex = Texture::gradient(64, 64, Color::BLACK, Color::WHITE).unwrap();
let albedo = tex.sample(0.5, 0.5);

// Per-face shading (flat), then rasterize a lit triangle.
let normal = Vec3::Z;
let to_light = (light.position - Vec3::ZERO).normalize_or_zero();
let to_view = (Vec3::new(0.0, 0.0, 6.0) - Vec3::ZERO).normalize_or_zero();
let lit = shade_phong_point(&material, &light, normal, to_light, to_view);
let _ = albedo; // combine `lit` with texture albedo for the final color

fb.clear(Color::BLACK);
depth.clear();
// ... build vertices and call rasterizer.draw_triangle(...) ...
```

See `examples/phase4.rs` for a full lit, textured cube.

---

### Phase 5 — Performance Engineering *(Planned)*

**Expectations:**
- Profiling and benchmarking of rasterization and memory bandwidth.
- Cache-aware data structures and tile-based / bin-based rendering.
- SIMD vectorization (e.g., x86-64 SSE2/AVX2) for pixel shading and math.
- Multithreaded CPU rendering across tiles/scanlines.

**Expected Usage:**
- Same high-level rendering API with configurable tile size, SIMD backends, and thread-pool dispatch (while keeping single-threaded `no_std` support intact).

---

### Phase 6 — Engine Maturity *(Planned)*

**Expectations:**
- Stabilized public APIs and clear separation between platform-specific output and core rendering logic.
- Full portability for freestanding targets (e.g., `x86_64-unknown-none`).
- Comprehensive internal architecture documentation and integration examples for external OS/kernel projects.

**Expected Usage:**
- A host OS or application allocates/maps a linear framebuffer, wraps it in `aether::Framebuffer::from_slice(...)`, and invokes Aether's rendering pipeline each frame.
