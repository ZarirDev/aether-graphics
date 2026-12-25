//! Phase 8: Meshes and scene management.
//!
//! Moves from manual per-triangle submission to structured 3D objects:
//!
//! - [`MeshVertex`] — per-vertex attributes (object-space position, normal, UV,
//!   color) for indexed meshes.
//! - [`IndexBuffer`] — the index list (`u32`) that ties vertices into triangles.
//! - [`Mesh`] — vertices + indices, with convenience constructors for a cube, a
//!   ground plane, and flat triangle lists.
//! - [`Transform`] — per-object translation / Euler rotation / scale, composed
//!   into a model matrix.
//! - [`Material`] — albedo tint, optional texture, and Phong specular params.
//! - [`Scene`] / [`SceneObject`] — a container of transformed, materialized
//!   objects rendered in one pass with depth testing and backface culling.
//! - [`Camera`] — a perspective camera for scene rendering (same layout as the
//!   stable `renderer::Camera`).
//!
//! The mesh *data* types are `alloc`-gated (they own `Vec`/`Texture`). Rendering
//! (`Transform::matrix`, `Camera::view_projection`, `Scene::draw`) needs `std`
//! because it builds the trig-based view/projection matrices; the per-triangle
//! submission itself lives in the alloc-gated `rasterizer`.
//!
//! Rendering resolves every object through the textured path (Phase 7), using a
//! 1x1 white fallback texture for solid materials, so all objects share the
//! same perspective-correct interpolation, near-plane clipping, and backface
//! culling behavior.

use alloc::vec;
use alloc::vec::Vec;
use crate::color::Color;
#[cfg(feature = "std")]
use crate::math::Mat4;
use crate::math::{Vec2, Vec3};
use crate::texture::Texture;

/// Per-vertex attributes for an indexed mesh, in **object/local space**.
///
/// Positions are transformed by each [`SceneObject`]'s [`Transform`] before the
/// view-projection matrix is applied. Normals are authored per vertex (flat
/// shading uses a face normal on every vertex of a triangle). UVs are in texture
/// space and are interpolated perspective-correctly by the rasterizer.
#[derive(Debug, Clone, Copy)]
pub struct MeshVertex {
    /// Object-space position.
    pub position: Vec3,
    /// Object-space normal (used as a shading attribute; not consumed by the
    /// rasterizer today, but part of the structured vertex layout).
    pub normal: Vec3,
    /// Texture coordinates in `[0, 1]` (wrapping handled by `Texture::sample`).
    pub uv: Vec2,
    /// Vertex albedo, multiplied by the material albedo (and texture, if any).
    pub color: Color,
}

impl MeshVertex {
    /// Builds a vertex with all four attributes.
    pub const fn new(position: Vec3, normal: Vec3, uv: Vec2, color: Color) -> Self {
        Self {
            position,
            normal,
            uv,
            color,
        }
    }

    /// Builds a vertex with a +Z normal, zero UV, and the given color.
    pub const fn plain(position: Vec3, color: Color) -> Self {
        Self {
            position,
            normal: Vec3::new(0.0, 0.0, 1.0),
            uv: Vec2::ZERO,
            color,
        }
    }
}

/// An indexed triangle list (`u32` indices into [`Mesh::vertices`]).
///
/// Indices are expected to be multiples of three (one triangle per three
/// indices); trailing indices are ignored when drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexBuffer {
    indices: Vec<u32>,
}

impl Default for IndexBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl IndexBuffer {
    /// An empty index buffer.
    pub fn new() -> Self {
        Self { indices: Vec::new() }
    }

    /// An empty index buffer with pre-reserved capacity.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            indices: Vec::with_capacity(capacity),
        }
    }

    /// Creates an index buffer from an owned `Vec<u32>`.
    pub fn from_vec(indices: Vec<u32>) -> Self {
        Self { indices }
    }

    /// Creates an index buffer by copying `indices`.
    pub fn from_slice(indices: &[u32]) -> Self {
        Self {
            indices: indices.to_vec(),
        }
    }

    /// Appends a single index.
    pub fn push(&mut self, index: u32) {
        self.indices.push(index);
    }

    /// Appends all indices in `indices`.
    pub fn extend_from_slice(&mut self, indices: &[u32]) {
        self.indices.extend_from_slice(indices);
    }

    /// Clears the buffer (keeping capacity).
    pub fn clear(&mut self) {
        self.indices.clear();
    }

    /// The underlying indices.
    pub fn as_slice(&self) -> &[u32] {
        &self.indices
    }

    /// Number of indices (not triangles).
    pub fn len(&self) -> usize {
        self.indices.len()
    }

    /// Whether the buffer contains no indices.
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Number of whole triangles (`len / 3`).
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// A structured 3D mesh: vertices plus an index buffer.
///
/// A mesh is geometry only; [`SceneObject`] attaches a [`Transform`] and
/// [`Material`]. Use [`Mesh::cube`], [`Mesh::plane`], or
/// [`Mesh::from_triangles`] for common shapes, or [`Mesh::new`] with your own
/// vertices/indices.
#[derive(Debug, Clone)]
pub struct Mesh {
    vertices: Vec<MeshVertex>,
    indices: IndexBuffer,
}

impl Mesh {
    /// Creates a mesh from an owned vertex list and index buffer.
    pub fn new(vertices: Vec<MeshVertex>, indices: IndexBuffer) -> Self {
        Self { vertices, indices }
    }

    /// Alias for [`Mesh::new`] with a more descriptive name.
    pub fn from_triangle_lists(vertices: Vec<MeshVertex>, indices: IndexBuffer) -> Self {
        Self::new(vertices, indices)
    }

    /// The vertex attributes.
    pub fn vertices(&self) -> &[MeshVertex] {
        &self.vertices
    }

    /// The index buffer.
    pub fn indices(&self) -> &IndexBuffer {
        &self.indices
    }

    /// Number of vertices.
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Number of indices.
    pub fn index_count(&self) -> usize {
        self.indices.len()
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.indices.triangle_count()
    }

    /// Axis-aligned bounds as `(min, max)` in object space, or `None` if the
    /// mesh has no vertices.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let first = *self.vertices.first()?;
        let mut min = first.position;
        let mut max = first.position;
        for v in &self.vertices[1..] {
            min.x = min.x.min(v.position.x);
            min.y = min.y.min(v.position.y);
            min.z = min.z.min(v.position.z);
            max.x = max.x.max(v.position.x);
            max.y = max.y.max(v.position.y);
            max.z = max.z.max(v.position.z);
        }
        Some((min, max))
    }

    /// Builds a mesh from an unordered list of triangles, duplicating vertices
    /// per triangle and computing a flat face normal per triangle. UVs are zero
    /// and colors are white (apply a [`Material`] for albedo/texture).
    pub fn from_triangles(triangles: &[(Vec3, Vec3, Vec3)]) -> Self {
        let mut vertices: Vec<MeshVertex> = Vec::with_capacity(triangles.len() * 3);
        let mut indices: Vec<u32> = Vec::with_capacity(triangles.len() * 3);
        for (ti, (a, b, c)) in triangles.iter().enumerate() {
            let normal = face_normal(*a, *b, *c);
            let base = (ti * 3) as u32;
            vertices.push(MeshVertex::new(*a, normal, Vec2::ZERO, Color::WHITE));
            vertices.push(MeshVertex::new(*b, normal, Vec2::ZERO, Color::WHITE));
            vertices.push(MeshVertex::new(*c, normal, Vec2::ZERO, Color::WHITE));
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
        Self::new(vertices, IndexBuffer::from_vec(indices))
    }

    /// A single triangle with a flat normal, zero UVs, and white color.
    pub fn triangle(a: Vec3, b: Vec3, c: Vec3) -> Self {
        Self::from_triangles(&[(a, b, c)])
    }

    /// A cube centered at the origin with the given edge length, with per-face
    /// UVs (each face maps its full `[0, 1]` square) and outward CCW winding.
    ///
    /// The cube has 24 vertices (4 per face, so UVs/normals can differ per face)
    /// and 12 triangles.
    pub fn cube(size: f32) -> Self {
        let h = size * 0.5;
        // Each face: 4 corners in outward-facing CCW order (as seen from outside)
        // plus the face normal. UVs run (0,1) -> (1,1) -> (1,0) -> (0,0).
        let faces: [([Vec3; 4], Vec3); 6] = [
            // +Z
            (
                [
                    Vec3::new(-h, -h, h),
                    Vec3::new(h, -h, h),
                    Vec3::new(h, h, h),
                    Vec3::new(-h, h, h),
                ],
                Vec3::new(0.0, 0.0, 1.0),
            ),
            // -Z
            (
                [
                    Vec3::new(-h, -h, -h),
                    Vec3::new(-h, h, -h),
                    Vec3::new(h, h, -h),
                    Vec3::new(h, -h, -h),
                ],
                Vec3::new(0.0, 0.0, -1.0),
            ),
            // +X
            (
                [
                    Vec3::new(h, -h, -h),
                    Vec3::new(h, h, -h),
                    Vec3::new(h, h, h),
                    Vec3::new(h, -h, h),
                ],
                Vec3::new(1.0, 0.0, 0.0),
            ),
            // -X
            (
                [
                    Vec3::new(-h, -h, h),
                    Vec3::new(-h, h, h),
                    Vec3::new(-h, h, -h),
                    Vec3::new(-h, -h, -h),
                ],
                Vec3::new(-1.0, 0.0, 0.0),
            ),
            // +Y
            (
                [
                    Vec3::new(-h, h, -h),
                    Vec3::new(-h, h, h),
                    Vec3::new(h, h, h),
                    Vec3::new(h, h, -h),
                ],
                Vec3::new(0.0, 1.0, 0.0),
            ),
            // -Y
            (
                [
                    Vec3::new(h, -h, h),
                    Vec3::new(-h, -h, h),
                    Vec3::new(-h, -h, -h),
                    Vec3::new(h, -h, -h),
                ],
                Vec3::new(0.0, -1.0, 0.0),
            ),
        ];

        let mut vertices: Vec<MeshVertex> = Vec::with_capacity(24);
        let mut indices: Vec<u32> = Vec::with_capacity(36);
        let uvs = [Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.0)];

        for (face, (corners, normal)) in faces.iter().enumerate() {
            let base = (face * 4) as u32;
            for (i, corner) in corners.iter().enumerate() {
                vertices.push(MeshVertex::new(*corner, *normal, uvs[i], Color::WHITE));
            }
            // Two triangles per quad, outward CCW.
            indices.extend_from_slice(&[base, base + 1, base + 2]);
            indices.extend_from_slice(&[base, base + 2, base + 3]);
        }

        Self::new(vertices, IndexBuffer::from_vec(indices))
    }

    /// A single quad lying in the XZ plane at `y = 0`, centered at the origin,
    /// facing +Y, with the given edge length and a full-texture UV square.
    pub fn plane(size: f32) -> Self {
        let h = size * 0.5;
        let corners = [
            Vec3::new(-h, 0.0, -h),
            Vec3::new(-h, 0.0, h),
            Vec3::new(h, 0.0, h),
            Vec3::new(h, 0.0, -h),
        ];
        let uvs = [Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.0)];
        let vertices: Vec<MeshVertex> = corners
            .iter()
            .zip(uvs.iter())
            .map(|(&position, &uv)| MeshVertex::new(position, Vec3::new(0.0, 1.0, 0.0), uv, Color::WHITE))
            .collect();
        let indices = IndexBuffer::from_vec(vec![0, 1, 2, 0, 2, 3]);
        Self::new(vertices, indices)
    }
}

/// Per-object transform: translation, Euler rotation (radians, XYZ order), and
/// non-uniform scale. Composed as `translation * rotation * scale` (local →
/// world).
#[derive(Debug, Clone, Copy)]
pub struct Transform {
    /// World-space position.
    pub position: Vec3,
    /// Euler rotation in radians (X, then Y, then Z).
    pub rotation: Vec3,
    /// Non-uniform scale (defaults to 1 on the constructors).
    pub scale: Vec3,
}

impl Transform {
    /// Builds a transform from its three components.
    pub const fn new(position: Vec3, rotation: Vec3, scale: Vec3) -> Self {
        Self {
            position,
            rotation,
            scale,
        }
    }

    /// A translation-only transform (no rotation, unit scale).
    pub const fn translation(position: Vec3) -> Self {
        Self::new(position, Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0))
    }

    /// A rotation-only transform (at the origin, unit scale).
    pub const fn rotation(rotation: Vec3) -> Self {
        Self::new(Vec3::ZERO, rotation, Vec3::new(1.0, 1.0, 1.0))
    }

    /// A scale-only transform (at the origin, no rotation).
    pub const fn scaling(scale: Vec3) -> Self {
        Self::new(Vec3::ZERO, Vec3::ZERO, scale)
    }

    /// Composes the model matrix (`translation * rotation * scale`).
    ///
    /// Requires `std` because the Euler rotations use `sin`/`cos`.
    #[cfg(feature = "std")]
    pub fn matrix(self) -> Mat4 {
        Mat4::translation(self.position)
            * Mat4::rotation_x(self.rotation.x)
            * Mat4::rotation_y(self.rotation.y)
            * Mat4::rotation_z(self.rotation.z)
            * Mat4::scale(self.scale)
    }
}

/// A texture-aware material for [`SceneObject`]s.
///
/// `albedo` tints the mesh vertex color multiplicatively (use `Color::WHITE`
/// for no tint). `texture`, when present, is multiplied in as the albedo and
/// sampled with the interpolated UVs; when `None`, a 1x1 white fallback texture
/// is used so the object still goes through the textured (perspective-correct,
/// culled) path. `specular`/`shininess` are available for future shading and
/// mirror the `shading::Material` parameters.
#[derive(Debug, Clone)]
pub struct Material {
    /// Albedo tint (multiplicative with the vertex color).
    pub albedo: Color,
    /// Optional albedo texture. `None` means "solid" (white fallback).
    pub texture: Option<Texture>,
    /// Specular highlight tint.
    pub specular: Color,
    /// Phong/Blinn-Phong shininess exponent.
    pub shininess: f32,
}

impl Material {
    /// A solid material with the given albedo, no specular, shininess 1.
    pub fn new(albedo: Color) -> Self {
        Self {
            albedo,
            texture: None,
            specular: Color::BLACK,
            shininess: 1.0,
        }
    }

    /// A solid material with specular parameters.
    pub fn with_specular(albedo: Color, specular: Color, shininess: f32) -> Self {
        Self {
            albedo,
            texture: None,
            specular,
            shininess,
        }
    }

    /// A textured material with the given albedo tint and texture.
    pub fn with_texture(albedo: Color, texture: Texture) -> Self {
        Self {
            albedo,
            texture: Some(texture),
            specular: Color::BLACK,
            shininess: 1.0,
        }
    }

    /// A textured material with full parameters.
    pub fn with_texture_and_specular(
        albedo: Color,
        texture: Texture,
        specular: Color,
        shininess: f32,
    ) -> Self {
        Self {
            albedo,
            texture: Some(texture),
            specular,
            shininess,
        }
    }

    /// Whether this material has an albedo texture.
    pub fn has_texture(&self) -> bool {
        self.texture.is_some()
    }
}

/// A single object in a [`Scene`]: a mesh, its world transform, and its material.
#[derive(Debug, Clone)]
pub struct SceneObject {
    /// Geometry (object space).
    pub mesh: Mesh,
    /// Position/rotation/scale to world space.
    pub transform: Transform,
    /// Albedo/texture/specular parameters.
    pub material: Material,
}

impl SceneObject {
    /// Creates an object from a mesh, transform, and material.
    pub fn new(mesh: Mesh, transform: Transform, material: Material) -> Self {
        Self {
            mesh,
            transform,
            material,
        }
    }

    /// The mesh geometry.
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }

    /// The object transform.
    pub fn transform(&self) -> &Transform {
        &self.transform
    }

    /// The material.
    pub fn material(&self) -> &Material {
        &self.material
    }
}

/// A perspective camera for scene rendering.
///
/// Mirrors the stable `renderer::Camera` layout. Build the view-projection with
/// [`Camera::view_projection`] (std-gated, uses trig).
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    /// Eye position in world space.
    pub eye: Vec3,
    /// Point the camera looks at.
    pub target: Vec3,
    /// World-up hint.
    pub up: Vec3,
    /// Vertical field of view in radians.
    pub fovy_radians: f32,
    /// Near plane distance.
    pub near: f32,
    /// Far plane distance.
    pub far: f32,
}

impl Camera {
    /// Creates a camera from its parameters.
    pub const fn new(
        eye: Vec3,
        target: Vec3,
        up: Vec3,
        fovy_radians: f32,
        near: f32,
        far: f32,
    ) -> Self {
        Self {
            eye,
            target,
            up,
            fovy_radians,
            near,
            far,
        }
    }

    /// A default camera looking at the origin from +Z.
    pub fn default_front() -> Self {
        Self::new(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::ZERO,
            Vec3::Y,
            60.0_f32.to_radians(),
            0.1,
            100.0,
        )
    }

    /// Builds the combined view-projection matrix for an aspect ratio.
    ///
    /// Requires `std` (look-at/perspective use trig).
    #[cfg(feature = "std")]
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let view = Mat4::look_at(self.eye, self.target, self.up);
        let proj = Mat4::perspective(self.fovy_radians, aspect, self.near, self.far);
        proj * view
    }
}

/// A collection of [`SceneObject`]s rendered in one pass.
///
/// `Scene::draw` clears nothing — the host clears the framebuffer/depth first —
/// and returns the number of triangles submitted (before culling/clipping).
#[derive(Debug, Clone)]
pub struct Scene {
    objects: Vec<SceneObject>,
    /// 1x1 white fallback so solid materials use the same textured path as
    /// textured ones (and get backface culling). Read by `Scene::draw`
    /// (std-gated); the allow keeps alloc-only builds warning-free.
    #[allow(dead_code)]
    default_texture: Texture,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    /// An empty scene with a 1x1 white fallback texture.
    pub fn new() -> Self {
        Self {
            objects: Vec::new(),
            default_texture: Texture::solid(1, 1, Color::WHITE).expect("1x1 white texture"),
        }
    }

    /// Appends an object and returns a mutable reference to it.
    pub fn add(&mut self, object: SceneObject) -> &mut SceneObject {
        self.objects.push(object);
        self.objects.last_mut().expect("scene just pushed an object")
    }

    /// Convenience: appends an object built from a mesh, transform, and
    /// material, returning a mutable reference to it.
    pub fn object(
        &mut self,
        mesh: Mesh,
        transform: Transform,
        material: Material,
    ) -> &mut SceneObject {
        self.add(SceneObject::new(mesh, transform, material))
    }

    /// The scene objects, in draw order.
    pub fn objects(&self) -> &[SceneObject] {
        &self.objects
    }

    /// Number of objects.
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    /// Returns a mutable reference to the object at `index`, or `None` if out
    /// of bounds. Allows modifying an object's transform or material after it
    /// has been added to the scene (note: `scene_add` clones the object, so
    /// modifying the original handle does not affect the scene's copy).
    pub fn object_mut(&mut self, index: usize) -> Option<&mut SceneObject> {
        self.objects.get_mut(index)
    }

    /// Whether the scene has no objects.
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Removes all objects (keeps the fallback texture).
    pub fn clear(&mut self) {
        self.objects.clear();
    }

    /// Renders every object into `fb` with depth testing against `depth`,
    /// using `camera` for view-projection. Returns the number of triangles
    /// submitted (before backface culling/near-plane clipping).
    ///
    /// Requires `std` (camera matrices).
    #[cfg(feature = "std")]
    pub fn draw(
        &self,
        fb: &mut crate::framebuffer::Framebuffer<'_>,
        depth: &mut crate::depth::DepthBuffer,
        camera: &Camera,
    ) -> usize {
        let aspect = fb.width() as f32 / fb.height() as f32;
        let view_proj = camera.view_projection(aspect);
        let mut submitted = 0;
        for object in &self.objects {
            let mvp = view_proj * object.transform.matrix();
            submitted += draw_mesh(
                fb,
                depth,
                &object.mesh,
                mvp,
                &object.material,
                &self.default_texture,
            );
        }
        submitted
    }

    /// Renders every object with per-fragment Blinn-Phong material shading
    /// and shadow mapping (2-pass: light-space depth pass, then camera pass
    /// with 3×3 PCF shadow lookup).
    ///
    /// Returns the number of triangles submitted in the camera pass.
    #[cfg(feature = "std")]
    pub fn draw_lit_with_shadows(
        &self,
        fb: &mut crate::framebuffer::Framebuffer<'_>,
        depth: &mut crate::depth::DepthBuffer,
        camera: &Camera,
        light: &crate::shading::DirectionalLight,
        shadow_map: &mut crate::shadow::ShadowMap,
    ) -> usize {
        // Pass 1: render scene depth from the light's perspective.
        shadow_map.clear();
        let light_vp = shadow_map.light_vp();
        for object in &self.objects {
            let light_mvp = light_vp * object.transform.matrix();
            let vertices = object.mesh.vertices();
            let indices = object.mesh.indices().as_slice();
            for tri in indices.chunks(3) {
                if tri.len() < 3 {
                    break;
                }
                let a = light_mvp * crate::math::Vec4::from_point(vertices[tri[0] as usize].position);
                let b = light_mvp * crate::math::Vec4::from_point(vertices[tri[1] as usize].position);
                let c = light_mvp * crate::math::Vec4::from_point(vertices[tri[2] as usize].position);
                shadow_map.rasterize_depth_triangle(a, b, c);
            }
        }

        // Pass 2: render scene from the camera with Blinn-Phong shading + PCF shadows.
        let aspect = fb.width() as f32 / fb.height() as f32;
        let view_proj = camera.view_projection(aspect);
        let mut submitted = 0;
        for object in &self.objects {
            let model = object.transform.matrix();
            let mvp = view_proj * model;
            submitted += draw_mesh_lit(
                fb,
                depth,
                &object.mesh,
                model,
                mvp,
                &object.material,
                &self.default_texture,
                light,
                camera.eye,
                Some(shadow_map),
            );
        }
        submitted
    }
}

/// Computes the world-space normal transformed by the cofactor (inverse-transpose)
/// of the upper-left 3×3 block of `model`, so non-uniform scaling preserves
/// perpendicular normals.
#[cfg(feature = "std")]
fn transform_normal(model: Mat4, n: Vec3) -> Vec3 {
    let c = model.cols;
    let a00 = c[0][0];
    let a01 = c[1][0];
    let a02 = c[2][0];
    let a10 = c[0][1];
    let a11 = c[1][1];
    let a12 = c[2][1];
    let a20 = c[0][2];
    let a21 = c[1][2];
    let a22 = c[2][2];

    // Cofactor matrix = det(M) * (M^-1)^T; sign cancels on normalize if det > 0.
    let c00 = a11 * a22 - a12 * a21;
    let c01 = -(a10 * a22 - a12 * a20);
    let c02 = a10 * a21 - a11 * a20;
    let c10 = -(a01 * a22 - a02 * a21);
    let c11 = a00 * a22 - a02 * a20;
    let c12 = -(a00 * a21 - a01 * a20);
    let c20 = a01 * a12 - a02 * a11;
    let c21 = -(a00 * a12 - a02 * a10);
    let c22 = a00 * a11 - a01 * a10;

    let out = Vec3::new(
        c00 * n.x + c01 * n.y + c02 * n.z,
        c10 * n.x + c11 * n.y + c12 * n.z,
        c20 * n.x + c21 * n.y + c22 * n.z,
    );
    let len_sq = out.length_squared();
    if len_sq > 1e-12 {
        out * inv_sqrt(len_sq)
    } else {
        Vec3::ZERO
    }
}

/// Rasterizes one mesh with per-fragment Blinn-Phong shading and optional shadow map.
#[cfg(feature = "std")]
#[allow(clippy::too_many_arguments)]
fn draw_mesh_lit(
    fb: &mut crate::framebuffer::Framebuffer<'_>,
    depth: &mut crate::depth::DepthBuffer,
    mesh: &Mesh,
    model: Mat4,
    mvp: Mat4,
    material: &Material,
    fallback: &Texture,
    light: &crate::shading::DirectionalLight,
    camera_eye: Vec3,
    shadow_map: Option<&crate::shadow::ShadowMap>,
) -> usize {
    use crate::rasterizer::{LitVertex, Rasterizer};

    let texture = material.texture.as_ref().unwrap_or(fallback);
    let vertices = mesh.vertices();
    let indices = mesh.indices().as_slice();
    let mut rasterizer = Rasterizer::new(depth);
    let mut submitted = 0;

    let make_vert = |v: MeshVertex| LitVertex {
        position: mvp * crate::math::Vec4::from_point(v.position),
        world_pos: model.transform_point(v.position),
        world_normal: transform_normal(model, v.normal),
        color: modulate(v.color, material.albedo),
        uv: v.uv,
    };

    for tri in indices.chunks(3) {
        if tri.len() < 3 {
            break;
        }
        let a = make_vert(vertices[tri[0] as usize]);
        let b = make_vert(vertices[tri[1] as usize]);
        let c = make_vert(vertices[tri[2] as usize]);
        rasterizer.draw_triangle_lit(
            fb,
            &a,
            &b,
            &c,
            texture,
            material.specular,
            material.shininess,
            light,
            camera_eye,
            shadow_map,
            true,
        );
        submitted += 1;
    }
    submitted
}

/// Multiplies two colors per channel (integer multiply, clamped to 8-bit).
#[cfg(feature = "std")]
fn modulate(a: Color, b: Color) -> Color {
    let mul = |x: u8, y: u8| ((x as u32 * y as u32) / 255) as u8;
    Color::rgba(mul(a.r, b.r), mul(a.g, b.g), mul(a.b, b.b), a.a)
}

/// Rasterizes one mesh with the given world-projection matrix, using the
/// textured path (with the material texture or the white fallback) and
/// backface culling. Returns the number of triangles submitted.
#[cfg(feature = "std")]
fn draw_mesh(
    fb: &mut crate::framebuffer::Framebuffer<'_>,
    depth: &mut crate::depth::DepthBuffer,
    mesh: &Mesh,
    mvp: Mat4,
    material: &Material,
    fallback: &Texture,
) -> usize {
    use crate::rasterizer::{Rasterizer, Vertex};

    let texture = material.texture.as_ref().unwrap_or(fallback);
    let vertices = mesh.vertices();
    let indices = mesh.indices().as_slice();
    let mut rasterizer = Rasterizer::new(depth);
    let mut submitted = 0;

    for tri in indices.chunks(3) {
        if tri.len() < 3 {
            break;
        }
        let a = vertices.get(tri[0] as usize).copied().expect("mesh index in range");
        let b = vertices.get(tri[1] as usize).copied().expect("mesh index in range");
        let c = vertices.get(tri[2] as usize).copied().expect("mesh index in range");
        let project = |v: MeshVertex| Vertex {
            position: mvp * crate::math::Vec4::from_point(v.position),
            // Vertex color tinted by the material albedo; the textured path
            // then multiplies by the texture (or the white fallback).
            color: modulate(v.color, material.albedo),
            uv: v.uv,
        };
        rasterizer.draw_triangle_textured(fb, &project(a), &project(b), &project(c), texture, true);
        submitted += 1;
    }
    submitted
}

/// Normalizes a face normal (cross product) using a core-compatible
/// inverse-square root (`f32::sqrt` is `std`-only in this toolchain).
fn face_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let n = (b - a).cross(c - a);
    let len_sq = n.x * n.x + n.y * n.y + n.z * n.z;
    if len_sq > 0.0 {
        let inv = inv_sqrt(len_sq);
        Vec3::new(n.x * inv, n.y * inv, n.z * inv)
    } else {
        Vec3::ZERO
    }
}

/// Fast inverse square root via a bit-level initial estimate plus two Newton
/// iterations. Uses only core operations (`to_bits`/`from_bits`), so it works
/// in `no_std` + `alloc` builds. Accuracy is ~1e-7 after the iterations.
fn inv_sqrt(x: f32) -> f32 {
    let x = x.max(f32::MIN_POSITIVE);
    let mut y = f32::from_bits((0x5f37_59df - (x.to_bits() >> 1)) as u32);
    y = y * (1.5 - 0.5 * x * y * y);
    y = y * (1.5 - 0.5 * x * y * y);
    y
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "std")]
    use crate::color::PixelFormat;
    #[cfg(feature = "std")]
    use crate::framebuffer::OwnedFramebuffer;

    #[test]
    fn index_buffer_tracks_lengths_and_triangles() {
        let mut ib = IndexBuffer::new();
        assert!(ib.is_empty());
        assert_eq!(ib.len(), 0);
        ib.extend_from_slice(&[0, 1, 2, 3, 4, 5]);
        assert_eq!(ib.len(), 6);
        assert_eq!(ib.triangle_count(), 2);
        assert_eq!(ib.as_slice(), &[0, 1, 2, 3, 4, 5]);

        let from_slice = IndexBuffer::from_slice(&[0, 1, 2]);
        assert_eq!(from_slice.len(), 3);
        assert_eq!(from_slice.triangle_count(), 1);
        assert_eq!(IndexBuffer::from_vec(vec![9]).triangle_count(), 0);

        let mut cleared = IndexBuffer::from_slice(&[0, 1, 2]);
        cleared.clear();
        assert!(cleared.is_empty());
    }

    #[test]
    fn mesh_cube_has_expected_geometry() {
        let mesh = Mesh::cube(2.0);
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.index_count(), 36);
        assert_eq!(mesh.triangle_count(), 12);

        let (min, max) = mesh.bounds().expect("cube bounds");
        assert_eq!(min, Vec3::new(-1.0, -1.0, -1.0));
        assert_eq!(max, Vec3::new(1.0, 1.0, 1.0));

        // Every vertex has a valid UV in [0, 1] and a non-zero normal.
        for v in mesh.vertices() {
            assert!((0.0..=1.0).contains(&v.uv.x) && (0.0..=1.0).contains(&v.uv.y));
            assert!(v.normal.length_squared() > 0.0);
        }
    }

    #[test]
    #[cfg(feature = "std")]
    fn cube_triangles_are_outward_winding() {
        let mesh = Mesh::cube(2.0);
        for tri in mesh.indices().as_slice().chunks(3) {
            let a = mesh.vertices()[tri[0] as usize];
            let b = mesh.vertices()[tri[1] as usize];
            let c = mesh.vertices()[tri[2] as usize];
            let normal = (b.position - a.position).cross(c.position - a.position);
            let center = (a.position + b.position + c.position) / 3.0;
            // Outward-facing: the geometric normal points away from the origin.
            assert!(
                normal.dot(center) > 0.0,
                "cube triangle should be outward-facing, normal={normal:?}, center={center:?}"
            );
            // Authored normals match the geometric face normal.
            let expected = normal.normalize_or_zero();
            assert!((a.normal - expected).length() < 1e-4, "stored normal mismatch");
        }
    }

    #[test]
    fn mesh_plane_is_single_quad_facing_up() {
        let mesh = Mesh::plane(4.0);
        assert_eq!(mesh.vertex_count(), 4);
        assert_eq!(mesh.triangle_count(), 2);

        let (min, max) = mesh.bounds().unwrap();
        assert_eq!(min, Vec3::new(-2.0, 0.0, -2.0));
        assert_eq!(max, Vec3::new(2.0, 0.0, 2.0));

        let a = mesh.vertices()[0];
        let b = mesh.vertices()[1];
        let c = mesh.vertices()[2];
        let normal = (b.position - a.position).cross(c.position - a.position);
        assert!(normal.y > 0.0, "plane should face +Y, normal={normal:?}");
    }

    #[test]
    fn mesh_from_triangles_duplicates_per_triangle() {
        let tris = [
            (Vec3::new(0.0, 1.0, 0.0), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(1.0, -1.0, 1.0)),
            (Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, -1.0, 1.0), Vec3::new(0.0, -1.0, -1.0)),
        ];
        let mesh = Mesh::from_triangles(&tris);
        assert_eq!(mesh.vertex_count(), 6);
        assert_eq!(mesh.index_count(), 6);
        assert_eq!(mesh.triangle_count(), 2);
        // Flat normals are unit length and match the face winding.
        for v in mesh.vertices() {
            assert!((v.normal.length_squared() - 1.0).abs() < 1e-6);
        }
        // Bounds span the input.
        let (min, max) = mesh.bounds().unwrap();
        assert_eq!(min, Vec3::new(-1.0, -1.0, -1.0));
        assert_eq!(max, Vec3::new(1.0, 1.0, 1.0));
    }

    #[test]
    fn mesh_empty_bounds_are_none() {
        let mesh = Mesh::new(Vec::new(), IndexBuffer::new());
        assert_eq!(mesh.vertex_count(), 0);
        assert_eq!(mesh.triangle_count(), 0);
        assert!(mesh.bounds().is_none());
    }

    #[test]
    #[cfg(feature = "std")]
    fn transform_constructors_and_matrix() {
        let t = Transform::translation(Vec3::new(1.0, 2.0, 3.0));
        let m = t.matrix();
        let p = m * crate::math::Vec4::from_point(Vec3::ZERO);
        assert_eq!(p.truncate(), Vec3::new(1.0, 2.0, 3.0));

        let s = Transform::scaling(Vec3::new(2.0, 3.0, 4.0));
        let p = s.matrix() * crate::math::Vec4::from_point(Vec3::new(1.0, 1.0, 1.0));
        assert_eq!(p.truncate(), Vec3::new(2.0, 3.0, 4.0));

        // Rotation about Y by 90 degrees maps +X to -Z.
        let r = Transform::rotation(Vec3::new(0.0, std::f32::consts::FRAC_PI_2, 0.0));
        let p = (r.matrix() * crate::math::Vec4::from_point(Vec3::new(1.0, 0.0, 0.0))).truncate();
        assert!((p - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-4, "got {p:?}");

        // Composition order: scale then rotate then translate.
        let combined = Transform::new(
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(0.0, std::f32::consts::FRAC_PI_2, 0.0),
            Vec3::new(2.0, 2.0, 2.0),
        );
        let p = (combined.matrix() * crate::math::Vec4::from_point(Vec3::new(1.0, 0.0, 0.0))).truncate();
        assert!((p - Vec3::new(10.0, 0.0, -2.0)).length() < 1e-4, "got {p:?}");
    }

    #[test]
    fn material_defaults_and_texture() {
        let solid = Material::new(Color::RED);
        assert_eq!(solid.albedo, Color::RED);
        assert!(!solid.has_texture());
        assert_eq!(solid.specular, Color::BLACK);
        assert_eq!(solid.shininess, 1.0);

        let textured = Material::with_texture(Color::WHITE, Texture::solid(2, 2, Color::BLUE).unwrap());
        assert!(textured.has_texture());
        assert_eq!(textured.albedo, Color::WHITE);

        let spec = Material::with_specular(Color::GREEN, Color::WHITE, 32.0);
        assert_eq!(spec.specular, Color::WHITE);
        assert_eq!(spec.shininess, 32.0);
        assert!(!spec.has_texture());
    }

    #[test]
    fn scene_empty_and_add() {
        let mut scene = Scene::new();
        assert!(scene.is_empty());
        assert_eq!(scene.len(), 0);
        assert!(scene.objects().is_empty());

        let cube = Mesh::cube(1.0);
        scene.object(
            cube,
            Transform::translation(Vec3::new(0.0, 0.0, -5.0)),
            Material::new(Color::RED),
        );
        assert_eq!(scene.len(), 1);
        assert!(!scene.is_empty());
        assert_eq!(scene.objects()[0].mesh.triangle_count(), 12);
    }

    #[test]
    #[cfg(feature = "std")]
    fn scene_draw_respects_depth_and_culling() {
        let mut owned = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        let mut depth = crate::depth::DepthBuffer::new(160, 120).unwrap();
        fb.clear(Color::BLACK);
        depth.clear();

        let camera = Camera::new(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::ZERO,
            Vec3::Y,
            60.0_f32.to_radians(),
            0.1,
            100.0,
        );

        // A far red quad (z = -2) and a near blue quad (z = 0), both covering
        // the center. Depth test should keep the near blue one.
        let quad = |z: f32| {
            Mesh::from_triangles(&[(
                Vec3::new(-1.0, -1.0, z),
                Vec3::new(1.0, -1.0, z),
                Vec3::new(0.0, 1.0, z),
            )])
        };
        // The triangle is CCW when viewed from +Z (camera side), so it faces
        // the camera.
        let mut scene2 = Scene::new();
        scene2.object(quad(-2.0), Transform::translation(Vec3::ZERO), Material::new(Color::RED));
        scene2.object(quad(0.0), Transform::translation(Vec3::ZERO), Material::new(Color::BLUE));

        let submitted = scene2.draw(&mut fb, &mut depth, &camera);
        assert!(submitted >= 2);
        let center = fb.get_pixel(80, 60).unwrap();
        assert_eq!(center.b, 255, "near blue should win depth test, got {center:?}");
        assert_eq!(center.r, 0);

        // Swap order: drawing the far one after the near one must not overwrite
        // it (depth test is order-independent for visible surfaces).
        fb.clear(Color::BLACK);
        depth.clear();
        let mut scene3 = Scene::new();
        scene3.object(quad(0.0), Transform::translation(Vec3::ZERO), Material::new(Color::BLUE));
        scene3.object(quad(-2.0), Transform::translation(Vec3::ZERO), Material::new(Color::RED));
        scene3.draw(&mut fb, &mut depth, &camera);
        let center = fb.get_pixel(80, 60).unwrap();
        assert_eq!(center.b, 255, "near blue should still win regardless of order, got {center:?}");
    }

    #[test]
    #[cfg(feature = "std")]
    fn scene_draw_culls_back_faces() {
        let mut owned = OwnedFramebuffer::new(160, 120, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        let mut depth = crate::depth::DepthBuffer::new(160, 120).unwrap();
        fb.clear(Color::BLACK);
        depth.clear();

        let camera = Camera::new(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::ZERO,
            Vec3::Y,
            60.0_f32.to_radians(),
            0.1,
            100.0,
        );

        // A front-facing quad (CCW from +Z, toward the camera).
        let front = Mesh::from_triangles(&[(
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        )]);
        // Same triangle with flipped winding (back-facing).
        let back = Mesh::from_triangles(&[(
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
        )]);

        let mut scene = Scene::new();
        scene.object(front, Transform::translation(Vec3::ZERO), Material::new(Color::RED));
        scene.draw(&mut fb, &mut depth, &camera);
        assert_eq!(fb.get_pixel(80, 60).unwrap().r, 255, "front-facing quad should draw");

        fb.clear(Color::BLACK);
        depth.clear();
        let mut scene = Scene::new();
        scene.object(back, Transform::translation(Vec3::ZERO), Material::new(Color::RED));
        scene.draw(&mut fb, &mut depth, &camera);
        assert_eq!(
            fb.get_pixel(80, 60),
            Some(Color::BLACK),
            "back-facing quad should be culled"
        );
    }

    #[test]
    #[cfg(feature = "std")]
    fn scene_draw_transform_offsets_object() {
        let mut owned = OwnedFramebuffer::new(200, 150, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        let mut depth = crate::depth::DepthBuffer::new(200, 150).unwrap();
        fb.clear(Color::BLACK);
        depth.clear();

        let camera = Camera::new(
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::ZERO,
            Vec3::Y,
            60.0_f32.to_radians(),
            0.1,
            100.0,
        );

        // Small quad offset to the right; its center should appear right of
        // frame center, and the left side should stay background.
        let quad = Mesh::from_triangles(&[(
            Vec3::new(-0.5, -0.5, 0.0),
            Vec3::new(0.5, -0.5, 0.0),
            Vec3::new(0.0, 0.5, 0.0),
        )]);
        let mut scene = Scene::new();
        scene.object(
            quad,
            Transform::translation(Vec3::new(1.5, 0.0, 0.0)),
            Material::new(Color::GREEN),
        );
        scene.draw(&mut fb, &mut depth, &camera);

        let center = fb.get_pixel(100, 75).unwrap();
        assert_eq!(center, Color::BLACK, "untransformed center should be background");
        // Offset quad around x = 100 + (1.5 / view_extent) * 100; just require a
        // green pixel to the right of center.
        let mut found_green = false;
        for y in 40..110 {
            for x in 120..200 {
                if fb.get_pixel(x, y).unwrap().g == 255 && fb.get_pixel(x, y).unwrap().r == 0 {
                    found_green = true;
                }
            }
        }
        assert!(found_green, "transformed object should appear right of center");
    }
}