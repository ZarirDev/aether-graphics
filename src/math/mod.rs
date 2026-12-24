//! Core graphics mathematics types.
//!
//! All types are `#[repr(C)]`, `Copy`, and `#![no_std]`-compatible.
//! Operations requiring transcendental functions or square roots (`length`,
//! `normalize`, matrix rotations) are gated behind the `std` feature until a
//! `no_std` math backend is added.

pub mod mat3;
pub mod mat4;
pub mod vec2;
pub mod vec3;
pub mod vec4;

pub use mat3::Mat3;
pub use mat4::Mat4;
pub use vec2::{Vec2, Vec2i};
pub use vec3::Vec3;
pub use vec4::Vec4;
