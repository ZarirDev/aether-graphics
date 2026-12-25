# Phase 9 — Aether Playground Plan

## Goal
Build the Phase 9 "Aether Playground": a **separate Rust application** that depends on Aether as an external consumer, demonstrating interactive camera controls, object rotation/translation, wireframe and shaded rendering modes, texture/material inspection, scene loading, FPS/frame-time display, resolution controls, and rendering diagnostics.

Milestone (per SCOPE.md): Download Aether Playground, load a scene, and use Aether without modifying its source code.

## Design Decisions (resolved)

### 1. Location: separate `playground/` package (NOT `examples/phase9.rs`)
SCOPE.md explicitly requires a "separate Rust application that depends on Aether as an external consumer." A separate package with a path dependency satisfies this; `examples/` is for crate-internal smoke tests.

```
playground/
  Cargo.toml          # [dependencies] aether = { path = "..", features = ["std"] }
  src/
    main.rs           # Phase 9 demo application
```

### 2. "Interactive" without windowing
Aether has no windowing/display (out of scope per SCOPE.md). True keyboard/mouse interactivity is not possible. Instead: simulate interactivity by rendering a **sequence of frames** — camera orbiting the scene and objects rotating over time — saving one PPM per frame. This demonstrates camera controls and object rotation/translation conceptually.

### 3. Wireframe mode
The rasterizer fills triangles; it has no wireframe mode. Wireframe is implemented in the playground as a post-pass: for each mesh triangle, project its 3 vertices to screen space (MVP × point → perspective divide → viewport transform → screen coords) and draw the 3 edges with `draw2d::draw_line`. Render shaded first, then wireframe overlay; or render wireframe-only in a separate pass.

### 4. Scene loading
Aether has no asset importer (out of scope). Scene loading = a `build_scene()` function that constructs a `mesh::Scene` programmatically (ground plane, checker cube, tetrahedron, sign quad), with a clear comment showing where file-based loading would plug in. This satisfies "load a scene" without adding an OBJ parser.

### 5. Output
PPM files via `output::ppm::save_ppm`. One file per combination of mode × resolution (e.g. `out/playground_shaded_640x360.ppm`, `out/playground_wireframe_800x450.ppm`).

## API surface used (all public, no crate internals)
- `aether::mesh::{Scene, Camera, Mesh, Transform, Material, MeshVertex}`
- `aether::texture::Texture`
- `aether::color::{Color, PixelFormat}`
- `aether::depth::DepthBuffer`
- `aether::framebuffer::OwnedFramebuffer`
- `aether::output::ppm::save_ppm` (std)
- `aether::perf::{Timer, throughput}` (std)
- `aether::draw2d::{draw_line}` (no_std, works under std)
- `aether::math::{Vec3, Vec2, Mat4, Vec4}`

All of these are gated behind `std`/`alloc`, which the playground enables via `features = ["std"]`.

## Tasks

### Task 1 — Create `playground/Cargo.toml`
Standalone package, path dependency on `aether` with the `std` feature.

```toml
[package]
name = "aether-playground"
version = "0.1.0"
edition = "2021"

[dependencies]
aether = { path = "..", features = ["std"] }
```

### Task 2 — Write `playground/src/main.rs`

Implement the following structure:

- **`build_scene()`** → `Scene`: constructs a multi-object scene (ground plane, checker-textured cube, tetrahedron, sign quad), reusing the phase8 patterns. Each object gets a `Transform` (translation/rotation/scale) and `Material`. Returns the `Scene` plus a list of per-object meshes (needed for the wireframe pass, since `Scene::draw` doesn't expose individual meshes).

- **`project_vertex(mvp: Mat4, p: Vec3, width, height) → Option<(i32, i32)>`**: `mvp * Vec4::from_point(p)`, perspective divide (`x/w, y/w`), viewport transform (NDC [-1,1] → screen [0,width/height], Y flipped). Returns `None` if `w == 0`.

- **`render_shaded(fb, depth, scene, camera, path)`**: `fb.clear`, `depth.clear`, `scene.draw(&mut fb, &mut depth, &camera)`, `save_ppm`. Returns triangles submitted.

- **`render_wireframe(fb, scene, camera, color, path)`**: for each mesh in the scene, for each triangle, project all 3 vertices via `project_vertex`, draw 3 edges with `draw2d::draw_line`. `save_ppm`. (Clears `fb` to black first.)

- **`render_frame_sequence()`**: loop over N camera angles (orbit). At each angle:
  - Build a `Camera` at the orbit position looking at the origin.
  - Update each object's `Transform.rotation` slightly (object rotation).
  - Render shaded → `out/playground_shaded_{w}x{h}_{frame}.ppm`
  - Render wireframe → `out/playground_wireframe_{w}x{h}_{frame}.ppm`
  - Time each frame with `perf::Timer::start()` / `elapsed_ms()`.
  - Print diagnostics: frame index, frame-time ms, FPS (1000/ms), triangles submitted, resolution.

- **`main()`**: render at multiple resolutions (e.g. 640×360, 800×450, 1280×720), for a small frame count (e.g. 5 frames per resolution). Print a summary: resolutions tested, modes rendered, average FPS, total frames. Exit `Ok(())`.

### Task 3 — Verify compilation
`cd playground && cargo check` → no errors, no warnings.
`cd playground && cargo build --release` → builds cleanly.

### Task 4 — Run and verify output
`cd playground && cargo run --release` → confirm:
- PPM files written to `out/` with correct `P6` header and dimensions.
- Diagnostics printed to stdout (FPS, frame time, triangle count).
- Shaded PPMs are non-black (rendered content visible).
- Wireframe PPMs show edge lines on black background.

### Task 5 — Append Phase 9 section to README.md
Add a "Phase 9 — Aether Playground" section after Phase 8 (before Phase 10), with:
- **Expectations:** separate application consuming Aether as external dependency; simulated interactive camera via frame sequence; wireframe + shaded modes; texture/material inspection; scene loading; FPS/frame-time via `perf::Timer`; resolution controls; rendering diagnostics printed to stdout.
- **New public API:** none — Phase 9 consumes only existing public APIs (no new `aether` crate API).
- **Usage:** how to run (`cd playground && cargo run --release`), where outputs go (`out/`), what each PPM shows.
- **Quick Start:** `cd playground && cargo run --release`
- Reference to `playground/src/main.rs` as the full demo.

## Validation
- `cargo check` in `playground/` passes with no warnings.
- `cargo build --release` in `playground/` passes.
- Running the playground produces PPM files in `out/` with correct headers/dimensions.
- Stdout diagnostics include FPS, frame-time ms, and triangle counts.
- README.md has a complete Phase 9 section with usage details.

## Open questions
None — all design decisions resolved above. Implementation can proceed directly from Task 1.