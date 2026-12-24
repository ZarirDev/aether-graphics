//! Host-side output backends for exporting rendered frames.
//!
//! Kept behind the `std` feature so the core rendering engine remains free of
//! OS and I/O dependencies.

pub mod ppm;
