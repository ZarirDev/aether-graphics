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
cargo run --release --example phase5  # 5D: tiled traversal + benchmark
cargo run --example phase6            # 6D: stable Renderer facade + output decoupling
cargo run --release --example phase7  # 7D: textured cube (UV sampling, culling, clipping)
cargo run --release --example phase8  # 8D: multi-object scene (meshes, scene, camera)
cargo run --release --manifest-path playground/Cargo.toml  # 9D: Aether Playground (external consumer)
cargo run --release --example playground_validation  # 9V: playground scene validation tests
cargo run --release --example texture_test  # 9T: texture mapping correctness test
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

### Phase 5 — Performance Engineering *(Implemented)*

**Expectations:**
- Profiling and benchmarking of rasterization and memory bandwidth.
- Cache-aware data structures and tile-based / bin-based rendering.
- SIMD vectorization (e.g., x8-64 SSE2/AVX2) for pixel shading and math.
- Multithreaded CPU rendering across tiles/scanlines.

**New public API (requires `std`):**
- `Tile { x, y, size }` — a fixed-size square tile.
- `TileIterator::new(width, height, tile_size)` / `next_tile()` — row-major tiled traversal (cache-friendly, `no_std`-compatible core).
- `Tile::clamped_ranges(width, height) -> Option<(Range<i32>, Range<i32>)>` — clamped in-bounds per-tile ranges, so tiled loops avoid per-pixel bounds checks (only edge tiles are partial).
- `Timer::start()` / `elapsed()` / `elapsed_ms()` — high-resolution wall-clock timing.
- `bench(iters, f)` / `throughput(iters, f)` — benchmark harness returning `(iters/s, seconds/iteration)`; uses `std::hint::black_box` to prevent optimizer elision.
- `OpsCounter` — simple operation counter for micro-benchmarks.

**Honest benchmark findings (see `examples/phase5.rs`):**
- `examples/phase5.rs` benchmarks naive row-major vs. tiled traversal. It prints a clear warning under debug builds (timings are dominated by bounds checks / no optimization and are not representative — run with `--release`).
- **Measured result:** for a tight, stride-free framebuffer, naive row-major is typically **faster** than the tiled path (release: ~30 µs/iter naive vs ~117 µs/iter tiled, i.e. naive is ~3.8× faster). The printed `Tiled/naive time ratio` is **tiled_time ÷ naive_time** (lower is better; the example also prints which method is faster). The tiled path adds iterator/clamp/row-lookup overhead and the compiler vectorizes the contiguous naive loop, while there is no per-tile working state to reuse.
- **Tiling's real benefit** appears with (a) padded/hardware framebuffer strides, or (b) workloads with per-tile working state (e.g., tile-local accumulation/binning). The example documents this so the measured ratio isn't misread as "tiling is broken."

**Usage:**
```rust
use aether::perf::{throughput, TileIterator};

let width = 800;
let height = 600;
let tile = 32;

let (ips, per_iter) = throughput(100, || {
    let mut sum = 0u64;
    let mut it = TileIterator::new(width, height, tile);
    while let Some(t) = it.next_tile() {
        let (xr, yr) = t.clamped_ranges(width, height).unwrap();
        for y in yr {
            for x in xr.clone() {
                sum = sum.wrapping_add((x * 31 + y * 17) as u64);
            }
        }
    }
    std::hint::black_box(sum);
});
println!("{ips:.0} iters/s, {per_iter * 1e6:.1} us/iter");
```

See `examples/phase5.rs` for a tiled-fill + benchmark demo (run with `--release`).

---

### Phase 6 — Engine Maturity *(Implemented)*

**Expectations:**
- Stabilized public APIs and clear separation between platform-specific output and core rendering logic.
- Full portability for freestanding targets (e.g., `x86_64-unknown-none`).
- Comprehensive internal architecture documentation and integration examples for external OS/kernel projects.

**New public API:**
- `Renderer` — stable facade holding a `Camera`; `draw_triangle` / `draw_triangles` render indexed triangles into a caller-owned `Framebuffer` with a `DepthBuffer` (delegating to the tested 3D rasterizer).
- `Camera { eye, target, up, fovy_radians, near, far }` — `new`, `default_front`, `view_projection(aspect)`.
- `Triangle { a, b, c, color_a, color_b, color_c }` — minimal indexed-triangle primitive (world-space positions + per-vertex colors).

**Separation of output from rendering (the key Phase 6 guarantee):**
- The `renderer` module performs **no I/O and no OS calls**; it only writes into a caller-owned `Framebuffer`.
- Platform output lives in `output` (`output::ppm`), which is `std`-only and is a *consumer* of the finished frame, not part of rendering.
- `Renderer` is `std`-gated (it builds std camera matrices) but the underlying rasterizer/depth core remains available `alloc`-gated and the 2D path (`draw2d`) is fully `no_std`.
- **Ported to padded strides:** `Renderer` works with any `Framebuffer`, including one with `stride > width` (as an OS kernel supplies a linear framebuffer), verified by tests (`renderer_works_with_padded_stride`).

**Architecture:** see [`ARCHITECTURE.md`](ARCHITECTURE.md) for the layering diagram, module/feature map, per-frame data flow, and portability/integration notes.

**Usage:**
```rust
use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::Vec3;
use aether::renderer::{Camera, Renderer, Triangle};

let mut owned = OwnedFramebuffer::new(640, 360, PixelFormat::Argb8888)?;
let mut fb = owned.as_framebuffer_mut();
let mut depth = DepthBuffer::new(640, 360)?;

let camera = Camera::new(
    Vec3::new(0.0, 0.0, 5.0),
    Vec3::ZERO,
    Vec3::Y,
    60.0_f32.to_radians(),
    0.1,
    100.0,
);
let renderer = Renderer::new(camera);

let top = Vec3::new(0.0, 1.5, 0.0);
let bl = Vec3::new(-1.5, -1.5, 1.5);
let br = Vec3::new(1.5, -1.5, 1.5);
let back = Vec3::new(0.0, -1.5, -1.5);

let tris = [
    Triangle::new(top, bl, br, Color::RED, Color::RED, Color::RED),
    Triangle::new(top, br, back, Color::GREEN, Color::GREEN, Color::GREEN),
    Triangle::new(top, back, bl, Color::BLUE, Color::BLUE, Color::BLUE),
    Triangle::new(bl, br, back, Color::rgba(255, 255, 0, 255), Color::rgba(255, 255, 0, 255), Color::rgba(255, 255, 0, 255)),
];

fb.clear(Color::BLACK);
depth.clear();
renderer.draw_triangles(&mut fb, &mut depth, &tris);

// Output is a separate step outside the renderer:
aether::output::ppm::save_ppm(&fb, "out/phase6_test.ppm")?;
```

See `examples/phase6.rs` (includes a padded-stride framebuffer, as a kernel would supply).

**Feature gates:** `renderer` requires `std` (it builds std camera matrices); the underlying `rasterizer`/`depth` are `alloc`-gated and the 2D `draw2d` path is fully `no_std`.

---

### Phase 7 — Complete the 3D Rendering Pipeline *(Implemented)*

**Expectations:**
- Connect UV interpolation to actual texture sampling inside the rasterizer.
- Perspective-correct UV interpolation.
- Near-plane and view-frustum clipping.
- Backface culling.
- Correct depth interpolation and testing.
- Consistent fragment-processing path.

**New public API (on `Rasterizer`, alloc-gated):**
- `Rasterizer::draw_triangle_textured(fb, v0, v1, v2, texture, cull_backface)` — rasterizes a textured triangle with:
  - **perspective-correct UV interpolation** (`(u/w, v/w) / (1/w)`) sampled from `texture` with bilinear filtering, modulated by the vertex color (`color * texel`),
  - **backface culling** when `cull_backface` is `true` (CCW front-face convention under the Y-down screen),
  - **near-plane clipping** against `z >= -w` (a helper, `clip_near_plane`, splits the triangle into 0–2 sub-triangles; entirely-behind geometry is skipped).
- **Perspective-correct depth**: the textured path interpolates `z/w` with perspective correction (the earlier screen-linear approximation is used by the color-only path). A bug where the textured path double-applied the `1/w` divide (rejecting all fragments via the depth test) was found and fixed; regression tests cover it.

**Tests added (5, std-gated since they build valid clip coords via `Mat4::look_at`/`perspective`):**
- `textured_triangle_samples_uv_and_modulates` — UV sampling produces the texel color.
- `textured_triangle_with_color_modulation` — `color * texel` channel product.
- `backface_culling_skips_flipped_triangle` — back-facing skipped when culling, rendered when not.
- `near_plane_clipping_removes_behind_geometry` — behind-camera triangle skipped.
- `near_plane_clipping_keeps_partly_visible` — straddling triangle keeps its visible front part.

**Milestone demo:** `examples/phase7.rs` renders a checker-textured 3D cube with an orbiting camera, using backface culling and near-plane clipping, writing `out/phase7_test.ppm`. The checker pattern visibly confirms perspective-correct UV mapping.

**Usage:**
```rust
use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Mat4, Vec3, Vec4};
use aether::rasterizer::{Rasterizer, Vertex};
use aether::texture::Texture;

let mut owned = OwnedFramebuffer::new(640, 360, PixelFormat::Argb8888)?;
let mut fb = owned.as_framebuffer_mut();
let mut depth = DepthBuffer::new(640, 360)?;

let view = Mat4::look_at(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, Vec3::Y);
let proj = Mat4::perspective(60.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0);
let mvp = proj * view;

// A textured triangle: positions are clip space (mvp * world point).
let v0 = Vertex { position: mvp * Vec4::from_point(Vec3::new(-1.0, -1.0, 0.0)), color: Color::WHITE, uv: Vec2::new(0.0, 0.0) };
let v1 = Vertex { position: mvp * Vec4::from_point(Vec3::new(1.0, -1.0, 0.0)), color: Color::WHITE, uv: Vec2::new(1.0, 0.0) };
let v2 = Vertex { position: mvp * Vec4::from_point(Vec3::new(0.0, 1.0, 0.0)), color: Color::WHITE, uv: Vec2::new(0.5, 1.0) };

let texture = Texture::gradient(8, 8, Color::BLACK, Color::WHITE).unwrap();
let mut rasterizer = Rasterizer::new(&mut depth);
fb.clear(Color::BLACK);
depth.clear();
rasterizer.draw_triangle_textured(&mut fb, &v0, &v1, &v2, &texture, true);
```

See `examples/phase7.rs` for the textured-cube demo with camera movement.

**Feature gates:** `draw_triangle_textured` requires `alloc` (it uses `Texture`); the 5 new tests are `std`-gated because they build valid clip coordinates via std camera matrices.

---

### Phase 8 — Meshes and Scene Management *(Implemented)*

**API:**
- `mesh::MeshVertex` — object-space position, normal, UV, color.
- `mesh::IndexBuffer` — `u32` index list; `from_slice`, `from_vec`, `triangle_count`.
- `mesh::Mesh` — `new`, `from_triangle_lists`, `from_triangles`, `triangle`, `cube`, `plane`, `bounds`, `vertices`, `indices`.
- `mesh::Transform` — translation / Euler rotation / scale; `matrix()` (std).
- `mesh::Material` — albedo + optional `Texture` + specular/shininess (`new`/`with_specular`/`with_texture`/`with_texture_and_specular`).
- `mesh::Scene` / `SceneObject` — `new`, `add`, `object`, `objects`, `len`, `is_empty`, `clear`, `draw` (std); renders in draw order with depth testing and backface culling.
- `mesh::Camera` — perspective camera (mirrors `renderer::Camera`); `view_projection` (std).

**Tests:** 68 default / 41 alloc-only (mesh unit tests + Phase 7 tests). `no_std` and alloc-only builds clean.

**Milestone demo:** `examples/phase8.rs` — ground plane, checker-textured cube, orange tetrahedron, hand-built indexed quad, single frame to `out/phase8_test.ppm` (4 objects, 20 triangles).

**Usage:**
```rust
use aether::mesh::{Camera, Material, Mesh, Scene, Transform};
use aether::math::Vec3;

let mut scene = Scene::new();
scene.object(Mesh::plane(24.0), Transform::translation(Vec3::ZERO), Material::new(Color::rgb(35, 35, 45)));
scene.object(Mesh::cube(2.0), Transform::new(Vec3::new(-2.5, 1.0, 0.0), Vec3::new(0.3, 0.6, 0.1), Vec3::ONE), Material::with_texture(Color::WHITE, checker));

let camera = Camera::new(Vec3::new(0.0, 3.5, 9.0), Vec3::new(0.0, 0.5, 0.0), Vec3::Y, 60.0_f32.to_radians(), 0.1, 100.0);
fb.clear(Color::BLACK);
depth.clear();
scene.draw(&mut fb, &mut depth, &camera);
```

**Feature gates:** `Transform::matrix`, `Camera::view_projection`, and `Scene::draw` are `#[cfg(feature = "std")]`; data types are alloc-gated. `mesh::Material` and `mesh::Camera` are accessed via the `mesh` module to avoid name conflicts with `shading::Material` and `renderer::Camera`. `f32::sqrt` is unavailable in no_std, so `mesh.rs` uses a core-compatible `inv_sqrt` (Quake magic + 2 Newton iterations).

**Quick Start:** `cargo run --release --example phase8`

---

### Phase 9 — Aether Playground *(Implemented)*

**Expectations:**
- Build a separate Rust application (`playground/`) that depends on Aether as an external consumer via a path dependency.
- Interactive camera controls (simulated via an orbiting camera across a frame sequence — Aether has no windowing, out of scope).
- Object rotation/translation (per-frame transform updates on each `SceneObject`).
- Wireframe and shaded rendering modes: shaded uses `Scene::draw` (textured, perspective-correct, depth-tested); wireframe draws triangle edges via `draw2d::draw_line` after projecting vertices through the MVP matrix, with each object in a distinct color.
- Texture/material inspection: per-object `mesh::Material` (checker texture on ground/cube, solid orange on tetrahedron, solid white on sign).
- Scene loading: programmatic `build_scene()` constructs a `mesh::Scene`; structured as an extension point for file-based loading.
- FPS/frame-time display: `perf::Timer` times each pass, diagnostics printed to stdout (per-frame and per-resolution averages).
- Resolution controls: renders at 640×360, 800×450, and 1280×720.
- Rendering diagnostics: triangles submitted per frame, shaded/wireframe timings, FPS estimates.
- Diagnostics HUD overlaid on every frame (mode bar, progress bar, corner brackets, 7-segment frame counter).
- Per-object debug renders: each object wireframed alone in its own color at keyframes.
- Companion JSON diagnostics file with per-frame timings and object inventory.

**New public API:** none — Phase 9 consumes only existing public APIs (`mesh`, `color`, `depth`, `framebuffer`, `draw2d`, `perf`, `output::ppm`, `math`). No changes to the `aether` crate source were required.

**Usage:**
```bash
# Build and run the playground (separate crate, external consumer of aether)
cargo run --release --manifest-path playground/Cargo.toml
```

Output files are written to `out/`:
- `out/playground_shaded_<W>x<H>_<F:03>.ppm` — shaded textured render (120 frames per resolution)
- `out/playground_wireframe_<W>x<H>_<F:03>.ppm` — wireframe edge render (120 frames per resolution)
- `out/playground_obj_<NAME>_<W>x<H>_<F:03>.ppm` — per-object wireframe render (ground, cube, tetrahedron, sign)
- `out/playground_diagnostics.json` — per-frame timings and object inventory

Each run produces 120 frames per resolution with an orbiting camera. Stdout prints per-frame diagnostics (camera angle, triangles submitted, shaded/wireframe ms) and per-resolution averages (ms + FPS).

See `playground/src/main.rs` for the full demo source.

**Milestone:** Aether Playground downloads, loads a scene, and uses Aether without modifying its source code — satisfied via `playground/Cargo.toml`'s path dependency on the `aether` crate.

---

### Phase 10 — Rendering Correctness and Validation *(Implemented)*

**Expectations:**
- Golden-image / determinism regression testing (rendered output is byte-identical across repeated renders).
- Clipping tests (geometry crossing the camera near plane).
- Texture tests (perspective-correct UV mapping verified against an independent manual computation).
- Depth tests (occlusion and draw-order independence).
- Stress tests (hundreds of random triangles without panic or out-of-bounds writes).
- Regression tests (guards against past color-scale and depth-interpolation bugs).
- Cross-configuration tests (`std`, `alloc`, `no_std` all build and pass).

**Validation tests added (`src/rasterizer.rs`, all `std`-gated):**
- `textured_perspective_correct_uv_matches_manual` — renders a textured triangle over a
  horizontal gradient and compares the center pixel to an independent hand-computed
  perspective-correct UV sample, confirming UV interpolation is perspective-correct and not
  linear.
- `clipping_fully_in_front_renders` — complement to the existing behind-near / straddle
  near-plane clipping tests; confirms a fully-visible triangle renders normally.
- `depth_occlusion_draw_order_independence` — the nearer surface wins the depth test
  whether it is drawn before or after the farther surface.
- `rendering_is_deterministic` — the same scene rendered twice produces byte-identical
  pixel buffers (no uninitialized memory or ordering dependencies).
- `stress_many_triangles_no_panic` — 300 pseudo-random triangles rasterized without panic
  or out-of-bounds writes.

**Pre-existing regression guards retained:**
- `rasterizer_preserves_color_with_varying_w` — guards against the past color-scale bug
  (0–255 values passed to a 0–1 API, clamping to white).
- `backface_culling_skips_flipped_triangle`, `near_plane_clipping_removes_behind_geometry`,
  `near_plane_clipping_keeps_partly_visible`, `textured_triangle_with_color_modulation`,
  `textured_triangle_samples_uv_and_modulates`.

**Cross-configuration verification:**
```bash
cargo test                                    # std (default): 75 tests
cargo test --no-default-features              # pure no_std core: 19 tests
cargo test --no-default-features --features alloc  # alloc-only: 42 tests
cargo check --no-default-features             # no_std compile
cargo check --no-default-features --features alloc --lib  # alloc-only compile
```
A pre-existing `std`-only `f32::round()` call in the rasterizer's near-plane clipper was
replaced with the no_std-safe `roundf()` helper so `alloc`-only builds compile cleanly.

**Milestone:** Rendering output is deterministic, depth-occlusion correct, draw-order
independent, perspective-correctly textured, and verified across `std`, `alloc`, and
`no_std` configurations.

---

### Phase 11 — Performance Engineering *(Planned)*

**Expectations:**
- SIMD rasterization and incremental edge-function evaluation.
- Multithreaded tile-based rendering and cache-aware framebuffer/depth-buffer access.
- Allocation reduction and reproducible benchmarks comparing against the scalar baseline.

**Milestone:** Demonstrate measurable performance improvements on reproducible workloads.

---

### Phase 12 — Portability and OS Integration Readiness *(Planned)*

**Expectations:**
- Separate core rendering, transcendental math, host-side utilities, image output, and platform-specific integration.
- Ensure the renderer operates on a caller-provided framebuffer without requiring Linux, a window manager, or a display API.

---

## Internal Architecture

See [`ARCHITECTURE.md`](ARCHITECTURE.md) for the layering diagram, module/feature map, per-frame data flow, and portability/integration notes.
