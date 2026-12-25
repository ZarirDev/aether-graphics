# Aether SDK — Usage Guide

Aether is a portable, low-level 3D graphics engine written in Rust. It provides
a CPU software rasterizer with optional GPU (wgpu/Vulkan/DX12/Metal) acceleration,
and is distributed as a **hybrid SDK**:

- **Rust crate** — idiomatic API, zero-FFI overhead, for Rust consumers.
- **C ABI shared library** (`aether.dll` / `aether.so` / `aether.dylib`) —
  language-neutral, drag-and-drop binary for C/C++/Python/etc. consumers.
- **C header** (`aether.h`) — declarations for all C ABI functions.

The two APIs cover the same functionality. Rust consumers link the crate
directly; non-Rust consumers load the shared library and call through the C ABI.

## 1. Feature flags & build

| Feature | Description | Default |
|---------|-------------|---------|
| `std` | Standard library, math libm helpers, `output::ppm` | Yes |
| `alloc` | Heap-allocated buffers (`OwnedFramebuffer`, `DepthBuffer`, meshes, textures) | Implied by `std` |
| `gpu` | GPU-accelerated backend via `wgpu` (`GpuContext`, `GpuRenderer`) | No |
| `ffi` | C ABI layer (`src/ffi.rs`) and `aether.h` | No |

Build the Rust crate:
```bash
cargo build --release                    # default features (std)
cargo build --release --features gpu     # include GPU backend
cargo build --release --features ffi     # include C ABI (implies std)
cargo build --release --features gpu,ffi # full SDK
```

Build the shared library (always emits `cdylib` + `rlib`):
```bash
cargo build --release --features ffi      # libaether.so / .dll / .dylib + libaether.rlib
cargo build --release --features gpu,ffi  # full SDK with GPU
```

Output (Linux example):
```
target/release/libaether.so   # shared library (drag into your project)
target/release/libaether.rlib # static Rust library
```

## 2. Rust quick start

```rust
use aether::color::{Color, PixelFormat};
use aether::framebuffer::OwnedFramebuffer;
use aether::output::ppm::save_ppm;

let mut owned = OwnedFramebuffer::new(640, 360, PixelFormat::Rgba8888)?;
let mut fb = owned.as_framebuffer_mut();

fb.clear(Color::BLACK);
fb.fill_rect(100, 80, 200, 120, Color::RED);
save_ppm(&fb, "out/frame.ppm")?;
```

Render a 3D scene with lighting and shadows (GPU path):
```rust
use aether::color::Color;
use aether::gpu::{GpuContext, GpuRenderer};
use aether::math::Vec3;
use aether::mesh::{Camera, Material, Mesh, Scene, Transform};
use aether::shading::DirectionalLight;

let ctx = GpuContext::new().await?;                 // requires `gpu` feature
let mut renderer = GpuRenderer::new(&ctx, 640, 360, 512)?;

let mut scene = Scene::new();
scene.object(Mesh::cube(1.0),
    Transform::translation(Vec3::new(0.0, 0.5, 0.0)),
    Material::new(Color::rgb(200, 120, 60)));
scene.object(Mesh::plane(10.0),
    Transform::translation(Vec3::new(0.0, -0.5, 0.0)),
    Material::new(Color::rgb(60, 80, 120)));

let light = DirectionalLight::new(
    Vec3::new(-0.5, -1.0, -0.8),
    Color::rgb(40, 40, 50),
    Color::rgb(255, 240, 220),
    Color::rgb(255, 255, 255),
);
let camera = Camera::new(
    Vec3::new(4.0, 3.0, 6.0),
    Vec3::new(0.0, 0.5, 0.0),
    Vec3::Y,
    60.0_f32.to_radians(),
    0.1,
    100.0,
);

let fb = renderer.render_scene(
    &scene, &camera, &light,
    Vec3::new(0.0, 0.5, 0.0),
    8.0,
)?;
save_ppm(fb.as_framebuffer_mut(), "out/scene.ppm")?;
```

## 3. C quick start

Link against `libaether.so` (Linux), `aether.dll` (Windows), or
`aether.dylib` (macOS), include `aether.h`:

```c
#include "aether.h"
#include <stdio.h>

int main(void) {
    /* Create a 640x360 RGBA framebuffer */
    aether_framebuffer_t* fb = aether_fb_new(640, 360, AETHER_PIXEL_FORMAT_RGBA8888);
    if (!fb) return 1;

    /* Clear to dark blue */
    aether_color_t blue = aether_color_rgb(0, 0, 128);
    aether_fb_clear(fb, blue);

    /* Fill a red rectangle */
    aether_color_t red = aether_color_rgb(255, 0, 0);
    aether_fb_fill_rect(fb, 100, 80, 200, 120, red);

    /* Save as PPM */
    aether_error_t err = aether_fb_save_ppm(fb, "out/frame.ppm");
    if (err != AETHER_OK) return 1;

    aether_fb_destroy(fb);
    printf("Frame saved to out/frame.ppm\n");
    return 0;
}
```

Build and run (Linux):
```bash
gcc -o consumer consumer.c -L. -laether -Wl,-rpath,.
LD_LIBRARY_PATH=. ./consumer
```

## 4. Module-by-module Rust API reference

### `aether::color`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `PixelFormat` | `Argb8888`, `Xrgb8888`, `Rgba8888`, `Bgra8888` | always |
| `Color { r, g, b, a: u8 }` | 8-bit RGBA color | always |
| `Color::BLACK / WHITE / RED / GREEN / BLUE / TRANSPARENT` | predefined constants | always |
| `Color::rgb(r, g, b)` | opaque color | always |
| `Color::rgba(r, g, b, a)` | color with alpha | always |
| `Color::from_f32(r, g, b, a)` | normalized `[0.0, 1.0]` channels | always |
| `Color::pack(self, format)` | pack to `u32` per `PixelFormat` | always |
| `Color::unpack(packed, format)` | unpack from `u32` per `PixelFormat` | always |

### `aether::framebuffer`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `BufferError` | `ZeroDimension`, `StrideTooSmall`, `SizeOverflow` | always |
| `Framebuffer<'a>` | stride-aware pixel view over caller memory | always |
| `Framebuffer::from_slice(pixels, w, h, stride, format)` | wrap existing buffer | always |
| `fb.clear(color)` | fill entire framebuffer | always |
| `fb.set_pixel(x, y, color)` | set one pixel | always |
| `fb.get_pixel(x, y)` -> `Option<Color>` | read one pixel | always |
| `fb.fill_rect(x, y, w, h, color)` | clipped rectangle fill | always |
| `fb.width() / fb.height()` | dimensions | always |
| `fb.row_mut(y)` -> `Option<&mut [u32]>` | mutable row slice | always |
| `OwnedFramebuffer` | heap-allocated framebuffer owning pixels | `alloc` |
| `OwnedFramebuffer::new(w, h, format)` | allocate black framebuffer | `alloc` |
| `owned.as_framebuffer_mut()` -> `Framebuffer` | mutable view | `alloc` |

### `aether::math`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `Vec2 { x, y }` / `Vec2i { x, y }` / `Vec3 { x, y, z }` / `Vec4 { x, y, z, w }` | vectors | `alloc` |
| `Vec3::ZERO / Vec3::X / Vec3::Y / Vec3::Z` | unit vectors | `alloc` |
| `Vec3::new(x, y, z)` / `Vec3::from_point(p)` | constructors | `alloc` |
| `Vec3::dot(other)` / `Vec3::cross(other)` | vector ops | `alloc` |
| `Vec3::normalize_or_zero()` | unit normalization | `alloc` |
| `Mat3 { cols: [[f32;3];3] }` | 3x3 column-major matrix | `alloc` |
| `Mat4 { cols: [[f32;4];4] }` | 4x4 column-major matrix | `alloc` |
| `Mat4::IDENTITY` | identity matrix | `alloc` |
| `Mat4::look_at(eye, target, up)` | right-handed view matrix | `alloc` |
| `Mat4::perspective(fovy, aspect, near, far)` | perspective projection | `alloc` |
| `Mat4::orthographic(l, r, b, t, n, f)` | orthographic projection | `alloc` |
| `Mat4::translation(x, y, z)` | translation matrix | `alloc` |
| `Mat4::rotation_x/y/z(angle)` | rotation matrices | `alloc` |
| `Mat4::scale(x, y, z)` | scale matrix | `alloc` |

### `aether::draw2d`

| Function | Description | Feature |
|----------|-------------|---------|
| `draw_line(fb, x0, y0, x1, y1, color)` | Bresenham line | always |
| `draw_triangle(fb, v0, v1, v2)` | edge-function triangle, barycentric color | always |
| `Vertex2D { position: Vec2, color: Color }` | 2D vertex | always |

### `aether::rasterizer`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `Vertex { position: Vec4, color: Color, uv: Vec2 }` | clip-space vertex | `alloc` |
| `LitVertex { position, world_pos, world_normal, color, uv }` | lit vertex | `alloc` |
| `Rasterizer::new(depth)` | create rasterizer with depth buffer | `alloc` |
| `rasterizer.draw_triangle(fb, v0, v1, v2)` | perspective-correct textured | `alloc` |
| `rasterizer.draw_triangle_textured(fb, v0, v1, v2, tex, cull)` | textured with backface culling | `alloc` |
| `rasterizer.draw_triangle_lit(...)` | Blinn-Phong + shadows | `alloc` |

### `aether::depth`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `DepthBuffer::new(w, h)` | allocate Z-buffer (`+1.0` farthest) | `alloc` |
| `DepthBuffer::with_stride(w, h, stride)` | padded row stride | `alloc` |
| `depth.clear()` | reset to far plane | `alloc` |
| `depth.set_depth(x, y, value)` -> `bool` | conditional depth write | `alloc` |
| `depth.test(x, y, value)` -> `bool` | depth test only | `alloc` |
| `depth.depth(x, y)` -> `Option<f32>` | read stored depth | `alloc` |

### `aether::shading`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `Material { base, specular, shininess }` | surface material | `alloc` |
| `Material::new(base)` / `with_specular(base, specular, shininess)` | constructors | `alloc` |
| `PointLight { position, ambient, diffuse, specular }` | point light | `alloc` |
| `DirectionalLight { direction, ambient, diffuse, specular }` | directional light | `alloc` |
| `DirectionalLight::to_light()` -> `Vec3` | unit vector toward light | `alloc` |
| `lambert(material, normal, to_light)` -> `Color` | diffuse contribution | `alloc` |
| `phong_specular(material, normal, to_light, to_view)` -> `Color` | Phong specular | `alloc` |
| `blinn_phong_specular(...)` -> `Color` | Blinn-Phong specular | `alloc` |
| `ambient(material, ambient_light)` -> `Color` | ambient contribution | `alloc` |
| `shade_phong_point(material, light, normal, to_light, to_view)` -> `Color` | full Phong shading | `alloc` |
| `reflect(i, n)` -> `Vec3` | vector reflection | `alloc` |

### `aether::texture`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `Texture::new(w, h, pixels)` | from flat `Vec<Color>` | `alloc` |
| `Texture::solid(w, h, color)` | solid color | `alloc` |
| `Texture::gradient(w, h, a, b)` | gradient | `alloc` |
| `texture.sample(u, v)` -> `Color` | UV sample, repeat wrap | `alloc` |
| `texture.set_bilinear(on)` | enable/disable filtering | `alloc` |
| `texture.is_bilinear()` -> `bool` | query filter mode | `alloc` |
| `texture.width() / texture.height()` | dimensions | `alloc` |

### `aether::mesh`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `MeshVertex { position, normal, uv, color }` | object-space vertex | `alloc` |
| `MeshVertex::new(...) / plain(position, color)` | constructors | `alloc` |
| `IndexBuffer::new() / from_slice(...) / from_vec(...)` | `u32` index list | `alloc` |
| `Mesh::new(vertices, indices)` / `from_triangle_lists(...)` | mesh | `alloc` |
| `Mesh::from_triangles(triangles)` | flat-shaded triangle list | `alloc` |
| `Mesh::triangle(a, b, c)` | single triangle | `alloc` |
| `Mesh::cube(size)` | 24-vertex, 12-triangle cube | `alloc` |
| `Mesh::plane(size)` | single quad in XZ plane | `alloc` |
| `mesh.vertices() / mesh.indices()` | data access | `alloc` |
| `mesh.triangle_count() / vertex_count() / index_count()` | counts | `alloc` |
| `mesh.bounds()` -> `Option<(Vec3, Vec3)>` | AABB in object space | `alloc` |
| `Transform { position, rotation, scale }` | Euler transform | `alloc` |
| `Transform::new(...) / translation(...) / rotation(...) / scaling(...)` | constructors | `alloc` |
| `transform.matrix()` -> `Mat4` | model matrix | `std` |
| `Material { albedo, texture, specular, shininess }` | scene material | `alloc` |
| `Material::new(...) / with_specular(...) / with_texture(...) / with_texture_and_specular(...)` | constructors | `alloc` |
| `SceneObject::new(mesh, transform, material)` | scene object | `alloc` |
| `Camera { eye, target, up, fovy_radians, near, far }` | perspective camera | `alloc` |
| `Camera::new(...) / default_front()` | constructors | `alloc` |
| `camera.view_projection(aspect)` -> `Mat4` | view-projection matrix | `std` |
| `Scene::new()` / `scene.add(object)` / `scene.object(...)` | scene container | `alloc` |
| `scene.objects() / scene.len() / scene.is_empty() / scene.clear()` | query/modify | `alloc` |
| `scene.draw(fb, depth, camera)` -> `usize` | render all objects | `std` |
| `scene.draw_lit_with_shadows(fb, depth, camera, light, shadow_map)` -> `usize` | lit + shadows | `std` |

### `aether::renderer`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `Camera { eye, target, up, fovy_radians, near, far }` | stable camera | `std` |
| `Camera::new(...) / default_front() / view_projection(aspect)` | constructors | `std` |
| `Triangle { a, b, c, color_a, color_b, color_c }` | colored triangle | `std` |
| `Renderer::new(camera) / default_camera()` | renderer facade | `std` |
| `renderer.draw_triangle(fb, depth, tri)` | single triangle | `std` |
| `renderer.draw_triangles(fb, depth, tris)` | multiple triangles | `std` |

### `aether::shadow`

| Type / function | Description | Feature |
|-----------------|-------------|---------|
| `ShadowMap::new(w, h, light_vp)` | depth shadow map | `alloc` |
| `ShadowMap::from_directional_light(...)` | orthographic light frustum | `std` |
| `shadow.clear()` / `shadow.rasterize_depth_triangle(...)` | depth pass | `alloc` |
| `shadow.sample_pcf(world_pos, ndotl)` -> `f32` | 3×3 PCF visibility | `alloc` |

### `aether::perf` (std only)

| Type / function | Description |
|-----------------|-------------|
| `Timer::start() / elapsed() / elapsed_ms()` | wall-clock timing |
| `bench(iters, f)` -> `(Duration, Duration)` | benchmark harness |
| `throughput(iters, f)` -> `(f32, f32)` | iters/s and seconds/iter |
| `Tile { x, y, size }` / `TileIterator::new(w, h, tile)` | tiled traversal |
| `Tile::clamped_ranges(w, h)` | per-tile clamped ranges |
| `OpsCounter` | operation counter |

### `aether::output::ppm` (std only)

| Function | Description |
|----------|-------------|
| `save_ppm(fb, path)` -> `io::Result<()>` | write framebuffer to PPM file |
| `write_ppm(fb, writer)` -> `io::Result<()>` | write to any `std::io::Write` |

### `aether::gpu` (gpu feature)

| Type / function | Description |
|-----------------|-------------|
| `GpuContext::new()` -> `Result<GpuContext, String>` | init wgpu device/queue |
| `ctx.adapter_name()` -> `&str` | GPU adapter name |
| `ctx.clear_to_framebuffer(w, h, r, g, b)` -> `Result<OwnedFramebuffer, BufferError>` | GPU clear + readback |
| `GpuRenderer::new(ctx, w, h, shadow_res)` -> `Result<GpuRenderer, String>` | reusable GPU renderer |
| `renderer.render_scene(scene, camera, light, shadow_center, shadow_half_extent)` -> `Result<OwnedFramebuffer, BufferError>` | 2-pass shadow + Blinn-Phong render |
| `renderer.shadow_bias` / `renderer.shadow_slope_bias` | shadow bias tuning |
| `renderer.clear_color` | background clear color |

## 5. C ABI reference

All functions are `extern "C"`. Handles own heap-allocated objects; call the
matching `*_destroy` to free. POD types (`aether_vec3_t`, `aether_mat4_t`,
`aether_color_t`, ...) are passed by value.

**Engine initialization / shutdown:** The library is stateless — there is no
global engine object to initialize or shut down. All resources are created
through constructor functions and freed through matching destructors. No
`aether_init()` or `aether_shutdown()` is required.

**Ownership rules:** Every `*_new` / `*_create` transfers ownership to the
caller, who must call the matching `*_destroy`. Functions that take a handle
as an argument **borrow** it unless stated otherwise — the caller retains
ownership and must still destroy it. Specifically:

- `aether_scene_add(scene, obj)` **borrows** `obj` (clones it into the scene);
  `obj` remains valid and must still be destroyed by the caller. Modifying
  `obj` after `scene_add` does **not** affect the scene's copy; use
  `aether_scene_set_object_transform` / `aether_scene_set_object_material`
  with the object's index to modify it in the scene.
- `aether_scene_object_new(mesh, transform, material)` **borrows** `mesh`,
  `transform`, and `material` (clones their data); those handles remain valid.
- `aether_material_with_texture(albedo, tex)` **borrows** `tex` (clones it);
  the texture handle remains valid.
- Passing NULL to any function returns `AETHER_NULL_POINTER` (or NULL for
  constructors). Destroying NULL is safe (no-op).

**Panic safety:** Every exported function catches Rust panics at the FFI
boundary and returns an error code / NULL instead of unwinding into C. A panic
crossing an `extern "C"` boundary is undefined behavior, so this containment is
essential for safe consumption from C/C++/Python.

| Function | Description |
|----------|-------------|
| `aether_vec2_new(x, y)` / `vec3_new` / `vec4_new` | vector constructors |
| `aether_color_rgb(r, g, b)` / `color_rgba` / `color_from_f32(...)` | color constructors |
| `aether_mat4_identity()` / `look_at(...)` / `perspective(...)` / `orthographic(...)` / `translation(...)` / `rotation_x/y/z(...)` / `scale(...)` / `mul(a, b)` | matrix ops |
| `aether_fb_new(w, h, format)` -> handle | create framebuffer |
| `aether_fb_destroy(fb)` | free framebuffer |
| `aether_fb_clear(fb, color)` / `set_pixel(fb, x, y, color)` / `get_pixel(fb, x, y, &out)` / `fill_rect(fb, x, y, w, h, color)` | pixel ops |
| `aether_fb_get_pixels(fb)` -> `const uint32_t*` | raw pixel pointer (valid for fb lifetime) |
| `aether_fb_width(fb)` / `aether_fb_height(fb)` | dimensions |
| `aether_fb_save_ppm(fb, path)` | write PPM |
| `aether_depth_new(w, h)` / `destroy` / `clear` / `set_depth(x, y, v)` / `get_depth(x, y, &out)` | depth buffer |
| `aether_vertex_new(position, normal, uv, color)` -> POD | mesh vertex POD |
| `aether_mesh_new(verts, nverts, indices, nindices)` -> handle | mesh from arrays |
| `aether_mesh_destroy(mesh)` / `mesh_cube(size)` / `mesh_plane(size)` / `mesh_triangle(...)` | mesh ops |
| `aether_transform_new(pos, rot, scale)` / `destroy` / `translation(...)` / `rotation(...)` / `scaling(...)` | transform |
| `aether_material_new(albedo)` / `with_specular(...)` / `with_texture(albedo, tex)` / `destroy` | material |
| `aether_texture_solid(w, h, color)` / `gradient(w, h, a, b)` / `destroy` / `set_bilinear(tex, on)` | texture |
| `aether_dir_light_new(dir, ambient, diffuse, specular)` / `destroy` | directional light |
| `aether_camera_new(eye, target, up, fovy, near, far)` / `destroy` / `default_front()` | camera |
| `aether_scene_object_new(mesh, transform, material)` / `destroy` | scene object (borrows mesh/transform/material) |
| `aether_scene_object_set_transform(obj, transform)` | modify object's transform |
| `aether_scene_object_set_material(obj, material)` | modify object's material |
| `aether_scene_new()` / `destroy` / `scene_add(scene, obj)` / `scene_clear(scene)` / `scene_len(scene)` | scene (scene_add borrows obj) |
| `aether_scene_set_object_transform(scene, index, transform)` | modify object in scene by index |
| `aether_scene_set_object_material(scene, index, material)` | modify object in scene by index |
| `aether_scene_draw(scene, fb, depth, camera)` -> uint | CPU render scene into framebuffer |
| `aether_scene_draw_lit_with_shadows(scene, fb, depth, camera, light, shadow)` -> uint | CPU lit render with PCF shadows |
| `aether_renderer_new()` / `destroy` | CPU renderer |
| `aether_renderer_draw_triangle(r, fb, depth, &tri)` | draw one triangle (takes `const aether_triangle_t*`) |
| `aether_shadow_new(w, h, light_vp)` -> handle | create shadow map from light-space matrix |
| `aether_shadow_from_directional_light(w, h, light, cx,cy,cz, half_extent, dist, near, far)` -> handle | create shadow map from directional light |
| `aether_shadow_destroy(sm)` / `clear` / `width` / `height` | shadow map ops |
| `aether_shadow_set_bias(sm, bias)` | set constant depth bias (shadow acne control) |
| `aether_shadow_set_slope_bias(sm, slope_bias)` | set slope-scaled bias multiplier |
| `aether_shadow_rasterize_depth_triangle(sm, v0x,v0y,v0z,v0w, v1x,..., v2x,...)` | rasterize triangle depth into shadow map |
| `aether_shadow_sample_pcf(sm, wx,wy,wz, ndotl)` -> float | 3×3 PCF shadow visibility (1.0=lit, 0.0=shadowed) |
| `aether_gpu_ctx_new()` / `destroy` / `adapter_name(ctx)` | GPU context (requires `gpu` feature) |
| `aether_gpu_string_free(s)` | free adapter name string (requires `gpu` feature) |
| `aether_gpu_renderer_new(ctx, w, h, shadow_res)` / `destroy` / `render_scene(...)` -> fb handle | GPU renderer (requires `gpu` feature) |

Error code `AETHER_OK` (0) means success. Constructors return NULL on failure.
`aether_gpu_*` functions return NULL when built without the `gpu` feature.

**Point lights:** `PointLight` is defined in the Rust API (`aether::shading::PointLight`)
but is not yet wired into the scene rendering pipeline. Only directional lights
are used by `aether_scene_draw_lit_with_shadows`. A `aether_point_light_new`
function is intentionally **not** exposed through the C ABI until point light
rendering is implemented.

Returned C strings (e.g. `aether_gpu_ctx_adapter_name`) are heap-allocated
and owned by the caller. Call `aether_gpu_string_free()` to release them.
Do not free them with `free()` or any other allocator.

## 6. Linking per language

### C / C++
```bash
# Linux
gcc consumer.c -L. -laether -Wl,-rpath,.
# Windows (MSVC)
cl consumer.c aether.lib aether.dll
# macOS
clang consumer.c -L. -laether -Wl,-rpath,@loader_path
```
Include `aether.h` next to your source.

### Rust
Add as a path dependency:
```toml
[dependencies]
aether = { path = "/path/to/aether", features = ["std", "gpu"] }
```
Then `use aether::...` normally — zero FFI overhead.

### Python (ctypes)
```python
import ctypes
lib = ctypes.CDLL("./libaether.so")
lib.aether_fb_new.restype = ctypes.c_void_p
lib.aether_fb_new.argtypes = [ctypes.c_uint, ctypes.c_uint, ctypes.c_uint]
fb = lib.aether_fb_new(640, 360, 2)  # RGBA8888
# ... etc
```
Define `ctypes.Structure` subclasses matching the `aether_*_t` POD structs in
`aether.h`.

## 7. Drag-and-drop DLL guide

1. Build the SDK:
   ```bash
   cargo build --release --features gpu,ffi
   ```
2. Copy the artifacts next to your application:
   - Linux: `target/release/libaether.so`
   - Windows: `target/release/aether.dll` (+ `aether.lib` for MSVC linking)
   - macOS: `target/release/libaether.dylib`
3. Copy `aether.h` into your project.
4. Load the library at runtime (or link at build time) and call functions.

The shared library is self-contained: all Rust panics are caught at the FFI
boundary and returned as error codes. No Rust runtime is required on the
consumer side beyond what the shared library links.

## 8. Output folder convention

All examples write rendered frames into `out/<purpose>/` subfolders — never
loose in `/out`:

| Example | Output folder |
|---------|---------------|
| `phase1`–`phase8` | `out/` (single PPM per example) |
| `phase11` | `out/phase11_single.ppm`, `out/phase11_parallel_*.ppm` |
| `gpu_video` | `out/gpu_frames/frame_####.ppm` |
| `gpu_scene_editor` | `out/gpu_editor_frames/frame_####.ppm` |

This keeps `/out` from being cluttered with hundreds of frame files.

## 9. Examples index

Run with `cargo run --release --example <name> [--features <feat>]`:

| Example | Features | Description |
|---------|----------|-------------|
| `phase1` | std | Pixel/framebuffer smoke test |
| `phase2` | std | 2D lines and triangles |
| `phase3` | std | 3D tetrahedron + Z-buffer |
| `phase4` | std | Lit textured cube |
| `phase5` | std | Tiled traversal + benchmark |
| `phase6` | std | Renderer facade |
| `phase7` | std | Textured cube, culling, clipping |
| `phase8` | std | Multi-object scene |
| `phase11` | std | Parallel tile rendering |
| `gpu_video` | gpu | GPU clear + readback, 60 frames |
| `gpu_scene_editor` | gpu | GPU lit scene with shadows, 90 frames |

## 10. FAQ / limitations

**Q: Can I use the DLL from C++?**  
Yes — `aether.h` is C-compatible and works from C++ directly.

**Q: Do I need Rust installed to consume the shared library?**  
No. The shared library is a normal C-ABI dynamic library. Link it like any
other shared library.

**Q: Is the GPU backend required?**  
No. The CPU software rasterizer is the default and works without any GPU.
The `gpu` feature is optional and requires a Vulkan/DX12/Metal adapter at
runtime.

**Q: Can I pass Rust `Vec` or `String` across FFI?**  
No. Use pointer+length for arrays and `const char*` for strings. See the C ABI
reference above.

**Q: Who frees handles?**  
The caller. Every `*_new` / `*_create` returns a handle that must be freed
with the matching `*_destroy`. Returned `const char*` strings (e.g.
`adapter_name`) must not be freed by the caller.

**Q: Does `no_std` work?**  
The core crate is `#![no_std]`-compatible, but the `ffi` feature requires
`std`. Use `cargo check --no-default-features` for freestanding builds
(requires a `panic_handler` and `build-std` on nightly).
