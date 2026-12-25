//! C ABI layer for the Aether SDK.
//!
//! Exposes the idiomatic Rust API through a stable, language-agnostic C ABI
//! so Aether can be consumed as a drag-and-drop shared library (`aether.dll`,
//! `aether.so`, `aether.dylib`) from C, C++, Python, or any language with C
//! FFI support.
//!
//! Design rules:
//! - All exported functions are `extern "C"`.
//! - Owned objects are opaque handles (`#[repr(C)]` structs with a
//!   `_ptr: *mut c_void` field pointing to a heap-allocated `Box<T>`).
//!   Every `*_new`/`*_create` returns a handle the caller must free with
//!   the matching `*_destroy`.
//! - POD math/color types are passed by value as `#[repr(C)]` structs.
//! - Fallible operations return `aether_error_t`; constructors return NULL
//!   on failure.
//! - Arrays are passed as `ptr + len` (caller retains ownership of input
//!   arrays; the FFI copies into Rust-owned storage).
//! - Strings are `const char*` paths read via `CStr`; returned C strings
//!   remain valid for the lifetime of the owning handle and must not be
//!   freed by the caller.
//! - No `Result`, `String`, `Vec`, or Rust lifetimes cross the FFI boundary.

use crate::color::{Color, PixelFormat};
use crate::depth::DepthBuffer;
use crate::framebuffer::OwnedFramebuffer;
use crate::math::{Mat4, Vec2, Vec3};
use crate::mesh::{Camera, IndexBuffer, Material as MeshMaterial, Mesh, MeshVertex, Scene,
                  SceneObject, Transform};
use crate::output::ppm;
use crate::shading::DirectionalLight;
use crate::texture::Texture;
#[cfg(feature = "gpu")]
use crate::gpu::{GpuContext, GpuRenderer};
use std::ffi::CStr;
use std::os::raw::{c_char, c_float, c_int, c_uint, c_void};
use std::ptr;

// ┌──────────────────────────────────────────────────────────────────────┐
// │ POD types (passed by value)                                          │
// └──────────────────────────────────────────────────────────────────────┘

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

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Error codes                                                          │
// └──────────────────────────────────────────────────────────────────────┘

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
// │ Each contains `_ptr: *mut c_void` pointing to a Box<T> on the heap.  │
// └──────────────────────────────────────────────────────────────────────┘

macro_rules! handle_type {
    ($name:ident, $inner:ty) => {
        #[repr(C)]
        #[derive(Debug)]
        pub struct $name {
            _ptr: *mut c_void, // points to a Box<$inner>
        }

        impl $name {
            /// Wraps an owned value into a handle pointer.
            fn wrap(inner: $inner) -> *mut $name {
                let ptr = Box::into_raw(Box::new(inner)) as *mut c_void;
                Box::into_raw(Box::new(Self { _ptr: ptr }))
            }

            /// Consumes the handle and returns the inner Box.
            unsafe fn unwrap(handle: *mut $name) -> Option<Box<$inner>> {
                if handle.is_null() {
                    return None;
                }
                let h = Box::from_raw(handle);
                let inner = Box::from_raw(h._ptr as *mut $inner);
                drop(h);
                Some(inner)
            }

            /// Borrows the inner value mutably without consuming the handle.
            #[allow(dead_code)]
            unsafe fn with_inner_mut<F, R>(handle: *mut $name, f: F) -> Option<R>
            where
                F: FnOnce(&mut $inner) -> R,
            {
                if handle.is_null() {
                    return None;
                }
                let h = &mut *(handle as *mut $name);
                let inner = &mut *(h._ptr as *mut $inner);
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
handle_type!(aether_renderer_t, crate::renderer::Renderer);

// GPU handle structs are always defined (ABI-stable), but methods only exist
// with the `gpu` feature. The struct is just a `_ptr: *mut c_void`.
#[cfg(feature = "gpu")]
handle_type!(aether_gpu_context_t, GpuContext);
#[cfg(feature = "gpu")]
handle_type!(aether_gpu_renderer_t, GpuRenderer);

#[cfg(not(feature = "gpu"))]
#[repr(C)]
#[derive(Debug)]
pub struct aether_gpu_context_t {
    _ptr: *mut c_void,
}

#[cfg(not(feature = "gpu"))]
#[repr(C)]
#[derive(Debug)]
pub struct aether_gpu_renderer_t {
    _ptr: *mut c_void,
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Conversion helpers (internal)                                        │
// └──────────────────────────────────────────────────────────────────────┘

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
// └──────────────────────────────────────────────────────────────────────┘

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
    let c = Color::from_f32(r, g, b, a);
    color_to_aether(c)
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
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_fb_new(w: c_uint, h: c_uint, format: c_uint) -> *mut aether_framebuffer_t {
    let fmt = match pixel_format_from_aether(format) {
        Some(f) => f,
        None => return ptr::null_mut(),
    };
    match OwnedFramebuffer::new(w as usize, h as usize, fmt) {
        Ok(fb) => aether_framebuffer_t::wrap(fb),
        Err(_) => ptr::null_mut(),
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
    unsafe {
        let Some(fb) = aether_framebuffer_t::with_inner_mut(fb, |fb| {
            fb.as_framebuffer_mut().clear(color_from_aether(color));
        }) else {
            return aether_error_t::AETHER_NULL_POINTER;
        };
        let _ = fb;
    }
    aether_error_t::AETHER_OK
}

#[no_mangle]
pub extern "C" fn aether_fb_set_pixel(fb: *mut aether_framebuffer_t, x: c_uint, y: c_uint, color: aether_color_t) -> aether_error_t {
    unsafe {
        let _ = aether_framebuffer_t::with_inner_mut(fb, |fb| {
            fb.as_framebuffer_mut().set_pixel(x as usize, y as usize, color_from_aether(color));
        });
    }
    aether_error_t::AETHER_OK
}

#[no_mangle]
pub extern "C" fn aether_fb_get_pixel(fb: *mut aether_framebuffer_t, x: c_uint, y: c_uint, out: *mut aether_color_t) -> aether_error_t {
    if out.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    unsafe {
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
    }
}

#[no_mangle]
pub extern "C" fn aether_fb_fill_rect(fb: *mut aether_framebuffer_t, x: c_uint, y: c_uint, w: c_uint, h: c_uint, color: aether_color_t) -> aether_error_t {
    unsafe {
        let _ = aether_framebuffer_t::with_inner_mut(fb, |fb| {
            fb.as_framebuffer_mut().fill_rect(x as usize, y as usize, w as usize, h as usize, color_from_aether(color));
        });
    }
    aether_error_t::AETHER_OK
}

#[no_mangle]
pub extern "C" fn aether_fb_width(fb: *mut aether_framebuffer_t) -> c_uint {
    unsafe {
        aether_framebuffer_t::with_inner_mut(fb, |fb| fb.width() as c_uint)
            .unwrap_or(0)
    }
}

#[no_mangle]
pub extern "C" fn aether_fb_height(fb: *mut aether_framebuffer_t) -> c_uint {
    unsafe {
        aether_framebuffer_t::with_inner_mut(fb, |fb| fb.height() as c_uint)
            .unwrap_or(0)
    }
}

#[no_mangle]
pub extern "C" fn aether_fb_save_ppm(fb: *mut aether_framebuffer_t, path: *const c_char) -> aether_error_t {
    if path.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    let path_str = match cstr_to_str(path) {
        Some(s) => s,
        None => return aether_error_t::AETHER_INVALID_ARG,
    };
    unsafe {
        let result = aether_framebuffer_t::with_inner_mut(fb, |fb| {
            ppm::save_ppm(&fb.as_framebuffer_mut(), path_str)
        });
        match result {
            Some(Ok(())) => aether_error_t::AETHER_OK,
            Some(Err(_)) => aether_error_t::AETHER_GPU_ERROR,
            None => aether_error_t::AETHER_NULL_POINTER,
        }
    }
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ DepthBuffer                                                          │
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_depth_new(w: c_uint, h: c_uint) -> *mut aether_depth_buffer_t {
    match DepthBuffer::new(w as usize, h as usize) {
        Ok(d) => aether_depth_buffer_t::wrap(d),
        Err(_) => ptr::null_mut(),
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
pub extern "C" fn aether_depth_clear(d: *mut aether_depth_buffer_t) {
    if d.is_null() {
        return;
    }
    unsafe {
        let _ = aether_depth_buffer_t::with_inner_mut(d, |d| d.clear());
    }
}

#[no_mangle]
pub extern "C" fn aether_depth_set_depth(d: *mut aether_depth_buffer_t, x: c_uint, y: c_uint, value: c_float) -> aether_error_t {
    unsafe {
        let result = aether_depth_buffer_t::with_inner_mut(d, |d| d.set_depth(x as usize, y as usize, value));
        match result {
            Some(true) => aether_error_t::AETHER_OK,
            Some(false) => aether_error_t::AETHER_INVALID_ARG,
            None => aether_error_t::AETHER_NULL_POINTER,
        }
    }
}

#[no_mangle]
pub extern "C" fn aether_depth_get_depth(d: *mut aether_depth_buffer_t, x: c_uint, y: c_uint, out: *mut c_float) -> aether_error_t {
    if out.is_null() {
        return aether_error_t::AETHER_NULL_POINTER;
    }
    unsafe {
        let result = aether_depth_buffer_t::with_inner_mut(d, |d| d.depth(x as usize, y as usize));
        match result {
            Some(Some(v)) => {
                *out = v;
                aether_error_t::AETHER_OK
            }
            Some(None) => aether_error_t::AETHER_INVALID_ARG,
            None => aether_error_t::AETHER_NULL_POINTER,
        }
    }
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
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_mesh_new(
    verts: *const aether_mesh_vertex_t,
    nverts: c_uint,
    indices: *const c_uint,
    nindices: c_uint,
) -> *mut aether_mesh_t {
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

    let vertices: Vec<MeshVertex> = v_slice
        .iter()
        .map(|v| MeshVertex {
            position: vec3_from_aether(v.position),
            normal: vec3_from_aether(v.normal),
            uv: Vec2::new(v.uv.x, v.uv.y),
            color: color_from_aether(v.color),
        })
        .collect();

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
    aether_mesh_t::wrap(Mesh::cube(size))
}

#[no_mangle]
pub extern "C" fn aether_mesh_plane(size: c_float) -> *mut aether_mesh_t {
    aether_mesh_t::wrap(Mesh::plane(size))
}

#[no_mangle]
pub extern "C" fn aether_mesh_triangle(
    ax: c_float, ay: c_float, az: c_float,
    bx: c_float, by: c_float, bz: c_float,
    cx: c_float, cy: c_float, cz: c_float,
) -> *mut aether_mesh_t {
    aether_mesh_t::wrap(Mesh::triangle(
        Vec3::new(ax, ay, az),
        Vec3::new(bx, by, bz),
        Vec3::new(cx, cy, cz),
    ))
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Transform                                                            │
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_transform_new(
    position: aether_vec3_t,
    rotation: aether_vec3_t,
    scale: aether_vec3_t,
) -> *mut aether_transform_t {
    aether_transform_t::wrap(Transform::new(
        vec3_from_aether(position),
        vec3_from_aether(rotation),
        vec3_from_aether(scale),
    ))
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
    aether_transform_t::wrap(Transform::translation(vec3_from_aether(position)))
}

#[no_mangle]
pub extern "C" fn aether_transform_rotation(rotation: aether_vec3_t) -> *mut aether_transform_t {
    aether_transform_t::wrap(Transform::rotation(vec3_from_aether(rotation)))
}

#[no_mangle]
pub extern "C" fn aether_transform_scaling(scale: aether_vec3_t) -> *mut aether_transform_t {
    aether_transform_t::wrap(Transform::scaling(vec3_from_aether(scale)))
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Material (mesh::Material)                                            │
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_material_new(albedo: aether_color_t) -> *mut aether_material_t {
    aether_material_t::wrap(MeshMaterial::new(color_from_aether(albedo)))
}

#[no_mangle]
pub extern "C" fn aether_material_with_specular(
    albedo: aether_color_t,
    specular: aether_color_t,
    shininess: c_float,
) -> *mut aether_material_t {
    aether_material_t::wrap(MeshMaterial::with_specular(
        color_from_aether(albedo),
        color_from_aether(specular),
        shininess,
    ))
}

#[no_mangle]
pub extern "C" fn aether_material_with_texture(
    albedo: aether_color_t,
    texture: *mut aether_texture_t,
) -> *mut aether_material_t {
    let texture = if texture.is_null() {
        None
    } else {
        unsafe { Some(*aether_texture_t::unwrap(texture).expect("valid texture handle")) }
    };
    aether_material_t::wrap(MeshMaterial::with_texture(
        color_from_aether(albedo),
        texture.expect("texture must be Some"),
    ))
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
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_texture_solid(
    w: c_uint,
    h: c_uint,
    color: aether_color_t,
) -> *mut aether_texture_t {
    match Texture::solid(w as usize, h as usize, color_from_aether(color)) {
        Some(t) => aether_texture_t::wrap(t),
        None => ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "C" fn aether_texture_gradient(
    w: c_uint,
    h: c_uint,
    a: aether_color_t,
    b: aether_color_t,
) -> *mut aether_texture_t {
    match Texture::gradient(w as usize, h as usize, color_from_aether(a), color_from_aether(b)) {
        Some(t) => aether_texture_t::wrap(t),
        None => ptr::null_mut(),
    }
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
    unsafe {
        let _ = aether_texture_t::with_inner_mut(tex, |tex| tex.set_bilinear(on != 0));
    }
    aether_error_t::AETHER_OK
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ DirectionalLight                                                     │
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_dir_light_new(
    direction: aether_vec3_t,
    ambient: aether_color_t,
    diffuse: aether_color_t,
    specular: aether_color_t,
) -> *mut aether_directional_light_t {
    aether_directional_light_t::wrap(DirectionalLight::new(
        vec3_from_aether(direction),
        color_from_aether(ambient),
        color_from_aether(diffuse),
        color_from_aether(specular),
    ))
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
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_camera_new(
    eye: aether_vec3_t,
    target: aether_vec3_t,
    up: aether_vec3_t,
    fovy_radians: c_float,
    near: c_float,
    far: c_float,
) -> *mut aether_camera_t {
    aether_camera_t::wrap(Camera::new(
        vec3_from_aether(eye),
        vec3_from_aether(target),
        vec3_from_aether(up),
        fovy_radians,
        near,
        far,
    ))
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
    aether_camera_t::wrap(Camera::default_front())
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ SceneObject                                                          │
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_obj_new(
    mesh: *mut aether_mesh_t,
    transform: *mut aether_transform_t,
    material: *mut aether_material_t,
) -> *mut aether_scene_object_t {
    let mesh = if mesh.is_null() {
        Mesh::cube(1.0)
    } else {
        unsafe { *aether_mesh_t::unwrap(mesh).expect("valid mesh handle") }
    };
    let transform = if transform.is_null() {
        Transform::translation(Vec3::ZERO)
    } else {
        unsafe { *aether_transform_t::unwrap(transform).expect("valid transform handle") }
    };
    let material = if material.is_null() {
        MeshMaterial::new(Color::WHITE)
    } else {
        unsafe { *aether_material_t::unwrap(material).expect("valid material handle") }
    };
    aether_scene_object_t::wrap(SceneObject::new(mesh, transform, material))
}

#[no_mangle]
pub extern "C" fn aether_obj_destroy(obj: *mut aether_scene_object_t) {
    if obj.is_null() {
        return;
    }
    unsafe {
        let _ = aether_scene_object_t::unwrap(obj);
    }
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ Scene                                                                │
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_scene_new() -> *mut aether_scene_t {
    aether_scene_t::wrap(Scene::new())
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

#[no_mangle]
pub extern "C" fn aether_scene_add(scene: *mut aether_scene_t, object: *mut aether_scene_object_t) -> aether_error_t {
    unsafe {
        let result = aether_scene_t::with_inner_mut(scene, |scene| {
            let obj = aether_scene_object_t::unwrap(object);
            match obj {
                Some(obj) => {
                    scene.add(*obj);
                    aether_error_t::AETHER_OK
                }
                None => aether_error_t::AETHER_NULL_POINTER,
            }
        });
        match result {
            Some(e) => e,
            None => aether_error_t::AETHER_NULL_POINTER,
        }
    }
}

#[no_mangle]
pub extern "C" fn aether_scene_clear(scene: *mut aether_scene_t) -> aether_error_t {
    unsafe {
        let result = aether_scene_t::with_inner_mut(scene, |scene| {
            scene.clear();
            aether_error_t::AETHER_OK
        });
        result.unwrap_or(aether_error_t::AETHER_NULL_POINTER)
    }
}

#[no_mangle]
pub extern "C" fn aether_scene_len(scene: *mut aether_scene_t) -> c_uint {
    unsafe {
        aether_scene_t::with_inner_mut(scene, |s| s.len() as c_uint)
            .unwrap_or(0)
    }
}

// ┌──────────────────────────────────────────────────────────────────────┐
// │ CPU Renderer (renderer::Renderer)                                    │
// └──────────────────────────────────────────────────────────────────────┘

#[no_mangle]
pub extern "C" fn aether_renderer_new() -> *mut aether_renderer_t {
    aether_renderer_t::wrap(crate::renderer::Renderer::default_camera())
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

// ┌──────────────────────────────────────────────────────────────────────┐
// │ GPU renderer (feature `gpu`)                                         │
// └──────────────────────────────────────────────────────────────────────┘

/// Creates a GPU context (requires `gpu` feature).
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_ctx_new() -> *mut aether_gpu_context_t {
    match pollster::block_on(GpuContext::new()) {
        Ok(ctx) => aether_gpu_context_t::wrap(ctx),
        Err(_) => ptr::null_mut(),
    }
}

/// Destroys a GPU context.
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

/// Returns the GPU adapter name as a heap-allocated C string.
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
    catch_panic(|| unsafe {
        if ctx.is_null() {
            return None;
        }
        let h = &mut *(ctx as *mut aether_gpu_context_t);
        let inner = &mut *(h._ptr as *mut GpuContext);
        let name = inner.adapter_name();
        let c_string = std::ffi::CString::new(name).ok()?;
        let ptr = c_string.into_raw();
        Some(ptr as *const c_char)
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

/// Creates a GPU renderer.
#[cfg(feature = "gpu")]
#[no_mangle]
pub extern "C" fn aether_gpu_renderer_new(ctx: *mut aether_gpu_context_t, w: c_uint, h: c_uint, shadow_res: c_uint) -> *mut aether_gpu_renderer_t {
    unsafe {
        let result = aether_gpu_context_t::with_inner_mut(ctx, |ctx| {
            GpuRenderer::new(ctx, w, h, shadow_res)
        });
        match result {
            Some(Ok(r)) => aether_gpu_renderer_t::wrap(r),
            Some(Err(_)) => ptr::null_mut(),
            None => ptr::null_mut(),
        }
    }
}

/// Destroys a GPU renderer.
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

/// Renders a scene with the GPU renderer and returns an OwnedFramebuffer handle.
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
    unsafe {
        let result = aether_gpu_renderer_t::with_inner_mut(r, |r| {
            let scene_opt = aether_scene_t::with_inner_mut(scene, |s| Some(s.clone()));
            let camera_opt = aether_camera_t::with_inner_mut(camera, |c| Some(c.clone()));
            let light_opt = aether_directional_light_t::with_inner_mut(light, |l| Some(l.clone()));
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
            Some(Some(fb)) => aether_framebuffer_t::wrap(fb),
            _ => ptr::null_mut(),
        }
    }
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
