# Aether — Internal Architecture

This document describes the internal structure of Aether and, importantly, the
separation between the **rendering core** and **platform-specific output**, which
is the central concern of Phase 6 (Engine Maturity).

---

## Layering

Aether is organized in layers, from most-specific (platform) to most-general
(core). Higher layers depend on lower layers, never the reverse.

```
┌─────────────────────────────────────────────────────────────┐
│ Host / platform application (examples/, external OS projects)│
│   - chooses output backend (PPM, display, framebuffer device) │
└───────────────────────────┬─────────────────────────────────┘
                            │ consumes finished frames
┌───────────────────────────▼─────────────────────────────────┐
│ output (std-only)        output::ppm::save_ppm / write_ppm    │  <- I/O boundary
└───────────────────────────┬─────────────────────────────────┘
                            │ writes into a Framebuffer
┌───────────────────────────▼─────────────────────────────────┐
│ renderer (std/alloc)     Renderer / Camera / Triangle         │  <- stable facade
│                         (facade over rasterizer + depth)      │
└───────────────────────────┬─────────────────────────────────┘
                            │ rasterizes into a Framebuffer
┌───────────────────────────▼─────────────────────────────────┐
│ rasterizer / depth       Rasterizer, Vertex, DepthBuffer      │  <- perspective-correct,
│                         (alloc-gated)                          │    Z-buffer, interpolation
└───────────────────────────┬─────────────────────────────────┘
                            │ reads/writes pixels
┌───────────────────────────▼─────────────────────────────────┐
│ framebuffer              Framebuffer<'a>, OwnedFramebuffer    │  <- stride-aware buffers
└───────────────────────────┬─────────────────────────────────┘
                            │
┌───────────────────────────▼─────────────────────────────────┐
│ math / color / draw2d    Vec2/3/4, Mat3/4, Color, PixelFormat │  <- no_std core
│                         draw_line / draw_triangle (2D)        │
└─────────────────────────────────────────────────────────────┘
```

The key invariant: **the core rendering path (`framebuffer`, `math`, `color`,
`draw2d`, and the alloc-gated `rasterizer`/`depth`/`shading`/`texture`) never
imports or calls `output`.** Output is a separate consumer of a finished
`Framebuffer`. This is what allows the engine to be embedded in an OS kernel
or any host without dragging in file/display I/O.

---

## Feature flags

- `std` (default): enables `alloc`, std math helpers (`sqrt`, `sin`, `cos`),
  host output (`output::ppm`), `perf` (timing/benchmarking), and the stable
  `renderer` facade (it uses std-gated camera matrices).
- `alloc`: heap-allocated buffers (`OwnedFramebuffer`), and the alloc-gated
  3D path (`rasterizer`, `depth`, `shading`, `texture`).

`no_std` + no `alloc` builds the pure core (`color`, `draw2d`, `framebuffer`,
`math`). 2D drawing (`draw2d`) is fully `no_std`; the 3D rasterizer needs
`alloc` (for `DepthBuffer`). See each module's docs for exact gates.

---

## Module map

| Module | Purpose | Feature |
|---|---|---|
| `color` | `PixelFormat`, `Color` pack/unpack | (always) |
| `framebuffer` | stride-aware `Framebuffer<'a>`, `OwnedFramebuffer`, `BufferError` | (always) / alloc |
| `math` | `Vec2/2i/3/4`, `Mat3`, `Mat4` (`#[repr(C)]`) | (always) |
| `draw2d` | Bresenham lines, 2D triangle rasterization (barycentric) | (always, no_std) |
| `rasterizer` | 3D perspective-correct triangle rasterizer (edge functions) | alloc |
| `depth` | `DepthBuffer` (Z-buffer) | alloc |
| `shading` | Lambert/Phong/Blinn-Phong, `Material`, `PointLight` | alloc |
| `texture` | `Texture` with bilinear/nearest sampling | alloc |
| `renderer` | stable facade: `Camera`, `Triangle`, `Renderer` | std |
| `perf` | `Timer`, `bench`/`throughput`, `Tile`/`TileIterator`, `OpsCounter` | std |
| `output` | host output backends (`output::ppm`) | std |

---

## Data flow (per frame)

1. Host allocates (or maps) a pixel buffer and wraps it in a `Framebuffer`
   (or `OwnedFramebuffer`), optionally with a `DepthBuffer`.
2. Host builds geometry (triangles/vertices) and a camera.
3. Renderer / rasterizer transforms vertices (view-projection), performs
   perspective divide, rasterizes with perspective-correct attribute
   interpolation, and depth-tests against the depth buffer.
4. The finished framebuffer is handed to an output backend (e.g. `output::ppm`
   under `std`), or displayed/mapped directly by the host (e.g. a kernel frame
   buffer). Step 4 is entirely outside the core.

---

## Portability / external integration

- The core is `#![no_std]`-compatible; an OS kernel can call `Framebuffer::
  from_slice` on its linear framebuffer memory and run the rasterizer directly
  (or use the 2D `draw2d` path, which needs no alloc at all).
- The stable `renderer` facade (`Renderer`/`Camera`/`Triangle`) is provided for
  host/embedded applications that want a minimal, documented entry point; it is
  `std`-gated because it builds std camera matrices, but it performs no I/O.
- Output remains pluggable: anything that can consume a `Framebuffer` (or the
  underlying `&mut [u32]` with stride) can be an output target. `output::ppm`
  is one reference implementation, not a requirement.

---

## Public API stability notes

- Type layouts are `#[repr(C)]` where cross-language/interop matters (`Vec2`,
  `Vec3`, `Vec4`, `Mat3`, `Mat4`, `Color`).
- `Framebuffer<'a>` borrows caller memory; `OwnedFramebuffer` owns its pixels.
  Prefer `Framebuffer` in `no_std`/kernel contexts.
- The `rasterizer` color path is guarded by a regression test
  (`rasterizer_preserves_color_with_varying_w`) because of a past unit-scale
  bug (0–255 passed to a 0–1 API).
