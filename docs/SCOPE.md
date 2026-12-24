# Aether

**A CPU-based graphics engine written in Rust.**

Aether is an independent graphics engine focused on exploring and implementing the fundamentals of computer graphics, rendering, and low-level systems programming using Rust.

Its primary goal is to understand how images are produced, how rendering pipelines work, and how far a modern CPU can be pushed when performing graphics computations entirely in software.

Aether is intended to remain a standalone graphics engine. It is **not an operating system, kernel, bootloader, or hardware abstraction layer**. A separate future project will integrate Aether as its graphics engine.

---

## Project Vision

The central idea behind Aether is simple:

**Render graphics through the CPU, understand every stage of the rendering process, and avoid relying on GPU rendering APIs.**

Rather than delegating rendering work to a GPU through APIs such as OpenGL, Vulkan, or Direct3D, Aether will implement its own software rendering pipeline.

The project is both an engineering exercise and an exploration of computer graphics at a relatively low level.

The long-term ambition is to create a capable, self-contained software renderer that can eventually serve as the graphics foundation of a custom operating system.

---

## Core Objectives

Aether aims to:

- Implement a software-based graphics rendering pipeline.
- Perform rendering computations on the CPU.
- Develop a deeper understanding of graphics mathematics and rendering algorithms.
- Manage image buffers and pixel data directly.
- Explore memory layout, allocation, and data representation.
- Investigate CPU performance, cache behavior, and SIMD optimization.
- Build rendering functionality incrementally, with minimal dependence on existing graphics engines.
- Maintain a modular architecture that allows future integration into another project.

---

## Scope

Aether is strictly a **graphics engine**.

Its responsibilities begin with graphics computation and end with producing rendered image data.

### In Scope

#### 1. Software Rendering

- CPU-based rendering.
- Framebuffer and image-buffer management.
- Pixel manipulation and color representation.
- Primitive rasterization.
- Lines, points, and triangles.
- 2D transformations.
- 3D transformations and projection.
- Depth buffering.
- Texture mapping.
- Shading and lighting.
- Clipping and viewport operations.

#### 2. Graphics Mathematics

- Vectors and matrices.
- Coordinate systems.
- Transformations.
- Projection mathematics.
- Barycentric coordinates.
- Interpolation.
- Geometric algorithms.

#### 3. Performance Engineering

- Memory layout optimization.
- Cache locality.
- SIMD instructions and vectorization.
- Parallel CPU rendering.
- Profiling and benchmarking.
- Memory and computational efficiency.

#### 4. Rendering Output

Aether will produce rendered image data through a clearly defined output interface.

During development, this may include:

- Writing rendered frames to image files.
- Exporting framebuffer data.
- Supporting a host application that displays rendered frames.

The output mechanism should remain independent of the rendering implementation.

---

## Out of Scope

The following responsibilities explicitly do not belong to Aether:

- Operating system development.
- Kernel implementation.
- Bootloader development.
- Process and thread scheduling at the OS level.
- Hardware driver development.
- Direct hardware initialization.
- Display-controller programming.
- GPU rendering.
- OpenGL, Vulkan, or Direct3D rendering backends.
- Window management or desktop environment implementation.

Aether may use operating-system facilities during development, but these facilities are not part of its core graphics engine.

---

## Technology

| Component | Technology |
|---|---|
| Primary language | Rust |
| Target architecture | x86-64 initially |
| Rendering approach | Software rendering |
| Processing hardware | CPU |
| Graphics APIs | None |
| Development environment | Linux |
| Build system | Cargo |
| Optimization | LLVM, SIMD, parallelism |

Rust is chosen for its combination of low-level control, performance, memory safety, and expressive type system.

The project will favor explicit memory management and a clear understanding of data representation rather than relying on high-level graphics abstractions.

---

## Architectural Principles

Aether will follow several principles throughout development:

**1. CPU-first rendering**

All graphics computations must be performed by the CPU. The project will not depend on GPU acceleration or GPU rendering APIs.

**2. Understandable internals**

Rendering algorithms should be implemented and understood rather than hidden behind an existing graphics engine.

**3. Modular architecture**

Rendering, mathematics, memory management, and output handling should remain logically separated.

**4. Hardware independence where possible**

The core rendering pipeline should not depend on a particular operating system, display device, or windowing environment.

**5. Performance through understanding**

Optimization should follow measurement and understanding of the underlying algorithms, memory access patterns, and CPU architecture.

**6. Portability**

The engine should be designed so that its rendering core can eventually be integrated into a different execution environment.

---

## Development Roadmap

The project will evolve through the following broad stages.

### Phase 1 — Foundations

- Establish the Rust project architecture.
- Develop core mathematical types.
- Implement pixel formats and image buffers.
- Establish a basic rendering output mechanism.

### Phase 2 — 2D Software Rendering

- Pixel and line drawing.
- Triangle rasterization.
- 2D transformations.
- Basic color interpolation.
- Primitive clipping.

### Phase 3 — 3D Rendering

- 3D vectors and matrices.
- Camera transformations.
- Perspective projection.
- Triangle rasterization in 3D.
- Depth buffering.
- Texture mapping.

### Phase 4 — Advanced Rendering

- Lighting models.
- Shading.
- Texture filtering.
- More advanced rasterization techniques.
- Improved rendering architecture.

### Phase 5 — Performance Engineering

- Profiling.
- Memory-access optimization.
- Cache-aware data structures.
- SIMD acceleration.
- Multithreaded rendering.
- Benchmarking and performance analysis.

### Phase 6 — Engine Maturity

- Stabilize public interfaces.
- Separate platform-specific output from rendering logic.
- Improve portability.
- Document internal architecture.
- Prepare the engine for external integration.

### Phase 7 — Complete the 3D Rendering Pipeline

- Perspective-correct UV interpolation.
- Actual texture sampling inside the rasterizer.
- Near-plane and frustum clipping.
- Backface culling.
- Correct depth interpolation and testing.
- Consistent fragment-processing path.
- **Milestone:** Render a textured 3D cube with correct perspective, depth, and camera movement.

### Phase 8 — Meshes and Scene Management

- Introduce `Mesh`, `MeshVertex`, `IndexBuffer`, `Material`, `Transform`, `Scene`, and `Camera`.
- Move from manual triangle submission to rendering structured 3D objects.
- **Milestone:** Load and render a multi-object 3D scene.

### Phase 9 — Aether Playground

- Build a separate Rust application that depends on Aether as an external consumer.
- Interactive camera controls, object rotation/translation, wireframe and shaded modes, texture/material inspection, scene loading, FPS/frame-time display, resolution controls, and rendering diagnostics.
- **Milestone:** Download, load a scene, and use Aether without modifying its source code.

### Phase 10 — Rendering Correctness and Validation

- Golden-image regression testing against reference renders.
- Clipping, perspective-correct texture, depth occlusion, stress, regression, and cross-configuration (`std`, `alloc`, `no_std`) tests.

### Phase 11 — Performance Engineering (Pipeline)

- SIMD rasterization and incremental edge-function evaluation.
- Multithreaded tile-based rendering and cache-aware framebuffer/depth-buffer access.
- Allocation reduction and reproducible workload benchmarking.

### Phase 12 — Portability and OS Integration Readiness

- Separate core rendering, transcendental math, host-side utilities, image output, and platform-specific integration.
- Ensure the renderer operates on a caller-provided framebuffer without requiring Linux, a window manager, or a display API.

---

## Future Integration

Aether is intended to become the graphics engine of a separate, future operating-system project.

That operating-system project will be responsible for its own:

- Boot process.
- Kernel.
- Memory management.
- Hardware abstraction.
- Drivers.
- Input handling.
- Scheduling.
- Display and framebuffer access.

Aether will provide the graphics functionality.

The future OS project will integrate Aether through a suitable interface, allowing the engine to render into memory buffers supplied by the operating system.

**This integration is a future project, not a responsibility of Aether itself.**

Aether must remain independently developable, testable, and usable outside that operating system.

---

## Long-Term Goal

The ultimate goal is to build a capable CPU-based software graphics engine from the ground up, understand its internals thoroughly, and make it independent enough to serve as the rendering foundation for a custom operating system.

Aether is not intended to be another wrapper around an existing graphics API.

It is an attempt to understand and implement the rendering process itself.

---

## Philosophy

> Understand the machine. Understand the mathematics. Build the renderer.

**Aether — Graphics, computed by the CPU.**