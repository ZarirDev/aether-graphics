//! Aether — a CPU-based software graphics engine written in Rust.
//!
//! The core crate is `#![no_std]`-compatible so it can be integrated into
//! freestanding environments (such as a custom operating system kernel) by
//! passing a caller-owned pixel buffer directly into [`Framebuffer`].
//!
//! # Feature flags
//! - `std` (default): Enables `alloc`, standard math helpers (`sqrt`, `sin`,
//!   `cos`), and host output backends such as [`output::ppm`].
//! - `alloc`: Enables [`OwnedFramebuffer`] backed by `alloc::vec::Vec`.

#![cfg_attr(not(feature = "std"), no_std)]

#[cfg(feature = "alloc")]
extern crate alloc;

pub mod color;
#[cfg(feature = "alloc")]
pub mod depth;
pub mod draw2d;
pub mod framebuffer;
pub mod math;
#[cfg(feature = "std")]
pub mod perf;
#[cfg(feature = "alloc")]
pub mod rasterizer;
/// Parallel tile-based rasterizer for Phase 11 (Performance Engineering).
#[cfg(feature = "std")]
pub mod par_rasterizer;
#[cfg(feature = "alloc")]
pub mod mesh;
#[cfg(feature = "std")]
pub mod renderer;
#[cfg(feature = "alloc")]
pub mod shading;
#[cfg(feature = "alloc")]
pub mod shadow;
#[cfg(feature = "alloc")]
pub mod texture;
#[cfg(feature = "gpu")]
pub mod gpu;

#[cfg(feature = "ffi")]
pub mod ffi;

#[cfg(feature = "std")]
pub mod output;

pub use color::{Color, PixelFormat};
#[cfg(feature = "alloc")]
pub use depth::DepthBuffer;
pub use draw2d::{draw_line, draw_triangle, Vertex2D};
pub use framebuffer::{BufferError, Framebuffer};
#[cfg(feature = "alloc")]
pub use math::{Mat3, Mat4, Vec2, Vec2i, Vec3, Vec4};
#[cfg(feature = "std")]
pub use perf::{bench, throughput, Tile, TileIterator, Timer, OpsCounter};
#[cfg(feature = "alloc")]
pub use rasterizer::{LitVertex, Rasterizer, Vertex};
#[cfg(feature = "alloc")]
pub use mesh::{IndexBuffer, Mesh, MeshVertex, Scene, SceneObject, Transform};
#[cfg(feature = "std")]
pub use renderer::{Camera, Renderer, Triangle};
#[cfg(feature = "alloc")]
pub use shading::{
    blinn_phong_specular, lambert, phong_specular, shade_phong_point, DirectionalLight, Material,
    PointLight,
};
#[cfg(feature = "alloc")]
pub use shadow::ShadowMap;
#[cfg(feature = "alloc")]
pub use texture::Texture;
#[cfg(feature = "gpu")]
pub use gpu::GpuContext;

#[cfg(feature = "alloc")]
pub use framebuffer::OwnedFramebuffer;
