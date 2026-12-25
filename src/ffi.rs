//! C ABI layer for the Aether SDK.
//!
//! Exposes the idiomatic Rust API through a stable, language-agnostic C ABI
//! so Aether can be consumed as a drag-and-drop shared library (`aether.dll`,
//! `aether.so`, `aether.dylib`) from C, C++, Python, or any language with C
//! FFI support.
//!
//! Design rules:
//! - All exported functions are `extern "C"`.
//! - Owned objects are opaque handles (`#[repr(C)]` zero-sized types). The
//!   handle pointer directly references a heap-allocated `Box<T>` (one
//!   allocation per handle). Every `*_new`/`*_create` returns a handle the
//!   caller must free with the matching `*_destroy`.
//! - POD math/color types are passed by value as `#[repr(C)]` structs.
//! - Fallible operations return `aether_error_t`; constructors return NULL
//!   on failure.
//! - Arrays are passed as `ptr + len` (caller retains ownership of input
//!   arrays; the FFI copies into Rust-owned storage).
//! - Strings are `const char*` paths read via `CStr`; returned C strings
//!   remain valid for the lifetime of the owning handle and must not be
//!   freed by the caller.
//! - No `Result`, `String`, `Vec`, or Rust lifetimes cross the FFI boundary.
//! - **Ownership rules:** `*_new` transfers ownership to the caller.
//!   `scene_add` **borrows** the object handle (clones the object into the
//!   scene); the caller retains ownership and must still destroy it.
//!   `scene_object_new` and `material_with_texture` **borrow** their
//!   mesh/transform/material/texture handles (clone the data); the caller
//!   retains ownership of those handles.
//! - Every exported function catches Rust panics at the FFI boundary and
//!   returns an error code / NULL instead of unwinding into C. A panic
//!   crossing an `extern "C"` boundary is undefined behavior.
//! - **Threading model:** The C ABI is not thread-safe by default. Handles
//!   are not `Send` or `Sync`. Callers must ensure that a handle is not used
//!   concurrently from multiple threads without external synchronization.
//! - **Invalid pointer safety:** Forged, dangling, or previously destroyed
//!   pointers are outside the valid API contract. Passing such pointers is
//!   undefined behavior. The library validates NULL pointers where possible,
//!   but cannot detect arbitrary dangling pointers.

use crate::color::{Color, PixelFormat};
use crate::depth::DepthBuffer;
use crate::framebuffer::OwnedFramebuffer;
use crate::math::{Mat4, Vec2, Vec3, Vec4};
use crate::mesh::{Camera, IndexBuffer, Material as MeshMaterial, Mesh, MeshVertex, Scene,
                  SceneObject, Transform};
use crate::output::ppm;
use crate::renderer::{Renderer, Triangle};
use crate::shading::DirectionalLight;
use crate::shadow::ShadowMap;
use crate::texture::Texture;
#[cfg(feature = "gpu")]
use crate::gpu::{GpuContext, GpuRenderer};
use std::ffi::CStr;
use std::os::raw::{c_char, c_float, c_int, c_uint};
use std::panic;
use std::ptr;

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Panic containment                                                    │
// └──────────────────────────────────────────────────────────────────────┘

/// Runs a closure, catching any panic. Returns `None` if the closure panicked.
/// This prevents Rust panics from unwinding across the `extern "C"` boundary,
/// which is undefined behavior.
///
/// Note: `catch_unwind` catches panics, but NOT undefined behavior such as
/// dereferencing null or dangling pointers. Callers must validate pointers
/// before dereferencing them; `catch_panic` is the last line of defense, not
/// the first.
#[inline]
fn catch_panic<F: FnOnce() -> R + std::panic::UnwindSafe, R>(f: F) -> Option<R> {
    panic::catch_unwind(panic::AssertUnwindSafe(f)).ok()
}

/// Runs a closure that returns `aether_error_t`, catching panics.
/// Returns `AETHER_INVALID_ARG` on panic.
#[inline]
fn catch_error<F: FnOnce() -> aether_error_t + std::panic::UnwindSafe>(f: F) -> aether_error_t {
    match catch_panic(f) {
        Some(e) => e,
        None => aether_error_t::AETHER_INVALID_ARG,
    }
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ POD types (passed by value)                                          │
// └──────────────────────────────────────────────────────────────────────┐

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct aether_vec2_t {
    pub x: c_float,
    pub y: c_float,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct aether_vec3_t {
    pub x: c_float,
    pub y: c_float,
    pub z: c_float,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct aether_vec4_t {
    pub x: c_float,
    pub y: c_float,
    pub z: c_float,
    pub w: c_float,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct aether_mat4_t {
    /// Column-major 4x4, matching Mat4::cols layout.
    pub cols: [[c_float; 4]; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct aether_color_t {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// Per-vertex attributes for a mesh (object space). POD type passed by value;
/// arrays of these are passed by pointer+length to `aether_mesh_new`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct aether_mesh_vertex_t {
    pub position: aether_vec3_t,
    pub normal: aether_vec3_t,
    pub uv: aether_vec2_t,
    pub color: aether_color_t,
}

/// A triangle with per-vertex positions and colors, passed by pointer to
/// `aether_renderer_draw_triangle`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct aether_triangle_t {
    pub a: aether_vec3_t,
    pub b: aether_vec3_t,
    pub c: aether_vec3_t,
    pub color_a: aether_color_t,
    pub color_b: aether_color_t,
    pub color_c: aether_color_t,
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Error codes                                                          │
// └──────────────────────────────────────────────────────────────────────┐

#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum aether_error_t {
    AETHER_OK = 0,
    AETHER_INVALID_ARG,
    AETHER_OUT_OF_MEMORY,
    AETHER_UNSUPPORTED,
    AETHER_NULL_POINTER,
    AETHER_GPU_ERROR,
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Opaque handle types                                                  │
// │                                                                      │
// │ Each handle is a zero-sized `#[repr(C)]` type. The handle pointer
// │ (`*mut $name`) directly references a heap-allocated `Box<$inner>`
// │ (exactly one allocation per handle). The handle struct itself carries
// │ no data; it exists solely for type safety in the C ABI.
// │                                                                      │
// │ Forged, dangling, or previously destroyed pointers are outside the     │
// │ valid API contract. Passing such pointers is undefined behavior.       │
// │                                                                      │
// │ Threading model: handles are not `Send` or `Sync`. Callers must ensure │
// │ that a handle is not used concurrently from multiple threads without     │
// │ external synchronization.                                              │
// └──────────────────────────────────────────────────────────────────────┐

macro_rules! handle_type {
    ($name:ident, $inner:ty) => {
        #[repr(C)]
        #[derive(Debug)]
        pub struct $name;

        impl $name {
            /// Wraps an owned value into a handle pointer.
            ///
            /// Performs exactly one heap allocation: `Box::new(inner)`,
            /// then converts to `*mut $name` via pointer cast. No separate
            /// handle-wrapper allocation is performed.
            fn wrap(inner: $inner) -> *mut $name {
                Box::into_raw(Box::new(inner)) as *mut $name
            }

            /// Consumes the handle and returns the inner Box.
            /// Used only by `*_destroy` functions (ownership transfer to
            /// the destroy function, which then drops it).
            ///
            /// Returns `None` if `handle` is NULL.
            unsafe fn unwrap(handle: *mut $name) -> Option<Box<$inner>> {
                if handle.is_null() {
                    return None;
                }
                Some(Box::from_raw(handle as *mut $inner))
            }

            /// Borrows the inner value immutably without consuming the
            /// handle. The caller retains ownership of the handle.
            ///
            /// Returns `None` if `handle` is NULL.
            #[allow(dead_code)]
            unsafe fn with_inner<F, R>(handle: *mut $name, f: F) -> Option<R>
            where
                F: FnOnce(&$inner) -> R,
            {
                if handle.is_null() {
                    return None;
                }
                let inner = &*(handle as *mut $inner);
                Some(f(inner))
            }

            /// Borrows the inner value mutably without consuming the
            /// handle. The caller retains ownership of the handle.
            ///
            /// Returns `None` if `handle` is NULL.
            #[allow(dead_code)]
            unsafe fn with_inner_mut<F, R>(handle: *mut $name, f: F) -> Option<R>
            where
                F: FnOnce(&mut $inner) -> R,
            {
                if handle.is_null() {
                    return None;
                }
                let inner = &mut *(handle as *mut $inner);
                Some(f(inner))
            }
        }
    };
}

handle_type!(aether_scene_t, Scene);
handle_type!(aether_scene_object_t, SceneObject);
handle_type!(aether_mesh_t, Mesh);
handle_type!(aether_camera_t, Camera);
handle_type!(aether_transform_t, Transform);
handle_type!(aether_material_t, MeshMaterial); // mesh::Material
handle_type!(aether_texture_t, Texture);
handle_type!(aether_directional_light_t, DirectionalLight);
handle_type!(aether_framebuffer_t, OwnedFramebuffer);
handle_type!(aether_depth_buffer_t, DepthBuffer);
handle_type!(aether_renderer_t, Renderer);
handle_type!(aether_shadow_map_t, ShadowMap);

// GPU handle structs are always defined (ABI-stable), but methods only exist
// with the `gpu` feature. The struct is a zero-sized type.
#[cfg(feature = "gpu")]
handle_type!(aether_gpu_context_t, GpuContext);
#[cfg(feature = "gpu")]
handle_type!(aether_gpu_renderer_t, GpuRenderer);

#[cfg(not(feature = "gpu"))]
#[repr(C)]
#[derive(Debug)]
pub struct aether_gpu_context_t;

#[cfg(not(feature = "gpu"))]
#[repr(C)]
#[derive(Debug)]
pub struct aether_gpu_renderer_t;

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Conversion helpers (internal)                                        │
// └──────────────────────────────────────────────────────────────────────┐

#[allow(dead_code)]
fn vec3_from_aether(v: aether_vec3_t) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn color_to_aether(c: Color) -> aether_color_t {
    aether_color_t { r: c.r, g: c.g, b: c.b, a: c.a }
}

fn color_from_aether(c: aether_color_t) -> Color {
    Color::rgba(c.r, c.g, c.b, c.a)
}

fn mat4_to_aether(m: Mat4) -> aether_mat4_t {
    // c_float is f32 on all Rust targets, so layouts are identical.
    aether_mat4_t { cols: m.cols }
}

fn mat4_from_aether(m: aether_mat4_t) -> Mat4 {
    // c_float is f32 on all Rust targets, so layouts are identical.
    Mat4 { cols: m.cols }
}

fn pixel_format_from_aether(fmt: c_uint) -> Option<PixelFormat> {
    match fmt {
        0 => Some(PixelFormat::Argb8888),
        1 => Some(PixelFormat::Xrgb8888),
        2 => Some(PixelFormat::Rgba8888),
        3 => Some(PixelFormat::Bgra8888),
        _ => None,
    }
}

fn cstr_to_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr).to_str().ok() }
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Math functions                                                       │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_vec2_new(x: c_float, y: c_float) -> aether_vec2_t {
    aether_vec2_t { x, y }
}

#[no_mangle]
pub extern "C" fn aether_vec3_new(x: c_float, y: c_float, z: c_float) -> aether_vec3_t {
    aether_vec3_t { x, y, z }
}

#[no_mangle]
pub extern "C" fn aether_vec4_new(x: c_float, y: c_float, z: c_float, w: c_float) -> aether_vec4_t {
    aether_vec4_t { x, y, z, w }
}

#[no_mangle]
pub extern "C" fn aether_color_rgb(r: u8, g: u8, b: u8) -> aether_color_t {
    aether_color_t { r, g, b, a: 255 }
}

#[no_mangle]
pub extern "C" fn aether_color_rgba(r: u8, g: u8, b: u8, a: u8) -> aether_color_t {
    aether_color_t { r, g, b, a }
}

#[no_mangle]
pub extern "C" fn aether_color_from_f32(r: c_float, g: c_float, b: c_float, a: c_float) -> aether_color_t {
    catch_panic(|| {
        let c = Color::from_f32(r, g, b, a);
        color_to_aether(c)
    }).unwrap_or(aether_color_t { r: 0, g: 0, b: 0, a: 0 })
}

#[no_mangle]
pub extern "C" fn aether_mat4_identity() -> aether_mat4_t {
    mat4_to_aether(Mat4::IDENTITY)
}

#[no_mangle]
pub extern "C" fn aether_mat4_look_at(eye: aether_vec3_t, target: aether_vec3_t, up: aether_vec3_t) -> aether_mat4_t {
    mat4_to_aether(Mat4::look_at(vec3_from_aether(eye), vec3_from_aether(target), vec3_from_aether(up)))
}

#[no_mangle]
pub extern "C" fn aether_mat4_perspective(fovy: c_float, aspect: c_float, near: c_float, far: c_float) -> aether_mat4_t {
    mat4_to_aether(Mat4::perspective(fovy, aspect, near, far))
}

#[no_mangle]
pub extern "C" fn aether_mat4_orthographic(l: c_float, r: c_float, b: c_float, t: c_float, n: c_float, f: c_float) -> aether_mat4_t {
    mat4_to_aether(Mat4::orthographic(l, r, b, t, n, f))
}

#[no_mangle]
pub extern "C" fn aether_mat4_translation(x: c_float, y: c_float, z: c_float) -> aether_mat4_t {
    mat4_to_aether(Mat4::translation(Vec3::new(x, y, z)))
}

#[no_mangle]
pub extern "C" fn aether_mat4_rotation_x(angle: c_float) -> aether_mat4_t {
    mat4_to_aether(Mat4::rotation_x(angle))
}

#[no_mangle]
pub extern "C" fn aether_mat4_rotation_y(angle: c_float) -> aether_mat4_t {
    mat4_to_aether(Mat4::rotation_y(angle))
}

#[no_mangle]
pub extern "C" fn aether_mat4_rotation_z(angle: c_float) -> aether_mat4_t {
    mat4_to_aether(Mat4::rotation_z(angle))
}

#[no_mangle]
pub extern "C" fn aether_mat4_scale(x: c_float, y: c_float, z: c_float) -> aether_mat4_t {
    mat4_to_aether(Mat4::scale(Vec3::new(x, y, z)))
}

#[no_mangle]
pub extern "C" fn aether_mat4_mul(a: aether_mat4_t, b: aether_mat4_t) -> aether_mat4_t {
    mat4_to_aether(mat4_from_aether(a) * mat4_from_aether(b))
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Framebuffer (OwnedFramebuffer)                                       │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_fb_new(w: c_uint, h: c_uint, format: c_uint) -> *mut aether_framebuffer_t {
    let fmt = match pixel_format_from_aether(format) {
        Some(f) => f,
        None => return ptr::null_mut(),
    };
    // Validate dimensions: width and height must be non-zero, and the product
    // must not overflow usize. OwnedFramebuffer::new performs these checks.
    match catch_panic(move || OwnedFramebuffer::new(w as usize, h as usize, fmt)) {
        Some(Ok(fb)) => aether_framebuffer_t::wrap(fb),
        _ => ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn aether_fb_destroy(fb: *mut aether_framebuffer_t) {
    if fb.is_null() {
        return;
    }
    unsafe {
        let _ = aether_framebuffer_t::unwrap(fb);
    }
}

#[no_mangle]
pub extern "C" fn aether_fb_clear(fb: *mut aether_framebuffer_t, color: aether_color_t) -> aether_error_t {
    if fb.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_framebuffer_t::with_inner_mut(fb, |fb| {
            fb.as_framebuffer_mut().clear(color_from_aether(color));
            aether_error_t::AETHER_OK
        }).expect("fb handle validated non-null above")
    })
}

#[no_mangle]
pub extern "C" fn aether_fb_set_pixel(fb: *mut aether_framebuffer_t, x: c_uint, y: c_uint, color: aether_color_t) -> aether_error_t {
    if fb.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_framebuffer_t::with_inner_mut(fb, |fb| {
            fb.as_framebuffer_mut().set_pixel(x as usize, y as usize, color_from_aether(color));
            aether_error_t::AETHER_OK
        }).expect("fb handle validated non-null above")
    })
}

#[no_mangle]
pub extern "C" fn aether_fb_get_pixel(fb: *mut aether_framebuffer_t, x: c_uint, y: c_uint, out: *mut aether_color_t) -> aether_error_t {
    if out.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    if fb.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        let result = aether_framebuffer_t::with_inner_mut(fb, |fb| {
            fb.as_framebuffer_mut().get_pixel(x as usize, y as usize).map(color_to_aether)
        });
        match result {
            Some(Some(c)) => {
                *out = c;
                aether_error_t::AETHER_OK
            }
            Some(None) => aether_error_t::AETHER_INVALID_ARG,
            None => aether_error_t::AETHER_NULL_POINTER,
        }
    })
}

#[no_mangle]
pub extern "C" fn aether_fb_fill_rect(fb: *mut aether_framebuffer_t, x: c_uint, y: c_uint, w: c_uint, h: c_uint, color: aether_color_t) -> aether_error_t {
    if fb.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_framebuffer_t::with_inner_mut(fb, |fb| {
            fb.as_framebuffer_mut().fill_rect(x as usize, y as usize, w as usize, h as usize, color_from_aether(color));
            aether_error_t::AETHER_OK
        }).expect("fb handle validated non-null above")
    })
}

#[no_mangle]
pub extern "C" fn aether_fb_width(fb: *mut aether_framebuffer_t) -> c_uint {
    if fb.is_null() {
        return 0;
    }
    catch_panic(|| unsafe {
        aether_framebuffer_t::with_inner(fb, |fb| fb.width() as c_uint)
    }).flatten().expect("fb handle validated non-null above")
}

#[no_mangle]
pub extern "C" fn aether_fb_height(fb: *mut aether_framebuffer_t) -> c_uint {
    if fb.is_null() {
        return 0;
    }
    catch_panic(|| unsafe {
        aether_framebuffer_t::with_inner(fb, |fb| fb.height() as c_uint)
    }).flatten().expect("fb handle validated non-null above")
}

#[no_mangle]
pub extern "C" fn aether_fb_save_ppm(fb: *mut aether_framebuffer_t, path: *const c_char) -> aether_error_t {
    if path.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    if fb.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    let path_str = match cstr_to_str(path) {
        Some(s) => s,
        None => return aether_error_t::AETHER_INVALID_ARG,
    };
    catch_error(|| unsafe {
        let result = aether_framebuffer_t::with_inner_mut(fb, |fb| {
            ppm::save_ppm(&fb.as_framebuffer_mut(), path_str)
        });
        match result {
            Some(Ok(())) => aether_error_t::AETHER_OK,
            Some(Err(_)) => aether_error_t::AETHER_GPU_ERROR,
            None => aether_error_t::AETHER_NULL_POINTER,
        }
    })
}

/// Returns a pointer to the framebuffer's raw pixel data.
///
/// The pointer remains valid for the lifetime of the framebuffer handle.
/// Pixels are stored in row-major order, `width * height` packed u32 values
/// in the framebuffer's pixel format. The caller must not write through this
/// pointer; use `aether_fb_set_pixel` / `aether_fb_fill_rect` to modify.
#[no_mangle]
pub extern "C" fn aether_fb_get_pixels(fb: *mut aether_framebuffer_t) -> *const u32 {
    if fb.is_null() {
        return ptr::null();
    }
    catch_panic(|| unsafe {
        aether_framebuffer_t::with_inner_mut(fb, |fb| {
            fb.as_framebuffer_mut().pixels().as_ptr()
        })
    }).flatten().expect("fb handle validated non-null above")
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ DepthBuffer                                                          │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_depth_new(w: c_uint, h: c_uint) -> *mut aether_depth_buffer_t {
    match catch_panic(move || DepthBuffer::new(w as usize, h as usize)) {
        Some(Ok(d)) => aether_depth_buffer_t::wrap(d),
        _ => ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn aether_depth_destroy(d: *mut aether_depth_buffer_t) {
    if d.is_null() {
        return;
    }
    unsafe {
        let _ = aether_depth_buffer_t::unwrap(d);
    }
}

#[no_mangle]
pub extern "C" fn aether_depth_clear(d: *mut aether_depth_buffer_t) -> aether_error_t {
    if d.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_depth_buffer_t::with_inner_mut(d, |d| {
            d.clear();
            aether_error_t::AETHER_OK
        }).expect("depth handle validated non-null above")
    })
}

#[no_mangle]
pub extern "C" fn aether_depth_set_depth(d: *mut aether_depth_buffer_t, x: c_uint, y: c_uint, value: c_float) -> aether_error_t {
    if d.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        let result = aether_depth_buffer_t::with_inner_mut(d, |d| d.set_depth(x as usize, y as usize, value));
        match result {
            Some(true) => aether_error_t::AETHER_OK,
            Some(false) => aether_error_t::AETHER_INVALID_ARG,
            None => aether_error_t::AETHER_NULL_POINTER,
        }
    })
}

#[no_mangle]
pub extern "C" fn aether_depth_get_depth(d: *mut aether_depth_buffer_t, x: c_uint, y: c_uint, out: *mut c_float) -> aether_error_t {
    if out.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    if d.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        let result = aether_depth_buffer_t::with_inner_mut(d, |d| d.depth(x as usize, y as usize));
        match result {
            Some(Some(v)) => {
                *out = v;
                aether_error_t::AETHER_OK
            }
            Some(None) => aether_error_t::AETHER_INVALID_ARG,
            None => aether_error_t::AETHER_NULL_POINTER,
        }
    })
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ MeshVertex                                                           │
// └──────────────────────────────────────────────────────────────────────┘

/// Creates a mesh vertex POD value (passed by value, no destroy needed).
#[no_mangle]
pub extern "C" fn aether_vertex_new(
    position: aether_vec3_t,
    normal: aether_vec3_t,
    uv: aether_vec2_t,
    color: aether_color_t,
) -> aether_mesh_vertex_t {
    aether_mesh_vertex_t {
        position,
        normal,
        uv,
        color,
    }
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Mesh                                                                 │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_mesh_new(
    verts: *const aether_mesh_vertex_t,
    nverts: c_uint,
    indices: *const c_uint,
    nindices: c_uint,
) -> *mut aether_mesh_t {
    // Validate pointer/length combinations:
    // - If ptr is non-null, len may be zero (empty array).
    // - If ptr is null, len must be zero.
    // - A non-null ptr with len == 0 is valid (empty slice).
    // - A null ptr with len > 0 is invalid.
    if verts.is_null() && nverts != 0 {
        return ptr::null_mut();
    }
    if indices.is_null() && nindices != 0 {
        return ptr::null_mut();
    }

    let v_slice = if verts.is_null() || nverts == 0 {
        &[] as &[aether_mesh_vertex_t]
    } else {
        unsafe { std::slice::from_raw_parts(verts, nverts as usize) }
    };
    let i_slice = if indices.is_null() || nindices == 0 {
        &[] as &[c_uint]
    } else {
        unsafe { std::slice::from_raw_parts(indices, nindices as usize) }
    };

    let vertices: Vec<MeshVertex> = catch_panic(move || {
        v_slice
            .iter()
            .map(|v| MeshVertex {
                position: vec3_from_aether(v.position),
                normal: vec3_from_aether(v.normal),
                uv: Vec2::new(v.uv.x, v.uv.y),
                color: color_from_aether(v.color),
            })
            .collect()
    }).unwrap_or_default();

    let indices = IndexBuffer::from_vec(i_slice.iter().copied().collect());

    aether_mesh_t::wrap(Mesh::new(vertices, indices))
}

#[no_mangle]
pub extern "C" fn aether_mesh_destroy(mesh: *mut aether_mesh_t) {
    if mesh.is_null() {
        return;
    }
    unsafe {
        let _ = aether_mesh_t::unwrap(mesh);
    }
}

#[no_mangle]
pub extern "C" fn aether_mesh_cube(size: c_float) -> *mut aether_mesh_t {
    catch_panic(|| aether_mesh_t::wrap(Mesh::cube(size))).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_mesh_plane(size: c_float) -> *mut aether_mesh_t {
    catch_panic(|| aether_mesh_t::wrap(Mesh::plane(size))).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_mesh_triangle(
    ax: c_float, ay: c_float, az: c_float,
    bx: c_float, by: c_float, bz: c_float,
    cx: c_float, cy: c_float, cz: c_float,
) -> *mut aether_mesh_t {
    catch_panic(|| {
        aether_mesh_t::wrap(Mesh::triangle(
            Vec3::new(ax, ay, az),
            Vec3::new(bx, by, bz),
            Vec3::new(cx, cy, cz),
        ))
    }).unwrap_or(ptr::null_mut())
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Transform                                                            │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_transform_new(
    position: aether_vec3_t,
    rotation: aether_vec3_t,
    scale: aether_vec3_t,
) -> *mut aether_transform_t {
    catch_panic(|| {
        aether_transform_t::wrap(Transform::new(
            vec3_from_aether(position),
            vec3_from_aether(rotation),
            vec3_from_aether(scale),
        ))
    }).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_transform_destroy(t: *mut aether_transform_t) {
    if t.is_null() {
        return;
    }
    unsafe {
        let _ = aether_transform_t::unwrap(t);
    }
}

#[no_mangle]
pub extern "C" fn aether_transform_translation(position: aether_vec3_t) -> *mut aether_transform_t {
    catch_panic(|| {
        aether_transform_t::wrap(Transform::translation(vec3_from_aether(position)))
    }).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_transform_rotation(rotation: aether_vec3_t) -> *mut aether_transform_t {
    catch_panic(|| {
        aether_transform_t::wrap(Transform::rotation(vec3_from_aether(rotation)))
    }).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_transform_scaling(scale: aether_vec3_t) -> *mut aether_transform_t {
    catch_panic(|| {
        aether_transform_t::wrap(Transform::scaling(vec3_from_aether(scale)))
    }).unwrap_or(ptr::null_mut())
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Material (mesh::Material)                                            │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_material_new(albedo: aether_color_t) -> *mut aether_material_t {
    catch_panic(|| {
        aether_material_t::wrap(MeshMaterial::new(color_from_aether(albedo)))
    }).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_material_with_specular(
    albedo: aether_color_t,
    specular: aether_color_t,
    shininess: c_float,
) -> *mut aether_material_t {
    catch_panic(|| {
        aether_material_t::wrap(MeshMaterial::with_specular(
            color_from_aether(albedo),
            color_from_aether(specular),
            shininess,
        ))
    }).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_material_with_texture(
    albedo: aether_color_t,
    texture: *mut aether_texture_t,
) -> *mut aether_material_t {
    catch_panic(|| unsafe {
        let tex = if texture.is_null() {
            None
        } else {
            aether_texture_t::with_inner(texture, |t| Some(t.clone())).flatten()
        };
        let tex = tex.expect("texture handle must be valid when non-null");
        aether_material_t::wrap(MeshMaterial::with_texture(
            color_from_aether(albedo),
            tex,
        ))
    }).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_material_destroy(m: *mut aether_material_t) {
    if m.is_null() {
        return;
    }
    unsafe {
        let _ = aether_material_t::unwrap(m);
    }
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Texture                                                              │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_texture_solid(
    w: c_uint,
    h: c_uint,
    color: aether_color_t,
) -> *mut aether_texture_t {
    catch_panic(|| {
        Texture::solid(w as usize, h as usize, color_from_aether(color))
            .map(|t| aether_texture_t::wrap(t))
    }).flatten().unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_texture_gradient(
    w: c_uint,
    h: c_uint,
    a: aether_color_t,
    b: aether_color_t,
) -> *mut aether_texture_t {
    catch_panic(|| {
        Texture::gradient(w as usize, h as usize, color_from_aether(a), color_from_aether(b))
            .map(|t| aether_texture_t::wrap(t))
    }).flatten().unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_texture_destroy(tex: *mut aether_texture_t) {
    if tex.is_null() {
        return;
    }
    unsafe {
        let _ = aether_texture_t::unwrap(tex);
    }
}

#[no_mangle]
pub extern "C" fn aether_texture_set_bilinear(tex: *mut aether_texture_t, on: c_int) -> aether_error_t {
    if tex.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_texture_t::with_inner_mut(tex, |tex| {
            tex.set_bilinear(on != 0);
            aether_error_t::AETHER_OK
        }).expect("texture handle validated non-null above")
    })
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ DirectionalLight                                                     │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_dir_light_new(
    direction: aether_vec3_t,
    ambient: aether_color_t,
    diffuse: aether_color_t,
    specular: aether_color_t,
) -> *mut aether_directional_light_t {
    catch_panic(|| {
        aether_directional_light_t::wrap(DirectionalLight::new(
            vec3_from_aether(direction),
            color_from_aether(ambient),
            color_from_aether(diffuse),
            color_from_aether(specular),
        ))
    }).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_dir_light_destroy(light: *mut aether_directional_light_t) {
    if light.is_null() {
        return;
    }
    unsafe {
        let _ = aether_directional_light_t::unwrap(light);
    }
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Camera (mesh::Camera)                                                │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_camera_new(
    eye: aether_vec3_t,
    target: aether_vec3_t,
    up: aether_vec3_t,
    fovy_radians: c_float,
    near: c_float,
    far: c_float,
) -> *mut aether_camera_t {
    catch_panic(|| {
        aether_camera_t::wrap(Camera::new(
            vec3_from_aether(eye),
            vec3_from_aether(target),
            vec3_from_aether(up),
            fovy_radians,
            near,
            far,
        ))
    }).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_camera_destroy(cam: *mut aether_camera_t) {
    if cam.is_null() {
        return;
    }
    unsafe {
        let _ = aether_camera_t::unwrap(cam);
    }
}

#[no_mangle]
pub extern "C" fn aether_camera_default_front() -> *mut aether_camera_t {
    catch_panic(|| aether_camera_t::wrap(Camera::default_front())).unwrap_or(ptr::null_mut())
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ SceneObject                                                          │
// │                                                                      │
// │ Primary names: aether_scene_object_new / aether_scene_object_destroy   │
// └──────────────────────────────────────────────────────────────────────┐

/// Creates a scene object from a mesh, transform, and material.
///
/// **Ownership:** borrows `mesh`, `transform`, and `material` (clones their
/// data into the new object). The caller retains ownership of those handles
/// and must still destroy them.
#[no_mangle]
pub extern "C" fn aether_scene_object_new(
    mesh: *mut aether_mesh_t,
    transform: *mut aether_transform_t,
    material: *mut aether_material_t,
) -> *mut aether_scene_object_t {
    catch_panic(|| unsafe {
        let m = if mesh.is_null() {
            Mesh::cube(1.0)
        } else {
            aether_mesh_t::with_inner(mesh, |m| m.clone())
                .unwrap_or_else(|| Mesh::cube(1.0))
        };
        let t = if transform.is_null() {
            Transform::translation(Vec3::ZERO)
        } else {
            aether_transform_t::with_inner(transform, |t| t.clone())
                .unwrap_or_else(|| Transform::translation(Vec3::ZERO))
        };
        let mat = if material.is_null() {
            MeshMaterial::new(Color::WHITE)
        } else {
            aether_material_t::with_inner(material, |m| m.clone())
                .unwrap_or_else(|| MeshMaterial::new(Color::WHITE))
        };
        aether_scene_object_t::wrap(SceneObject::new(m, t, mat))
    }).unwrap_or(ptr::null_mut())
}

/// Destroys a scene object handle (consumes ownership of the handle).
#[no_mangle]
pub extern "C" fn aether_scene_object_destroy(obj: *mut aether_scene_object_t) {
    if obj.is_null() {
        return;
    }
    unsafe {
        let _ = aether_scene_object_t::unwrap(obj);
    }
}

/// Sets the transform of a scene object handle (direct modification, not the
/// scene's copy if already added via `aether_scene_add`).
///
/// Returns `AETHER_NULL_POINTER` if `obj` or `transform` is NULL.
#[no_mangle]
pub extern "C" fn aether_scene_object_set_transform(
    obj: *mut aether_scene_object_t,
    transform: *mut aether_transform_t,
) -> aether_error_t {
    if obj.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    if transform.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_scene_object_t::with_inner_mut(obj, |obj| {
            aether_transform_t::with_inner(transform, |transform| {
                obj.transform = transform.clone();
                aether_error_t::AETHER_OK
            }).expect("transform handle validated non-null above")
        }).expect("obj handle validated non-null above")
    })
}

/// Sets the material of a scene object handle (direct modification, not the
/// scene's copy if already added via `aether_scene_add`).
///
/// Returns `AETHER_NULL_POINTER` if `obj` or `material` is NULL.
#[no_mangle]
pub extern "C" fn aether_scene_object_set_material(
    obj: *mut aether_scene_object_t,
    material: *mut aether_material_t,
) -> aether_error_t {
    if obj.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    if material.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_scene_object_t::with_inner_mut(obj, |obj| {
            aether_material_t::with_inner(material, |material| {
                obj.material = material.clone();
                aether_error_t::AETHER_OK
            }).expect("material handle validated non-null above")
        }).expect("obj handle validated non-null above")
    })
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Scene                                                                │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_scene_new() -> *mut aether_scene_t {
    catch_panic(|| aether_scene_t::wrap(Scene::new())).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_scene_destroy(scene: *mut aether_scene_t) {
    if scene.is_null() {
        return;
    }
    unsafe {
        let _ = aether_scene_t::unwrap(scene);
    }
}

/// Adds an object to the scene.
///
/// **Ownership:** borrows `object` (clones the SceneObject into the scene).
/// The caller retains ownership of `object` and must still destroy it.
///
/// Returns `AETHER_NULL_POINTER` if `scene` or `object` is NULL.
#[no_mangle]
pub extern "C" fn aether_scene_add(scene: *mut aether_scene_t, object: *mut aether_scene_object_t) -> aether_error_t {
    if scene.is_null() || object.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_scene_t::with_inner_mut(scene, |scene| {
            aether_scene_object_t::with_inner_mut(object, |obj| {
                scene.add(obj.clone());
                aether_error_t::AETHER_OK
            }).expect("object handle validated non-null above")
        }).expect("scene handle validated non-null above")
    })
}

#[no_mangle]
pub extern "C" fn aether_scene_clear(scene: *mut aether_scene_t) -> aether_error_t {
    if scene.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_scene_t::with_inner_mut(scene, |scene| {
            scene.clear();
            aether_error_t::AETHER_OK
        }).expect("scene handle validated non-null above")
    })
}

#[no_mangle]
pub extern "C" fn aether_scene_len(scene: *mut aether_scene_t) -> c_uint {
    if scene.is_null() {
        return 0;
    }
    catch_panic(|| unsafe {
        aether_scene_t::with_inner(scene, |s| s.len() as c_uint)
    }).flatten().expect("scene handle validated non-null above")
}

/// Sets the transform of the object at `index` in the scene.
///
/// Returns `AETHER_INVALID_ARG` if `index` is out of bounds.
/// Returns `AETHER_NULL_POINTER` if `scene` or `transform` is NULL.
#[no_mangle]
pub extern "C" fn aether_scene_set_object_transform(
    scene: *mut aether_scene_t,
    index: c_uint,
    transform: *mut aether_transform_t,
) -> aether_error_t {
    if scene.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    if transform.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_scene_t::with_inner_mut(scene, |scene| {
            aether_transform_t::with_inner(transform, |transform| {
                match scene.object_mut(index as usize) {
                    Some(obj) => {
                        obj.transform = transform.clone();
                        aether_error_t::AETHER_OK
                    }
                    None => aether_error_t::AETHER_INVALID_ARG,
                }
            }).expect("transform handle validated non-null above")
        }).expect("scene handle validated non-null above")
    })
}

/// Sets the material of the object at `index` in the scene.
///
/// Returns `AETHER_INVALID_ARG` if `index` is out of bounds.
/// Returns `AETHER_NULL_POINTER` if `scene` or `material` is NULL.
#[no_mangle]
pub extern "C" fn aether_scene_set_object_material(
    scene: *mut aether_scene_t,
    index: c_uint,
    material: *mut aether_material_t,
) -> aether_error_t {
    if scene.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    if material.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_scene_t::with_inner_mut(scene, |scene| {
            aether_material_t::with_inner(material, |material| {
                match scene.object_mut(index as usize) {
                    Some(obj) => {
                        obj.material = material.clone();
                        aether_error_t::AETHER_OK
                    }
                    None => aether_error_t::AETHER_INVALID_ARG,
                }
            }).expect("material handle validated non-null above")
        }).expect("scene handle validated non-null above")
    })
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ CPU Renderer (renderer::Renderer)                                    │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_renderer_new() -> *mut aether_renderer_t {
    catch_panic(|| aether_renderer_t::wrap(Renderer::default_camera())).unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_renderer_destroy(r: *mut aether_renderer_t) {
    if r.is_null() {
        return;
    }
    unsafe {
        let _ = aether_renderer_t::unwrap(r);
    }
}

/// Draws a single triangle through the CPU renderer.
///
/// `tri` describes the triangle's three vertex positions and per-vertex
/// colors. The renderer transforms by its camera's view-projection matrix
/// and rasterizes with depth testing.
///
/// Returns `AETHER_NULL_POINTER` if any handle is NULL.
#[no_mangle]
pub extern "C" fn aether_renderer_draw_triangle(
    r: *mut aether_renderer_t,
    fb: *mut aether_framebuffer_t,
    depth: *mut aether_depth_buffer_t,
    tri: *const aether_triangle_t,
) -> aether_error_t {
    if r.is_null() || fb.is_null() || depth.is_null() || tri.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_renderer_t::with_inner_mut(r, |r| {
            aether_framebuffer_t::with_inner_mut(fb, |fb| {
                let mut fb_view = fb.as_framebuffer_mut();
                aether_depth_buffer_t::with_inner_mut(depth, |depth| {
                    let t = &*(tri as *const aether_triangle_t);
                    let tri = Triangle::new(
                        Vec3::new(t.a.x, t.a.y, t.a.z),
                        Vec3::new(t.b.x, t.b.y, t.b.z),
                        Vec3::new(t.c.x, t.c.y, t.c.z),
                        Color::rgba(t.color_a.r, t.color_a.g, t.color_a.b, t.color_a.a),
                        Color::rgba(t.color_b.r, t.color_b.g, t.color_b.b, t.color_b.a),
                        Color::rgba(t.color_c.r, t.color_c.g, t.color_c.b, t.color_c.a),
                    );
                    r.draw_triangle(&mut fb_view, depth, &tri);
                    aether_error_t::AETHER_OK
                }).expect("depth handle validated non-null above")
            }).expect("fb handle validated non-null above")
        }).expect("renderer handle validated non-null above")
    })
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Scene rendering (CPU)                                                │
// └──────────────────────────────────────────────────────────────────────┐

/// Renders every object in `scene` into `fb` with depth testing against
/// `depth`, using `camera` for view-projection. Returns the number of
/// triangles submitted (before culling/clipping).
///
/// Returns `AETHER_NULL_POINTER` if any handle is NULL.
#[no_mangle]
pub extern "C" fn aether_scene_draw(
    scene: *mut aether_scene_t,
    fb: *mut aether_framebuffer_t,
    depth: *mut aether_depth_buffer_t,
    camera: *mut aether_camera_t,
) -> c_uint {
    if scene.is_null() || fb.is_null() || depth.is_null() || camera.is_null() {
        return 0;
    }
    catch_panic(|| unsafe {
        aether_scene_t::with_inner(scene, |scene| {
            let scene_clone = scene.clone();

            aether_framebuffer_t::with_inner_mut(fb, |fb| {
                let mut fb_view = fb.as_framebuffer_mut();

                aether_depth_buffer_t::with_inner_mut(depth, |depth| {
                    aether_camera_t::with_inner(camera, |camera| {
                        let camera_clone = camera.clone();
                        let count = scene_clone.draw(&mut fb_view, depth, &camera_clone);
                        Some(count as c_uint)
                    }).expect("camera handle validated non-null above")
                }).expect("depth handle validated non-null above")
            }).expect("fb handle validated non-null above")
        }).expect("scene handle validated non-null above")
    }).flatten().unwrap_or(0)
}

/// Renders every object with per-fragment Blinn-Phong shading and shadow
/// mapping (2-pass: light-space depth pass, then camera pass with 3×3 PCF).
/// Returns the number of triangles submitted in the camera pass.
///
/// Returns `AETHER_NULL_POINTER` if any handle is NULL.
#[no_mangle]
pub extern "C" fn aether_scene_draw_lit_with_shadows(
    scene: *mut aether_scene_t,
    fb: *mut aether_framebuffer_t,
    depth: *mut aether_depth_buffer_t,
    camera: *mut aether_camera_t,
    light: *mut aether_directional_light_t,
    shadow_map: *mut aether_shadow_map_t,
) -> c_uint {
    if scene.is_null() || fb.is_null() || depth.is_null() || camera.is_null()
        || light.is_null() || shadow_map.is_null() {
        return 0;
    }
    catch_panic(|| unsafe {
        aether_scene_t::with_inner(scene, |scene| {
            let scene_clone = scene.clone();

            aether_framebuffer_t::with_inner_mut(fb, |fb| {
                let mut fb_view = fb.as_framebuffer_mut();

                aether_depth_buffer_t::with_inner_mut(depth, |depth| {
                    aether_camera_t::with_inner(camera, |camera| {
                        let camera_clone = camera.clone();

                        aether_directional_light_t::with_inner(light, |light| {
                            let light_clone = light.clone();

                            aether_shadow_map_t::with_inner_mut(shadow_map, |shadow_map| {
                                let mut shadow_clone = shadow_map.clone();
                                let count = scene_clone.draw_lit_with_shadows(
                                    &mut fb_view, depth, &camera_clone, &light_clone, &mut shadow_clone,
                                );
                                Some(count as c_uint)
                            }).expect("shadow_map handle validated non-null above")
                        }).expect("light handle validated non-null above")
                    }).expect("camera handle validated non-null above")
                }).expect("depth handle validated non-null above")
            }).expect("fb handle validated non-null above")
        }).expect("scene handle validated non-null above")
    }).flatten().unwrap_or(0)
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Shadow map                                                           │
// └──────────────────────────────────────────────────────────────────────┐

#[no_mangle]
pub extern "C" fn aether_shadow_new(
    width: c_uint,
    height: c_uint,
    light_vp: aether_mat4_t,
) -> *mut aether_shadow_map_t {
    catch_panic(|| {
        ShadowMap::new(width as usize, height as usize, mat4_from_aether(light_vp))
            .map(|sm| aether_shadow_map_t::wrap(sm))
            .ok()
    }).flatten().unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_shadow_from_directional_light(
    width: c_uint,
    height: c_uint,
    light: *mut aether_directional_light_t,
    center_x: c_float,
    center_y: c_float,
    center_z: c_float,
    half_extent: c_float,
    distance: c_float,
    near: c_float,
    far: c_float,
) -> *mut aether_shadow_map_t {
    if light.is_null() {
        return ptr::null_mut();
    }
    catch_panic(|| unsafe {
        aether_directional_light_t::with_inner(light, |light| {
            let light_clone = light.clone();
            let center = Vec3::new(center_x, center_y, center_z);
            ShadowMap::from_directional_light(
                width as usize, height as usize, &light_clone, center, half_extent, distance, near, far,
            ).map(|sm| aether_shadow_map_t::wrap(sm))
                .ok()
        }).expect("light handle validated non-null above")
    }).flatten().unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub extern "C" fn aether_shadow_destroy(sm: *mut aether_shadow_map_t) {
    if sm.is_null() {
        return;
    }
    unsafe {
        let _ = aether_shadow_map_t::unwrap(sm);
    }
}

#[no_mangle]
pub extern "C" fn aether_shadow_clear(sm: *mut aether_shadow_map_t) -> aether_error_t {
    if sm.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_shadow_map_t::with_inner_mut(sm, |sm| {
            sm.clear();
            aether_error_t::AETHER_OK
        }).expect("shadow_map handle validated non-null above")
    })
}

#[no_mangle]
pub extern "C" fn aether_shadow_width(sm: *mut aether_shadow_map_t) -> c_uint {
    if sm.is_null() {
        return 0;
    }
    catch_panic(|| unsafe {
        aether_shadow_map_t::with_inner(sm, |sm| sm.width() as c_uint)
    }).flatten().expect("shadow_map handle validated non-null above")
}

#[no_mangle]
pub extern "C" fn aether_shadow_height(sm: *mut aether_shadow_map_t) -> c_uint {
    if sm.is_null() {
        return 0;
    }
    catch_panic(|| unsafe {
        aether_shadow_map_t::with_inner(sm, |sm| sm.height() as c_uint)
    }).flatten().expect("shadow_map handle validated non-null above")
}

/// Sets the constant depth bias for shadow acne prevention.
///
/// `bias` is subtracted from the fragment depth before comparison against the
/// shadow map. Higher values reduce shadow acne but can cause peter-panning
/// (shadows detaching from casters).
///
/// Returns `AETHER_NULL_POINTER` if `sm` is NULL.
#[no_mangle]
pub extern "C" fn aether_shadow_set_bias(sm: *mut aether_shadow_map_t, bias: c_float) -> aether_error_t {
    if sm.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_shadow_map_t::with_inner_mut(sm, |sm| {
            sm.bias = bias;
            aether_error_t::AETHER_OK
        }).expect("shadow_map handle validated non-null above")
    })
}

/// Sets the slope-scaled bias multiplier for shadow acne prevention.
///
/// Applied as `slope_bias * (1.0 - ndotl)`. Higher values reduce shadow acne
/// on steeply angled surfaces.
///
/// Returns `AETHER_NULL_POINTER` if `sm` is NULL.
#[no_mangle]
pub extern "C" fn aether_shadow_set_slope_bias(sm: *mut aether_shadow_map_t, slope_bias: c_float) -> aether_error_t {
    if sm.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    catch_error(|| unsafe {
        aether_shadow_map_t::with_inner_mut(sm, |sm| {
            sm.slope_bias = slope_bias;
            aether_error_t::AETHER_OK
        }).expect("shadow_map handle validated non-null above")
    })
}

/// Rasterizes a single triangle's depth into the shadow map.
///
/// Arguments: shadow_map, then per-vertex clip-space position (x, y, z, w)
/// for vertices 0, 1, 2 (12 floats total).
///
/// Does nothing if `sm` is NULL.
#[no_mangle]
pub extern "C" fn aether_shadow_rasterize_depth_triangle(
    sm: *mut aether_shadow_map_t,
    v0x: c_float, v0y: c_float, v0z: c_float, v0w: c_float,
    v1x: c_float, v1y: c_float, v1z: c_float, v1w: c_float,
    v2x: c_float, v2y: c_float, v2z: c_float, v2w: c_float,
) {
    if sm.is_null() {
        return;
    }
    catch_panic(|| unsafe {
        aether_shadow_map_t::with_inner_mut(sm, |sm| {
            let v0 = Vec4::new(v0x, v0y, v0z, v0w);
            let v1 = Vec4::new(v1x, v1y, v1z, v1w);
            let v2 = Vec4::new(v2x, v2y, v2z, v2w);
            sm.rasterize_depth_triangle(v0, v1, v2);
        }).expect("shadow_map handle validated non-null above")
    });
}

/// Samples visibility for a world-space point using 3×3 PCF filtering.
/// Returns 1.0 when fully lit, 0.0 when fully shadowed.
///
/// Returns 1.0 if `sm` is NULL.
#[no_mangle]
pub extern "C" fn aether_shadow_sample_pcf(
    sm: *mut aether_shadow_map_t,
    world_x: c_float,
    world_y: c_float,
    world_z: c_float,
    ndotl: c_float,
) -> c_float {
    if sm.is_null() {
        return 1.0;
    }
    catch_panic(|| unsafe {
        aether_shadow_map_t::with_inner(sm, |sm| {
            let world_pos = Vec3::new(world_x, world_y, world_z);
            sm.sample_pcf(world_pos, ndotl)
        }).expect("shadow_map handle validated non-null above")
    }).unwrap_or(1.0)
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ GPU renderer (feature `gpu`)                                         │
// └──────────────────────────────────────────────────────────────────────┐

/// Creates a GPU context (requires `gpu` feature).
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_ctx_new() -> *mut aether_gpu_context_t {
    match catch_panic(|| pollster::block_on(GpuContext::new())) {
        Some(Ok(ctx)) => aether_gpu_context_t::wrap(ctx),
        _ => ptr::null_mut(),
    }
}

/// Destroys a GPU context (requires `gpu` feature).
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_ctx_destroy(ctx: *mut aether_gpu_context_t) {
    if ctx.is_null() {
        return;
    }
    unsafe {
        let _ = aether_gpu_context_t::unwrap(ctx);
    }
}

/// Returns the GPU adapter name as a heap-allocated C string (requires `gpu` feature).
///
/// **Ownership:** The returned pointer is a freshly allocated `CString`
/// transferred to the caller. The caller must free it with
/// [`aether_gpu_string_free`] when done. The pointer remains valid until
/// freed; it is independent of the context's lifetime.
///
/// Returns `NULL` if `ctx` is null, invalid, or if no adapter name is
/// available.
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_ctx_adapter_name(ctx: *mut aether_gpu_context_t) -> *const c_char {
    if ctx.is_null() {
        return ptr::null();
    }
    catch_panic(|| unsafe {
        aether_gpu_context_t::with_inner(ctx, |ctx| {
            let name = ctx.adapter_name();
            let c_string = std::ffi::CString::new(name).ok()?;
            let ptr = c_string.into_raw();
            Some(ptr as *const c_char)
        }).expect("ctx handle validated non-null above")
    }).flatten().unwrap_or(ptr::null())
}

/// Frees a C string previously returned by [`aether_gpu_ctx_adapter_name`].
///
/// Passing `NULL` is safe (no-op).
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_string_free(s: *mut c_char) {
    if s.is_null() {
        return;
    }
    unsafe {
        let _ = std::ffi::CString::from_raw(s);
    }
}

/// Creates a GPU renderer (requires `gpu` feature).
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_renderer_new(ctx: *mut aether_gpu_context_t, w: c_uint, h: c_uint, shadow_res: c_uint) -> *mut aether_gpu_renderer_t {
    if ctx.is_null() {
        return ptr::null_mut();
    }
    catch_panic(|| unsafe {
        let result = aether_gpu_context_t::with_inner_mut(ctx, |ctx| {
            GpuRenderer::new(ctx, w, h, shadow_res)
        });
        match result {
            Some(Ok(r)) => Some(aether_gpu_renderer_t::wrap(r)),
            _ => None,
        }
    }).flatten().unwrap_or(ptr::null_mut())
}

/// Destroys a GPU renderer (requires `gpu` feature).
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_renderer_destroy(r: *mut aether_gpu_renderer_t) {
    if r.is_null() {
        return;
    }
    unsafe {
        let _ = aether_gpu_renderer_t::unwrap(r);
    }
}

/// Renders a scene with the GPU renderer and returns an OwnedFramebuffer handle
/// (requires `gpu` feature).
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_renderer_render_scene(
    r: *mut aether_gpu_renderer_t,
    scene: *mut aether_scene_t,
    camera: *mut aether_camera_t,
    light: *mut aether_directional_light_t,
    shadow_center_x: c_float,
    shadow_center_y: c_float,
    shadow_center_z: c_float,
    shadow_half_extent: c_float,
) -> *mut aether_framebuffer_t {
    if r.is_null() || scene.is_null() || camera.is_null() || light.is_null() {
        return ptr::null_mut();
    }
    catch_panic(|| unsafe {
        let result = aether_gpu_renderer_t::with_inner_mut(r, |r| {
            let scene_opt = aether_scene_t::with_inner(scene, |s| Some(s.clone()));
            let camera_opt = aether_camera_t::with_inner(camera, |c| Some(c.clone()));
            let light_opt = aether_directional_light_t::with_inner(light, |l| Some(l.clone()));
            match (scene_opt, camera_opt, light_opt) {
                (Some(Some(scene)), Some(Some(camera)), Some(Some(light))) => {
                    r.render_scene(
                        &scene,
                        &camera,
                        &light,
                        Vec3::new(shadow_center_x, shadow_center_y, shadow_center_z),
                        shadow_half_extent,
                    ).ok()
                }
                _ => None,
            }
        });
        match result {
            Some(Some(fb)) => Some(aether_framebuffer_t::wrap(fb)),
            _ => None,
        }
    }).flatten().unwrap_or(ptr::null_mut())
}

// GPU renderer stubs when `gpu` feature is disabled.
#[cfg(not(feature = "gpu"))]
#[no_mangle]
pub extern "C" fn aether_gpu_ctx_new() -> *mut aether_gpu_context_t {
    ptr::null_mut()
}

#[cfg(not(feature = "gpu"))]
#[no_mangle]
pub extern "C" fn aether_gpu_ctx_destroy(_ctx: *mut aether_gpu_context_t) {}

#[cfg(not(feature = "gpu"))]
#[no_mangle]
pub extern "C" fn aether_gpu_ctx_adapter_name(_ctx: *mut aether_gpu_context_t) -> *const c_char {
    ptr::null()
}

#[cfg(not(feature = "gpu"))]
#[no_mangle]
pub extern "C" fn aether_gpu_string_free(_s: *mut c_char) {}

#[cfg(not(feature = "gpu"))]
#[no_mangle]
pub extern "C" fn aether_gpu_renderer_new(_ctx: *mut aether_gpu_context_t, _w: c_uint, _h: c_uint, _shadow_res: c_uint) -> *mut aether_gpu_renderer_t {
    ptr::null_mut()
}

#[cfg(not(feature = "gpu"))]
#[no_mangle]
pub extern "C" fn aether_gpu_renderer_destroy(_r: *mut aether_gpu_renderer_t) {}

#[cfg(not(feature = "gpu"))]
#[no_mangle]
pub extern "C" fn aether_gpu_renderer_render_scene(
    _r: *mut aether_gpu_renderer_t,
    _scene: *mut aether_scene_t,
    _camera: *mut aether_camera_t,
    _light: *mut aether_directional_light_t,
    _shadow_center_x: c_float,
    _shadow_center_y: c_float,
    _shadow_center_z: c_float,
    _shadow_half_extent: c_float,
) -> *mut aether_framebuffer_t {
    ptr::null_mut()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr;

    #[cfg(feature = "gpu")]
    use crate::gpu::GpuContext;
    #[cfg(feature = "gpu")]
    use pollster;

    #[cfg(feature = "gpu")]
    use std::os::raw::c_char;

    /// `aether_gpu_ctx_adapter_name(NULL)` must return NULL, never dereference null.
    #[cfg(feature = "gpu")]
    #[test]
    fn adapter_name_null_context_returns_null() {
        let result = aether_gpu_ctx_adapter_name(ptr::null_mut());
        assert!(result.is_null(), "null context should return null pointer");
    }

    /// `aether_gpu_string_free(NULL)` must be a safe no-op.
    #[cfg(feature = "gpu")]
    #[test]
    fn adapter_name_free_null_is_safe() {
        aether_gpu_string_free(ptr::null_mut());
        // If we got here without panicking/aborting, the no-op worked.
    }

    /// The CString allocate/free roundtrip is sound: allocate, read, free.
    #[cfg(feature = "gpu")]
    #[test]
    fn adapter_name_cstring_roundtrip() {
        let name = b"TestAdapter";
        // Simulate what aether_gpu_ctx_adapter_name does internally.
        let c_string = std::ffi::CString::new(name).expect("CString must not contain interior nul");
        let ptr = c_string.into_raw() as *const c_char;

        // Pointer must be non-null and null-terminated.
        assert!(!ptr.is_null());
        unsafe {
            let c_str = std::ffi::CStr::from_ptr(ptr);
            assert_eq!(c_str.to_bytes(), b"TestAdapter");
        }

        // Freeing must not panic or leak.
        aether_gpu_string_free(ptr as *mut c_char);
    }

    /// Non-null context returns a valid C string (when a GPU adapter exists).
    #[cfg(feature = "gpu")]
    #[test]
    fn adapter_name_valid_context_returns_string() {
        // Best-effort: try to create a real context. If no GPU is available,
        // GpuContext::new() returns an error and we skip the assertion.
        match pollster::block_on(crate::gpu::GpuContext::new()) {
            Ok(ctx) => {
                let handle = aether_gpu_context_t::wrap(ctx);
                let name_ptr = aether_gpu_ctx_adapter_name(handle);
                assert!(
                    !name_ptr.is_null(),
                    "adapter name should not be null for a valid context"
                );
                unsafe {
                    let c_str = std::ffi::CStr::from_ptr(name_ptr);
                    assert!(
                        !c_str.to_bytes().is_empty(),
                        "adapter name should be non-empty"
                    );
                }
                aether_gpu_string_free(name_ptr as *mut c_char);
            }
            Err(_) => {
                // No GPU available in this environment — skip the happy-path test.
            }
        }
    }

    // ┌──────────────────────────────────────────────────────────────────┐
    // │ NULL handle safety tests                                         │
    // └──────────────────────────────────────────────────────────────────┘

    /// NULL handle to destroy functions must be safe no-ops.
    #[test]
    fn destroy_null_handles_are_safe() {
        aether_fb_destroy(ptr::null_mut());
        aether_depth_destroy(ptr::null_mut());
        aether_mesh_destroy(ptr::null_mut());
        aether_transform_destroy(ptr::null_mut());
        aether_material_destroy(ptr::null_mut());
        aether_texture_destroy(ptr::null_mut());
        aether_dir_light_destroy(ptr::null_mut());
        aether_camera_destroy(ptr::null_mut());
        aether_scene_object_destroy(ptr::null_mut());
        aether_scene_destroy(ptr::null_mut());
        aether_renderer_destroy(ptr::null_mut());
        aether_shadow_destroy(ptr::null_mut());
        // If we got here without panicking, all NULL destroys are safe.
    }

    /// NULL handle to query functions must return AETHER_NULL_POINTER or 0.
    #[test]
    fn query_null_handles_return_errors() {
        assert_eq!(
            aether_fb_clear(ptr::null_mut(), aether_color_t { r: 0, g: 0, b: 0, a: 255 }),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_fb_set_pixel(ptr::null_mut(), 0, 0, aether_color_t { r: 0, g: 0, b: 0, a: 255 }),
            aether_error_t::AETHER_NULL_POINTER
        );
        let mut out = aether_color_t { r: 0, g: 0, b: 0, a: 0 };
        assert_eq!(
            aether_fb_get_pixel(ptr::null_mut(), 0, 0, &mut out),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_fb_fill_rect(ptr::null_mut(), 0, 0, 1, 1, aether_color_t { r: 0, g: 0, b: 0, a: 255 }),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(aether_fb_width(ptr::null_mut()), 0);
        assert_eq!(aether_fb_height(ptr::null_mut()), 0);
        assert_eq!(
            aether_depth_clear(ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_depth_set_depth(ptr::null_mut(), 0, 0, 0.0),
            aether_error_t::AETHER_NULL_POINTER
        );
        let mut v = 0.0;
        assert_eq!(
            aether_depth_get_depth(ptr::null_mut(), 0, 0, &mut v),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_texture_set_bilinear(ptr::null_mut(), 1),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_scene_object_set_transform(ptr::null_mut(), ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_scene_object_set_material(ptr::null_mut(), ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_scene_add(ptr::null_mut(), ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_scene_clear(ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(aether_scene_len(ptr::null_mut()), 0);
        assert_eq!(
            aether_scene_set_object_transform(ptr::null_mut(), 0, ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_scene_set_object_material(ptr::null_mut(), 0, ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_renderer_draw_triangle(ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_scene_draw(ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
            0
        );
        assert_eq!(
            aether_scene_draw_lit_with_shadows(
                ptr::null_mut(), ptr::null_mut(), ptr::null_mut(),
                ptr::null_mut(), ptr::null_mut(), ptr::null_mut()
            ),
            0
        );
        assert_eq!(
            aether_shadow_clear(ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_shadow_set_bias(ptr::null_mut(), 0.0),
            aether_error_t::AETHER_NULL_POINTER
        );
        assert_eq!(
            aether_shadow_set_slope_bias(ptr::null_mut(), 0.0),
            aether_error_t::AETHER_NULL_POINTER
        );
    }

    /// NULL output pointer must return AETHER_NULL_POINTER.
    #[test]
    fn null_output_pointer_returns_error() {
        let fb = aether_fb_new(10, 10, 2); // RGBA8888
        assert!(!fb.is_null());

        let mut out = aether_color_t { r: 0, g: 0, b: 0, a: 0 };
        assert_eq!(
            aether_fb_get_pixel(fb, 0, 0, ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );

        let d = aether_depth_new(10, 10);
        assert!(!d.is_null());
        assert_eq!(
            aether_depth_get_depth(d, 0, 0, ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );

        aether_fb_destroy(fb);
        aether_depth_destroy(d);
    }

    /// Invalid pixel format must return NULL constructor.
    #[test]
    fn invalid_pixel_format_returns_null() {
        assert!(aether_fb_new(10, 10, 99).is_null());
    }

    /// Zero dimensions must return NULL constructor.
    #[test]
    fn zero_dimensions_return_null() {
        assert!(aether_fb_new(0, 10, 2).is_null());
        assert!(aether_fb_new(10, 0, 2).is_null());
        assert!(aether_depth_new(0, 10).is_null());
        assert!(aether_depth_new(10, 0).is_null());
    }

    /// NULL pointer with non-zero length in mesh_new must return NULL.
    #[test]
    fn null_pointer_with_nonzero_length_returns_null() {
        assert!(aether_mesh_new(ptr::null(), 3, ptr::null(), 0).is_null());
        assert!(aether_mesh_new(ptr::null(), 0, ptr::null(), 3).is_null());
    }

    /// Empty arrays (null ptr, zero len) in mesh_new must succeed.
    #[test]
    fn empty_arrays_in_mesh_new_succeed() {
        let mesh = aether_mesh_new(ptr::null(), 0, ptr::null(), 0);
        assert!(!mesh.is_null());
        aether_mesh_destroy(mesh);
    }

    /// NULL out pointer in depth_get_depth must return AETHER_NULL_POINTER.
    #[test]
    fn null_out_pointer_in_depth_get_depth() {
        let d = aether_depth_new(10, 10);
        assert!(!d.is_null());
        assert_eq!(
            aether_depth_get_depth(d, 0, 0, ptr::null_mut()),
            aether_error_t::AETHER_NULL_POINTER
        );
        aether_depth_destroy(d);
    }

    /// Resource creation/destruction roundtrip must not leak or panic.
    #[test]
    fn resource_create_destroy_roundtrip() {
        let fb = aether_fb_new(100, 100, 2);
        assert!(!fb.is_null());
        aether_fb_destroy(fb);

        let d = aether_depth_new(100, 100);
        assert!(!d.is_null());
        aether_depth_destroy(d);

        let m = aether_mesh_cube(1.0);
        assert!(!m.is_null());
        aether_mesh_destroy(m);

        let t = aether_transform_new(
            aether_vec3_t { x: 0.0, y: 0.0, z: 0.0 },
            aether_vec3_t { x: 0.0, y: 0.0, z: 0.0 },
            aether_vec3_t { x: 1.0, y: 1.0, z: 1.0 },
        );
        assert!(!t.is_null());
        aether_transform_destroy(t);

        let mat = aether_material_new(aether_color_t { r: 255, g: 0, b: 0, a: 255 });
        assert!(!mat.is_null());
        aether_material_destroy(mat);

        let tex = aether_texture_solid(10, 10, aether_color_t { r: 255, g: 0, b: 0, a: 255 });
        assert!(!tex.is_null());
        aether_texture_destroy(tex);

        let light = aether_dir_light_new(
            aether_vec3_t { x: 0.0, y: -1.0, z: 0.0 },
            aether_color_t { r: 0, g: 0, b: 0, a: 255 },
            aether_color_t { r: 255, g: 255, b: 255, a: 255 },
            aether_color_t { r: 255, g: 255, b: 255, a: 255 },
        );
        assert!(!light.is_null());
        aether_dir_light_destroy(light);

        let cam = aether_camera_new(
            aether_vec3_t { x: 0.0, y: 0.0, z: 5.0 },
            aether_vec3_t { x: 0.0, y: 0.0, z: 0.0 },
            aether_vec3_t { x: 0.0, y: 1.0, z: 0.0 },
            1.0, 0.1, 100.0,
        );
        assert!(!cam.is_null());
        aether_camera_destroy(cam);

        let scene = aether_scene_new();
        assert!(!scene.is_null());
        aether_scene_destroy(scene);

        let shadow = aether_shadow_new(64, 64, aether_mat4_t { cols: [[1.0,0.0,0.0,0.0],[0.0,1.0,0.0,0.0],[0.0,0.0,1.0,0.0],[0.0,0.0,0.0,1.0]] });
        assert!(!shadow.is_null());
        aether_shadow_destroy(shadow);

        let renderer = aether_renderer_new();
        assert!(!renderer.is_null());
        aether_renderer_destroy(renderer);
    }

    /// Repeated create/destroy cycles must not leak or panic.
    #[test]
    fn repeated_create_destroy() {
        for _ in 0..100 {
            let fb = aether_fb_new(10, 10, 2);
            assert!(!fb.is_null());
            aether_fb_destroy(fb);

            let m = aether_mesh_cube(1.0);
            assert!(!m.is_null());
            aether_mesh_destroy(m);

            let scene = aether_scene_new();
            assert!(!scene.is_null());
            aether_scene_destroy(scene);
        }
    }

    /// Out-of-bounds index in scene setters must return AETHER_INVALID_ARG.
    #[test]
    fn out_of_bounds_index_returns_invalid_arg() {
        let scene = aether_scene_new();
        assert!(!scene.is_null());

        let t = aether_transform_new(
            aether_vec3_t { x: 0.0, y: 0.0, z: 0.0 },
            aether_vec3_t { x: 0.0, y: 0.0, z: 0.0 },
            aether_vec3_t { x: 1.0, y: 1.0, z: 1.0 },
        );
        assert!(!t.is_null());

        let mat = aether_material_new(aether_color_t { r: 255, g: 255, b: 255, a: 255 });
        assert!(!mat.is_null());

        // Index 0 is out of bounds for empty scene
        assert_eq!(
            aether_scene_set_object_transform(scene, 0, t),
            aether_error_t::AETHER_INVALID_ARG
        );
        assert_eq!(
            aether_scene_set_object_material(scene, 0, mat),
            aether_error_t::AETHER_INVALID_ARG
        );

        aether_transform_destroy(t);
        aether_material_destroy(mat);
        aether_scene_destroy(scene);
    }
}