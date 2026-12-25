# Phase 12 — Aether Hybrid SDK (Rust crate + C-ABI shared library)

## Status
**Implementation-ready.** All design decisions resolved. User confirmed: hybrid SDK (single crate with `ffi` feature), hand-written USAGE.md examples, all three platforms (Windows DLL / Linux .so / macOS .dylib), single `aether` crate (not split into `aether` + `aether-ffi`).

## Goal
Turn Aether into a consumable graphics engine SDK:
1. Rust crate (idiomatic API, zero-FFI overhead for Rust consumers).
2. C ABI `cdylib` (`aether.dll` / `aether.so` / `aether.dylib`) for C/C++/Python/etc. consumers — drag-and-drop binary.
3. `USAGE.md` documenting every public Rust function and every C ABI function.
4. Updated `README.md` (standard project readme, phases removed).
5. Updated `.gitignore`.

## Design decisions (resolved)
- **Single crate**, `ffi` feature gates the C ABI module. `crate-type = ["cdylib", "rlib"]` unconditionally (emits both always; `cdylib` without `gpu`/`ffi` just has no GPU/FFI symbols).
- **Opaque handles** as `*mut T` where `T` is `#[repr(C)] pub struct Name { _private: [u8; 0] }`. Every `*_new`/`*_create` returns a handle; every `*_destroy` frees it. Caller owns the handle.
- **POD types by value**: `aether_vec2_t`, `aether_vec3_t`, `aether_vec4_t`, `aether_mat4_t` (column-major `[[f32;4];4]`), `aether_color_t` (`{r,g,b,a: u8}`).
- **Errors**: `aether_error_t` enum returned by fallible ops; constructors return NULL handle on failure. No `Result` or `String` crosses FFI.
- **Strings**: C `const char*` paths read via `CStr`; adapter name returned as `*const c_char` valid while context alive.
- **Arrays**: passed as `ptr + len`, copied into Rust-owned Vecs inside FFI. Caller retains ownership of input arrays.
- **Existing Rust API untouched** — no refactoring, no removals. 80 tests must still pass.

## Files to create / modify

| File | Action |
|------|--------|
| `Cargo.toml` | Add `ffi` feature, `[lib] crate-type`, `cdylib`+`rlib` |
| `src/lib.rs` | Gate `pub mod ffi;` behind `#[cfg(feature = "ffi")]` |
| `src/ffi.rs` | **NEW** — complete C ABI layer (~500 lines) |
| `USAGE.md` | **NEW** — full API reference (~400 lines) |
| `README.md` | **REWRITE** — standard project readme, remove phase list |
| `.gitignore` | **UPDATE** — add `target/`, `out/`, `*.dll`, `*.so`, `*.dylib`, etc. |

## Exact implementation specification

### 1. Cargo.toml
Add after the `gpu` feature line:
```
ffi = ["std"]
```
Add `[lib]` section before `[[example]]`:
```
[lib]
name = "aether"
path = "src/lib.rs"
crate-type = ["cdylib", "rlib"]
```
`wgpu` and `pollster` are already optional — keep as-is.

### 2. src/lib.rs
Add near the bottom (after `pub mod gpu;`):
```rust
#[cfg(feature = "ffi")]
pub mod ffi;
```

### 3. src/ffi.rs — C ABI layer
Full signature specification below. Use `std::os::raw::{c_char, c_int, c_uint, c_float, c_void}`. All extern functions are `extern "C"`. All handle types are `#[repr(C)] pub struct Name { _private: [u8; 0] }`.

**POD types (by value):**
```rust
#[repr(C)] pub struct aether_vec2_t { pub x: c_float, pub y: c_float }
#[repr(C)] pub struct aether_vec3_t { pub x: c_float, pub y: c_float, pub z: c_float }
#[repr(C)] pub struct aether_vec4_t { pub x: c_float, pub y: c_float, pub z: c_float, pub w: c_float }
#[repr(C)] pub struct aether_mat4_t { pub cols: [[c_float; 4]; 4] }
#[repr(C)] pub struct aether_color_t { pub r: u8, pub g: u8, pub b: u8, pub a: u8 }
```

**Error enum:**
```rust
#[repr(C)] pub enum aether_error_t { AETHER_OK = 0, AETHER_INVALID_ARG, AETHER_OUT_OF_MEMORY, AETHER_UNSUPPORTED, AETHER_GPU_ERROR, AETHER_NULL_POINTER }
```

**Opaque handles:**
`aether_scene_t`, `aether_scene_object_t`, `aether_mesh_t`, `aether_mesh_vertex_t`, `aether_camera_t`, `aether_transform_t`, `aether_material_t` (mesh::Material), `aether_texture_t`, `aether_directional_light_t`, `aether_framebuffer_t` (OwnedFramebuffer), `aether_depth_buffer_t`, `aether_shadow_map_t`, `aether_gpu_context_t`, `aether_gpu_renderer_t`, `aether_renderer_t` (CPU renderer).

**Helper conversions (internal, not extern):**
- `aether_vec3_t` <-> `crate::math::Vec3`
- `aether_color_t` <-> `crate::color::Color`
- `aether_mat4_t` <-> `crate::math::Mat4` (cols layout matches)
- `CStr` -> Rust `&str` for paths

**Extern "C" functions — Math/Color:**
```
aether_vec2_new(x, y) -> aether_vec2_t
aether_vec3_new(x, y, z) -> aether_vec3_t
aether_vec4_new(x, y, z, w) -> aether_vec4_t
aether_color_rgb(r, g, b) -> aether_color_t
aether_color_rgba(r, g, b, a) -> aether_color_t
aether_color_from_f32(r, g, b, a) -> aether_color_t
aether_mat4_identity() -> aether_mat4_t
aether_mat4_look_at(eye, target, up) -> aether_mat4_t
aether_mat4_perspective(fovy, aspect, near, far) -> aether_mat4_t
aether_mat4_orthographic(l, r, b, t, n, f) -> aether_mat4_t
aether_mat4_translation(x, y, z) -> aether_mat4_t
aether_mat4_rotation_x(angle) -> aether_mat4_t
aether_mat4_rotation_y(angle) -> aether_mat4_t
aether_mat4_rotation_z(angle) -> aether_mat4_t
aether_mat4_scale(x, y, z) -> aether_mat4_t
aether_mat4_mul(a, b) -> aether_mat4_t
```

**Extern "C" functions — Framebuffer/OwnedFramebuffer:**
```
aether_fb_new(w: c_uint, h: c_uint, format: c_uint) -> *mut aether_framebuffer_t
aether_fb_destroy(fb: *mut aether_framebuffer_t)
aether_fb_clear(fb, color: aether_color_t) -> aether_error_t
aether_fb_set_pixel(fb, x: c_uint, y: c_uint, color: aether_color_t) -> aether_error_t
aether_fb_get_pixel(fb, x: c_uint, y: c_uint, out: *mut aether_color_t) -> aether_error_t
aether_fb_fill_rect(fb, x, y, w, h: c_uint, color) -> aether_error_t
aether_fb_width(fb) -> c_uint
aether_fb_height(fb) -> c_uint
aether_fb_save_ppm(fb, path: *const c_char) -> aether_error_t
```

**Extern "C" functions — Scene:**
```
aether_scene_new() -> *mut aether_scene_t
aether_scene_destroy(scene)
aether_scene_add(scene, object) -> aether_error_t
aether_scene_clear(scene) -> aether_error_t
aether_scene_len(scene) -> c_uint
```

**Extern "C" functions — SceneObject:**
```
aether_obj_new(mesh, transform, material) -> *mut aether_scene_object_t
aether_obj_destroy(obj)
```

**Extern "C" functions — Mesh:**
```
aether_mesh_new(verts: *const aether_mesh_vertex_t, nverts: c_uint, indices: *const c_uint, nindices: c_uint) -> *mut aether_mesh_t
aether_mesh_destroy(mesh)
aether_mesh_cube(size: c_float) -> *mut aether_mesh_t
aether_mesh_plane(size: c_float) -> *mut aether_mesh_t
aether_mesh_triangle(ax, ay, az, bx, by, bz, cx, cy, cz) -> *mut aether_mesh_t
```

**Extern "C" functions — MeshVertex:**
```
aether_vertex_new(position, normal, uv, color) -> *mut aether_mesh_vertex_t
aether_vertex_destroy(v)
```

**Extern "C" functions — Camera:**
```
aether_camera_new(eye, target, up, fovy, near, far) -> *mut aether_camera_t
aether_camera_destroy(cam)
aether_camera_default_front() -> *mut aether_camera_t
```

**Extern "C" functions — Transform:**
```
aether_transform_new(position, rotation, scale) -> *mut aether_transform_t
aether_transform_destroy(t)
aether_transform_translation(position) -> *mut aether_transform_t
aether_transform_rotation(rotation) -> *mut aether_transform_t
aether_transform_scaling(scale) -> *mut aether_transform_t
```

**Extern "C" functions — Material (mesh::Material):**
```
aether_material_new(albedo) -> *mut aether_material_t
aether_material_with_specular(albedo, specular, shininess) -> *mut aether_material_t
aether_material_with_texture(albedo, texture) -> *mut aether_material_t
aether_material_destroy(m)
```

**Extern "C" functions — Texture:**
```
aether_texture_solid(w, h, color) -> *mut aether_texture_t
aether_texture_gradient(w, h, color_a, color_b) -> *mut aether_texture_t
aether_texture_destroy(tex)
aether_texture_set_bilinear(tex, on: c_int) -> aether_error_t
```

**Extern "C" functions — DirectionalLight:**
```
aether_dir_light_new(direction, ambient, diffuse, specular) -> *mut aether_directional_light_t
aether_dir_light_destroy(light)
```

**Extern "C" functions — GPU (feature `gpu` required; return AETHER_UNSUPPORTED if missing):**
```
aether_gpu_ctx_new() -> *mut aether_gpu_context_t
aether_gpu_ctx_destroy(ctx)
aether_gpu_ctx_adapter_name(ctx) -> *const c_char   // valid while ctx alive
aether_gpu_renderer_new(ctx, w, h, shadow_res) -> *mut aether_gpu_renderer_t
aether_gpu_renderer_destroy(r)
aether_gpu_renderer_render_scene(r, scene, camera, light, shadow_center_x/y/z, shadow_half_extent) -> *mut aether_framebuffer_t
```

**Memory rule:** every `*_new` returns a handle the caller must `*_destroy`. Arrays passed in are copied; caller keeps their arrays. Returned `*const c_char` (adapter name) must NOT be freed by caller.

### 4. USAGE.md
Structure:
1. What Aether is / SDK overview (hybrid: Rust crate + C-ABI cdylib)
2. Installation & feature flags (`default`, `alloc`, `std`, `gpu`, `ffi`)
3. Rust quick start (framebuffer -> draw -> save PPM)
4. C quick start (link aether.dll, create scene, render, save PPM)
5. Module-by-module Rust API reference (every public type/method with signature + example)
6. C ABI reference (every extern function, handle, error code, struct)
7. Linking per language: C, C++, Rust, Python (ctypes)
8. Drag-and-drop DLL guide (produce binary, place next to app)
9. Output folder convention (`out/<name>/` subfolders)
10. Examples index
11. FAQ / limitations

### 5. README.md — rewrite
Standard project readme:
- One-paragraph description
- Features (CPU rasterizer, optional GPU, SDK/FFI export)
- Quick start (`cargo run --example phase8`, `cargo run --example gpu_scene_editor --features gpu`)
- Building the SDK (`cargo build --release --features ffi`)
- Language bindings (Rust crate, C ABI)
- License
Remove the phase-by-phase list.

### 6. .gitignore — update
```
target/
out/
*.dll
*.so
*.dylib
*.lib
*.a
*.pdb
```

## Validation
- `cargo test` (default features) — 80 tests pass
- `cargo test --features std,alloc,gpu,ffi` — all tests pass with FFI + GPU
- `cargo build --release --features ffi` — emits `target/release/libaether.so` (Linux)
- Run `cargo run --release --example gpu_scene_editor --features gpu` — writes 90 frames to `out/gpu_editor_frames/`
- Confirm frames go to subfolders, not loose in `/out`

## Risks
- **wgpu in cdylib:** GPU requires a Vulkan/DX12/Metal adapter. `gpu` feature optional; cdylib builds without it. Document adapter requirement.
- **FFI handle lifetime:** document destroy-every-handle rule clearly.
- **Feature combos:** test `std`, `std+gpu`, `std+ffi`, `std+gpu+ffi`.
