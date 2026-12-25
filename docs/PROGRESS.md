# Aether — Engine Capabilities & Progress

This document describes **exactly what the Aether engine can do today**, as
implemented and verified. It is not organized by roadmap phase; it is a complete
inventory of capabilities, the public API behind each, and the known limitations.

**Status at time of writing:** 51 unit tests passing (`cargo test`), all feature
configurations build (`std` default, `alloc`-only, and pure `no_std`), and all
bundled examples compile and run. Where a capability is missing or partial, it is
called out explicitly rather than implied.

---

## 1. What Aether is

Aether is a **CPU-only software graphics engine** written in Rust. It performs all
graphics computation on the CPU with no GPU APIs (no OpenGL/Vulkan/Direct3D) and
no OS dependencies in its core. It renders into a caller-owned pixel buffer and
leaves output (saving image files, displaying, writing to a framebuffer device)
to the host.

It is a standalone graphics engine — not an OS, kernel, bootloader, or HAL — though
it is designed so the core can eventually be embedded in such a project.

---

## 2. Build system & feature flags

- Cargo crate, edition 2021, zero runtime dependencies.
- Feature flags (opt-in, `std` on by default):
  - `std` (default): enables `alloc`, std math helpers (`sqrt`/`sin`/`cos`),
    host output (`output::ppm`), `perf` (timing/benchmarking), and the stable
    `renderer` facade.
  - `alloc`: heap-allocated buffers and the alloc-gated 3D path
    (`rasterizer`, `depth`, `shading`, `texture`).
- Pure `no_std` + no `alloc` builds the core (`color`, `draw2d`, `framebuffer`,
  `math`). 2D drawing (`draw2d`) is fully `no_std` and allocation-free.

Verify:
```bash
cargo test
cargo check --no-default-features            # pure no_std core
cargo check --no-default-features --features alloc --lib   # alloc, no std
```

---

## 3. Core data types & mathematics (`math`, `color`)

All types are `#[repr(C)]`, `Copy`, and `no_std`-compatible unless a method is
explicitly std-gated (transcendental/sqrt helpers).

### Vectors
- `Vec2 { x, y }` — add/sub, scalar mul/div, `dot`, `perp_dot` (2D cross),
  `length_squared`, `length`/`normalize_or_zero` (std), `lerp`.
- `Vec2i { x, y }` — integer 2D vector, `perp_dot`.
- `Vec3 { x, y, z }` — add/sub, `Mul<f32>`, `Mul<Vec3>` (component-wise),
  `Div<f32>`, `Neg`, `dot`, `cross`, `length_squared`, `length` (std),
  `normalize_or_zero` (std), `lerp`.
- `Vec4 { x, y, z, w }` — homogeneous vector; `from_point` (w=1),
  `from_vector` (w=0), `truncate`, `dot`, `perspective_divide` (xyz/w).
- Operator support includes add/sub/neg/scalar-mul/div and component-wise `Vec3*Vec3`.

### Matrices (column-major, `cols[col][row]`, consistent `M * v`)
- `Mat3` (3x3, 2D affine) — `translation`, `scale`, `rotation` (std),
  `transform_point`, `transform_vector`, matrix compose (`Mul`), `Mul<Vec2>`.
- `Mat4` (4x4, 3D) — `translation`, `scale`, `rotation_x/y/z` (std),
  `mul_vec4`, `transform_point`, `transform_vector`, matrix compose, `Mul<Vec4>`,
  and camera/projection builders:
  - `look_at(eye, center, up)` (std) — right-handed view matrix.
  - `perspective(fovy_radians, aspect, near, far)` (std) — right-handed perspective.
  - `orthographic(left, right, bottom, top, near, far)` (no_std) — right-handed orthographic.

### Color & pixel formats (`color`)
- `PixelFormat` — `Argb8888`, `Xrgb8888`, `Rgba8888`, `Bgra8888` (each with
  defined logical packing/unpacking; byte order is logical `u32`, not raw endian).
- `Color { r, g, b, a }` (u8) — constants (`BLACK`, `WHITE`, `RED`, `GREEN`,
  `BLUE`, `TRANSPARENT`), `rgb`/`rgba`/`from_f32` (clamped), `pack`/`unpack`
  for every format, and `lerp_color(other, t)` (per-channel linear blend).

---

## 4. Framebuffers & memory (`framebuffer`)

- `Framebuffer<'a>` — a **borrowed** 2D pixel buffer over `&'a mut [u32]` with
  explicit `width`, `height`, `stride` (pixels, allowing row padding), and
  `PixelFormat`.
  - `from_slice(pixels, width, height, stride, format) -> Result<..>` (validates
    dimensions, stride, and buffer size).
  - `width/height/stride/format`, `pixels()/pixels_mut()`, `row(y)`/`row_mut(y)`,
    `set_pixel`/`set_pixel_packed`/`get_pixel` (bounds-checked),
    `clear(color)`, `fill_rect(x, y, w, h, color)` (clipped to bounds).
- `OwnedFramebuffer` (alloc) — heap-backed buffer with `new`, `as_framebuffer_mut`.
- `BufferError` — `ZeroDimension`, `StrideTooSmall`, `BufferTooSmall`,
  `SizeOverflow`.
- Supports **padded strides** (row padding), so it works with hardware/OS linear
  framebuffers where `stride != width`.

---

## 5. 2D software rendering (`draw2d`) — no_std, allocation-free

- `Vertex2D { position: Vec2, color: Color }`.
- `draw_line(fb, x0, y0, x1, y1, color)` — **Bresenham's line algorithm** for
  all slopes/directions, with per-pixel bounds checking (screen-space clipping).
- `draw_triangle(fb, v0, v1, v2)` — **edge-function, bounding-box triangle
  rasterizer** with **linear barycentric color interpolation** across the face
  (no perspective divide — correct for 2D screen space), degenerate-triangle
  rejection, and clipping to the framebuffer.
- All operations clip to the framebuffer and never write outside it.

---

## 6. 3D rendering (`rasterizer`, `depth`) — alloc-gated

- `Vertex { position: Vec4 (clip space), color: Color, uv: Vec2 }`.
- `Rasterizer::draw_triangle(fb, v0, v1, v2)` — perspective-correct triangle
  rasterization:
  - perspective divide + viewport transform,
  - edge-function bounding-box traversal,
  - **perspective-correct attribute interpolation** (color; UV interpolation
    math is present and threaded through `Vertex.uv`),
  - depth testing and conditional depth write against a `DepthBuffer`,
  - handles degenerate triangles and `w == 0`, both winding orders.
- `DepthBuffer` (alloc) — Z-buffer storing NDC depth (`+1.0` farthest), with
  `new`, `with_stride`, `clear`, `depth`, `test` (less-than), and `set_depth`
  (conditional write).
- A fixed bug is guarded by a regression test: vertex colors are 0–255 and are
  converted to `u8` in the perspective-correct path (an earlier version passed
  them to a 0–1 API and clamped to white).

---

## 7. 3D rendering facade (`renderer`) — std-gated

- `Camera { eye, target, up, fovy_radians, near, far }` — `new`,
  `default_front`, `view_projection(aspect)`.
- `Triangle { a, b, c, color_a, color_b, color_c }` — world-space positions +
  per-vertex colors.
- `Renderer` — holds a camera; `draw_triangle`/`draw_triangles` transform by
  view-projection and rasterize with depth testing. Performs **no I/O**; it is a
  pure rendering facade. Works with any `Framebuffer`, including padded strides
  (as an OS kernel would supply).
- The facade is `std`-gated (it builds std camera matrices); the underlying
  rasterizer/depth core is `alloc`-gated and the 2D path is `no_std`.

---

## 8. Lighting & shading (`shading`) — alloc-gated

- `Material { base, specular, shininess }` — `new`, `with_specular`.
- `PointLight { position, ambient, diffuse, specular }` — `new`.
- Functions (vectors must be normalized; all `no_std`-safe math):
  - `lambert(material, normal, to_light)` — diffuse (Lambert) contribution.
  - `ambient(material, ambient_light)` — ambient term.
  - `blinn_phong_specular(...)` — Blinn-Phong specular (half-vector).
  - `phong_specular(...)` — Phong specular (reflect vector).
  - `shade_phong_point(material, light, normal, to_light, to_view)` — combined
    ambient + diffuse + Blinn-Phong specular per point.
  - `reflect(i, n)` — reflection vector.
- Supports flat (per-face normal) and per-fragment (interpolated normal) shading
  workflows by supplying the appropriate normal.

---

## 9. Textures (`texture`) — alloc-gated

- `Texture` — 2D RGBA texture (`width`, `height`, flat `Vec<Color>`).
  - `new(width, height, pixels)`, `solid(w, h, color)`, `gradient(w, h, a, b)`.
  - `sample(u, v)` — **bilinear filtering by default**, or nearest via
    `set_bilinear(false)`; UVs wrap (repeat) out of range.
  - `set_bilinear`/`is_bilinear`.
- `Color::lerp_color(other, t)` — per-channel interpolation (used by gradients).

---

## 10. Performance engineering (`perf`) — std-gated

- `Tile { x, y, size }` and `TileIterator::new(width, height, tile_size)` /
  `next_tile()` — row-major tiled traversal (cache-friendly); `Tile` also
  exposes `clamped_ranges(width, height)` for bounds-check-free tiled loops.
- `Timer::start()/elapsed()/elapsed_ms()` — wall-clock timing.
- `bench(iters, f)` / `throughput(iters, f)` — benchmark harness returning
  `(total, per_iteration)` and `(iters/s, seconds/iteration)` respectively,
  using `std::hint::black_box` to prevent optimizer elision.
- `OpsCounter` — simple operation counter.
- Honest note: for tight, stride-free buffers, naive row-major can be faster
  than tiled (the tiled path adds iterator/clamp overhead with no per-tile state
  to reuse); tiling benefits appear with padded strides or per-tile working
  state. `examples/phase5.rs` measures this and prints which method is faster.

---

## 11. Host output (`output`) — std-only

- `output::ppm` — binary PPM (`P6`) writer:
  - `write_ppm(fb, writer)` — write to any `std::io::Write` sink.
  - `save_ppm(fb, path)` — write to a file, creating parent directories.
- Output is decoupled from rendering: the core never imports `output`.

---

## 12. Stable rendering facade & integration (`renderer`)

See §7. In short: a minimal, documented `Renderer`/`Camera`/`Triangle` API that
keeps rendering separate from platform output and works with padded-stride
caller buffers, suitable for external OS/kernel integration (which would supply a
linear framebuffer via `Framebuffer::from_slice`).

---

## 13. Bundled examples (`examples/`)

All examples render to `out/*.ppm` and demonstrate the corresponding capabilities:

- `phase1` (a.k.a. `hello_gradient`) — gradient fill + clipped rectangles.
- `phase2` — 2D: wireframe star (Bresenham), transformed square (Mat3 + two
  triangles with barycentric color), gradient triangle.
- `phase3` — 3D: perspective-correct tetrahedron with per-face colors + Z-buffer.
- `phase4` — advanced: lit/textured cube (Lambert + Blinn-Phong, bilinear
  texture, per-face normals).
- `phase5` — performance: tiled fill + naive-vs-tiled benchmark (run `--release`).
- `phase6` — engine maturity: stable `Renderer` facade + padded-stride
  (kernel-style) framebuffer, output decoupled.

Run e.g.:
```bash
cargo run --release --example phase4
cargo run --release --example phase5
cargo run --example phase6
```

---

## 14. Testing & verification

- 51 unit tests pass by default; the suite covers color pack/unpack across all
  formats, framebuffer stride/padding and clipping, 2D line/triangle rasterization
  (including clipping and degenerate cases), 3D perspective-correct color with
  varying `w` (regression-guarded), Z-buffer depth testing, lighting terms,
  texture bilinear vs nearest and UV wrapping, `Mat3`/`Mat4` transforms,
  `TileIterator` coverage/clamping (including a negative-origin overflow fix),
  and the `Renderer` facade (shaded output, depth occlusion, padded stride).
- Verified builds: default (`std`), `alloc`-only, and pure `no_std`.
- Example outputs are written to `out/` (git-ignored).

---

## 15. Known limitations / not yet implemented

To be precise about what the engine does **not** yet do:

- **No mipmapping** — `Texture` supports nearest and bilinear sampling only
  (no mip levels, no anisotropic filtering).
- **No texture sampling wired into the 3D rasterizer** — `Vertex.uv` and the
  interpolation math exist, but the rasterizer does not yet sample a `Texture`
  per-fragment; texture mapping is demonstrated via `shading`/example-level
  blending (phase4) rather than a built-in sampler path.
- **No lighting/surface models beyond point lights + Lambert/Phong/Blinn-Phong** —
  no directional/spot lights, no PBR, no shadow maps.
- **No backface culling, no scissor/clipping planes beyond framebuffer bounds** —
  clipping is screen-space (framebuffer bounds) only; no near-plane clipping,
  no arbitrary clip rectangles.
- **No multisampling/anti-aliasing**, no depth textures, no stencil.
- **No SIMD vectorization or multithreading** yet — `perf` provides tooling and
  tiling structures, but the rasterizers are scalar single-threaded. (Phase 5 is
  infrastructure, not yet applied acceleration.)
- **Mesh/index buffers** — `mesh::Mesh`, `MeshVertex`, `IndexBuffer` introduced in Phase 8 (cube, plane, from_triangles, hand-built quads).
- **Scene management** — `mesh::Scene`, `SceneObject`, `Transform`, `Material`, `Camera` render multi-object scenes with depth testing and backface culling.
- **`Mat3::rotation` and camera/projection matrices that need trig/sqrt
  (`look_at`, `perspective`, `Vec3::length/normalize`) are `std`-gated**; the
  `no_std` core provides orthographic projection and translation/scale but not
  those trig-based constructors (a `no_std` math backend would be needed for
  freestanding trig).
- **`mytest` is a scratch example** and is not part of the documented demo set.

---

## 16. Quick capability summary

| Capability | Status | Module / feature |
|---|---|---|
| 2D lines (Bresenham) | ✅ | `draw2d` / no_std |
| 2D triangle rasterization + barycentric color | ✅ | `draw2d` / no_std |
| 3D perspective-correct triangle rasterization | ✅ | `rasterizer` / alloc |
| Z-buffering (depth test/write) | ✅ | `depth` / alloc |
| Camera (look-at) + perspective/orthographic projection | ✅ (trig ones std) | `math` / std for trig |
| 2D affine transforms (`Mat3`) | ✅ | `math` |
| Lambert / Phong / Blinn-Phong shading | ✅ | `shading` / alloc |
| Textures (nearest/bilinear, wrap) | ✅ | `texture` / alloc |
| Texture sampling in rasterizer | ⚠️ partial (UV interpolate; sampler not wired) | `rasterizer` + `texture` |
| Mipmapping / anisotropic filtering | ❌ | — |
| Stable render facade, output decoupled | ✅ | `renderer` / std |
| Tiled traversal, timing, benchmarks | ✅ (infrastructure) | `perf` / std |
| SIMD / multithreaded rendering | ❌ (not yet) | — |
| Indexed mesh buffers | ✅ | `mesh::Mesh`, `MeshVertex`, `IndexBuffer` (Phase 8) |
| Padded-stride / kernel framebuffer integration | ✅ | `framebuffer` / `renderer` |
| Pure `no_std` core (2D + math + buffers) | ✅ | default/no_std build |
