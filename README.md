# Aether

**A portable 3D graphics engine SDK — CPU software rasterizer with optional GPU acceleration, exposed as a hybrid Rust crate + C ABI shared library.**

Aether is a standalone, low-level rendering engine that performs all graphics
computations on the CPU via a tested, perspective-correct software rasterizer,
with an optional GPU-accelerated backend (wgpu: Vulkan / DX12 / Metal). It is
designed to be embedded in other applications as a drag-and-drop shared library
(`aether.dll` / `aether.so` / `aether.dylib`) or used directly as a Rust crate.

## What Aether provides

- **Software rasterization** — perspective-correct triangle rendering, Z-buffer,
  backface culling, near-plane clipping, bilinear/nearest texture sampling.
- **Lighting & shading** — Lambert, Phong, Blinn-Phong, directional and point
  lights, directional shadow maps with 3×3 PCF soft filtering.
- **Scene model** — meshes, transforms, materials, cameras, scenes with
  per-object materials and transforms.
- **GPU acceleration** — optional `wgpu` backend for hardware-accelerated
  rendering with shadows and shading (`gpu` feature).
- **C ABI SDK** — stable language-agnostic API (`ffi` feature) consumable from
  C, C++, Python, or any language with C FFI support.
- **`#![no_std]`-compatible core** — the rendering core can be embedded in
  freestanding environments (OS kernels, bare metal) without `std`.

## Quick start

```bash
# Run unit tests
cargo test

# Run the 3D scene demo
cargo run --release --example phase8

# GPU-accelerated rendering with lighting and shadows
cargo run --release --example gpu_scene_editor --features gpu   # 90 frames -> out/gpu_editor_frames/
cargo run --release --example gpu_video --features gpu           # 60 frames -> out/gpu_frames/

# Build the shared library (SDK export)
cargo build --release --features ffi          # libaether.so / .dll / .dylib + libaether.rlib
cargo build --release --features gpu,ffi      # full SDK with GPU
```

## Using as a Rust crate

```toml
[dependencies]
aether = { path = "/path/to/aether", features = ["std", "gpu"] }
```

```rust
use aether::gpu::{GpuContext, GpuRenderer};
use aether::math::Vec3;
use aether::mesh::{Camera, Material, Mesh, Scene, Transform};
use aether::shading::DirectionalLight;

let ctx = GpuContext::new().await?;
let mut renderer = GpuRenderer::new(&ctx, 640, 360, 512)?;

let mut scene = Scene::new();
scene.object(Mesh::cube(1.0),
    Transform::translation(Vec3::new(0.0, 0.5, 0.0)),
    Material::new(Color::rgb(200, 120, 60)));
// ... add more objects ...

let fb = renderer.render_scene(&scene, &camera, &light,
    Vec3::new(0.0, 0.5, 0.0), 8.0)?;
```

## Using as a shared library (C/C++/Python/etc.)

```c
#include "aether.h"

aether_framebuffer_t* fb = aether_fb_new(640, 360, AETHER_PIXEL_FORMAT_RGBA8888);
aether_fb_clear(fb, aether_color_rgb(0, 0, 128));
aether_fb_fill_rect(fb, 100, 80, 200, 120, aether_color_rgb(255, 0, 0));
aether_fb_save_ppm(fb, "out/frame.ppm");
aether_fb_destroy(fb);
```

Build:
```bash
cargo build --release --features ffi
# Linux: target/release/libaether.so
# Windows: target/release/aether.dll + aether.lib
# macOS: target/release/libaether.dylib
```

Copy the shared library and `aether.h` into your project. See `USAGE.md` for
the complete API reference (Rust and C ABI), per-language linking instructions,
and a drag-and-drop DLL guide.

## Feature flags

| Feature | Description | Default |
|---------|-------------|---------|
| `std` | Standard library, math helpers, `output::ppm` | Yes |
| `alloc` | Heap-allocated buffers | Implied by `std` |
| `gpu` | GPU backend via `wgpu` | No |
| `ffi` | C ABI shared library export | No |

## Output convention

Examples write frames to `out/<purpose>/` subfolders (e.g.
`out/gpu_frames/`, `out/gpu_editor_frames/`) — never loose in `/out`.

## License

MIT OR Apache-2.0.
