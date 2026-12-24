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
pub mod framebuffer;
pub mod math;

#[cfg(feature = "std")]
pub mod output;

pub use color::{Color, PixelFormat};
pub use framebuffer::{BufferError, Framebuffer};

#[cfg(feature = "alloc")]
pub use framebuffer::OwnedFramebuffer;
