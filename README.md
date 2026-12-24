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
cargo run --example hello_gradient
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

### Phase 2 — 2D Software Rendering *(Planned)*

**Expectations:**
- Pixel and line drawing (e.g., Bresenham's line algorithm).
- 2D triangle rasterization using edge functions / bounding-box traversal.
- 2D transformations (translation, rotation, scaling via `Mat3` / `Mat4`).
- Barycentric color interpolation across primitives.
- Screen-space primitive clipping.

**Expected Usage:**
- Construct 2D primitives and transform matrices, then rasterize directly into any `Framebuffer<'a>` using scanline/bounding-box loops.

---

### Phase 3 — 3D Rendering *(Planned)*

**Expectations:**
- 3D camera transformations (view matrix / look-at).
- Perspective and orthographic projection matrices.
- 3D triangle rasterization with perspective-correct attribute interpolation.
- Depth buffering (`DepthBuffer` / Z-buffer) for visibility determination.
- Basic texture mapping (UV coordinates and nearest/bilinear sampling).

**Expected Usage:**
- Supply a `Framebuffer<'a>` and a matching depth buffer, transform 3D meshes through model-view-projection matrices, and rasterize indexed triangles.

---

### Phase 4 — Advanced Rendering *(Planned)*

**Expectations:**
- Lighting models (ambient, diffuse, specular / Phong or Blinn-Phong).
- Shading pipelines (flat, Gouraud, and per-pixel/Phong shading).
- Texture filtering (bilinear, mipmapping).
- Improved rasterization and programmable-style vertex/fragment stages in Rust.

**Expected Usage:**
- Configure materials, lights, and vertex/fragment shaders as Rust traits or closures executed by the CPU rasterizer.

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
