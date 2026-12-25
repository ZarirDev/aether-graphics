#ifndef AETHER_H
#define AETHER_H

#ifdef __cplusplus
extern "C" {
#endif

#include <stdint.h>

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ POD types (passed by value)                                          │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

typedef struct aether_vec2_t {
    float x;
    float y;
} aether_vec2_t;

typedef struct aether_vec3_t {
    float x;
    float y;
    float z;
} aether_vec3_t;

typedef struct aether_vec4_t {
    float x;
    float y;
    float z;
    float w;
} aether_vec4_t;

typedef struct aether_mat4_t {
    /* Column-major 4x4. cols[column][row]. */
    float cols[4][4];
} aether_mat4_t;

typedef struct aether_color_t {
    uint8_t r;
    uint8_t g;
    uint8_t b;
    uint8_t a;
} aether_color_t;

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Error codes                                                          │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

typedef enum aether_error_t {
    AETHER_OK = 0,
    AETHER_INVALID_ARG,
    AETHER_OUT_OF_MEMORY,
    AETHER_UNSUPPORTED,
    AETHER_NULL_POINTER,
    AETHER_GPU_ERROR,
} aether_error_t;

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Opaque handle types                                                  │ */
/* └──────────────────────────────────────────────────────────────────────┘ */
/* Each handle owns a heap-allocated object. Call the matching *_destroy    */
/* to free it. Passing NULL to any function returns                         */
/* AETHER_NULL_POINTER (or NULL for constructors).                         */

typedef struct aether_scene_t              aether_scene_t;
typedef struct aether_scene_object_t       aether_scene_object_t;
typedef struct aether_mesh_t               aether_mesh_t;
typedef struct aether_mesh_vertex_t        aether_mesh_vertex_t;
typedef struct aether_camera_t             aether_camera_t;
typedef struct aether_transform_t          aether_transform_t;
typedef struct aether_material_t           aether_material_t;  /* mesh::Material */
typedef struct aether_texture_t            aether_texture_t;
typedef struct aether_directional_light_t  aether_directional_light_t;
typedef struct aether_framebuffer_t        aether_framebuffer_t;
typedef struct aether_depth_buffer_t       aether_depth_buffer_t;
typedef struct aether_renderer_t           aether_renderer_t;   /* CPU renderer */
typedef struct aether_shadow_map_t         aether_shadow_map_t;
typedef struct aether_gpu_context_t        aether_gpu_context_t;
typedef struct aether_gpu_renderer_t       aether_gpu_renderer_t;

/* Pixel format constants (passed as c_uint to aether_fb_new) */
#define AETHER_PIXEL_FORMAT_ARGB8888 0u
#define AETHER_PIXEL_FORMAT_XRGB8888 1u
#define AETHER_PIXEL_FORMAT_RGBA8888 2u
#define AETHER_PIXEL_FORMAT_BGRA8888 3u

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Math                                                                 │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_vec2_t   aether_vec2_new(float x, float y);
aether_vec3_t   aether_vec3_new(float x, float y, float z);
aether_vec4_t   aether_vec4_new(float x, float y, float z, float w);
aether_color_t  aether_color_rgb(uint8_t r, uint8_t g, uint8_t b);
aether_color_t  aether_color_rgba(uint8_t r, uint8_t g, uint8_t b, uint8_t a);
aether_color_t  aether_color_from_f32(float r, float g, float b, float a);
aether_mat4_t   aether_mat4_identity(void);
aether_mat4_t   aether_mat4_look_at(aether_vec3_t eye, aether_vec3_t target, aether_vec3_t up);
aether_mat4_t   aether_mat4_perspective(float fovy, float aspect, float near, float far);
aether_mat4_t   aether_mat4_orthographic(float l, float r, float b, float t, float n, float f);
aether_mat4_t   aether_mat4_translation(float x, float y, float z);
aether_mat4_t   aether_mat4_rotation_x(float angle);
aether_mat4_t   aether_mat4_rotation_y(float angle);
aether_mat4_t   aether_mat4_rotation_z(float angle);
aether_mat4_t   aether_mat4_scale(float x, float y, float z);
aether_mat4_t   aether_mat4_mul(aether_mat4_t a, aether_mat4_t b);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Framebuffer                                                          │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_framebuffer_t* aether_fb_new(unsigned int w, unsigned int h, unsigned int format);
void                  aether_fb_destroy(aether_framebuffer_t* fb);
aether_error_t        aether_fb_clear(aether_framebuffer_t* fb, aether_color_t color);
aether_error_t        aether_fb_set_pixel(aether_framebuffer_t* fb, unsigned int x, unsigned int y, aether_color_t color);
aether_error_t        aether_fb_get_pixel(aether_framebuffer_t* fb, unsigned int x, unsigned int y, aether_color_t* out);
aether_error_t        aether_fb_fill_rect(aether_framebuffer_t* fb, unsigned int x, unsigned int y, unsigned int w, unsigned int h, aether_color_t color);
unsigned int          aether_fb_width(aether_framebuffer_t* fb);
unsigned int          aether_fb_height(aether_framebuffer_t* fb);
aether_error_t        aether_fb_save_ppm(aether_framebuffer_t* fb, const char* path);
const uint32_t*       aether_fb_get_pixels(aether_framebuffer_t* fb);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ DepthBuffer                                                          │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_depth_buffer_t* aether_depth_new(unsigned int w, unsigned int h);
void                   aether_depth_destroy(aether_depth_buffer_t* d);
void                   aether_depth_clear(aether_depth_buffer_t* d);
aether_error_t         aether_depth_set_depth(aether_depth_buffer_t* d, unsigned int x, unsigned int y, float value);
aether_error_t         aether_depth_get_depth(aether_depth_buffer_t* d, unsigned int x, unsigned int y, float* out);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ ShadowMap                                                              │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_shadow_map_t* aether_shadow_new(unsigned int w, unsigned int h, aether_mat4_t light_vp);
aether_shadow_map_t* aether_shadow_from_directional_light(
    unsigned int w, unsigned int h,
    aether_directional_light_t* light,
    float center_x, float center_y, float center_z,
    float half_extent, float distance, float near, float far);
void                aether_shadow_destroy(aether_shadow_map_t* sm);
void                aether_shadow_clear(aether_shadow_map_t* sm);
unsigned int        aether_shadow_width(aether_shadow_map_t* sm);
unsigned int        aether_shadow_height(aether_shadow_map_t* sm);
void                aether_shadow_set_bias(aether_shadow_map_t* sm, float bias);
void                aether_shadow_set_slope_bias(aether_shadow_map_t* sm, float slope_bias);
void                aether_shadow_rasterize_depth_triangle(
    aether_shadow_map_t* sm,
    float v0x, float v0y, float v0z, float v0w,
    float v1x, float v1y, float v1z, float v1w,
    float v2x, float v2y, float v2z, float v2w);
float               aether_shadow_sample_pcf(
    aether_shadow_map_t* sm,
    float world_x, float world_y, float world_z, float ndotl);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ MeshVertex (POD — passed by value, arrays via pointer+length)        │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_mesh_vertex_t aether_vertex_new(aether_vec3_t position, aether_vec3_t normal,
                                       aether_vec2_t uv, aether_color_t color);

/// A triangle with per-vertex positions and colors, passed by pointer to
/// `aether_renderer_draw_triangle`.
typedef struct aether_triangle_t {
    aether_vec3_t a, b, c;
    aether_color_t color_a, color_b, color_c;
} aether_triangle_t;

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Mesh                                                                 │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_mesh_t* aether_mesh_new(const aether_mesh_vertex_t* verts, unsigned int nverts,
                               const unsigned int* indices, unsigned int nindices);
void           aether_mesh_destroy(aether_mesh_t* mesh);
aether_mesh_t* aether_mesh_cube(float size);
aether_mesh_t* aether_mesh_plane(float size);
aether_mesh_t* aether_mesh_triangle(float ax, float ay, float az,
                                    float bx, float by, float bz,
                                    float cx, float cy, float cz);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Transform                                                            │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_transform_t* aether_transform_new(aether_vec3_t position, aether_vec3_t rotation, aether_vec3_t scale);
void                aether_transform_destroy(aether_transform_t* t);
aether_transform_t* aether_transform_translation(aether_vec3_t position);
aether_transform_t* aether_transform_rotation(aether_vec3_t rotation);
aether_transform_t* aether_transform_scaling(aether_vec3_t scale);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Material (mesh::Material)                                            │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_material_t* aether_material_new(aether_color_t albedo);
aether_material_t* aether_material_with_specular(aether_color_t albedo, aether_color_t specular, float shininess);
aether_material_t* aether_material_with_texture(aether_color_t albedo, aether_texture_t* texture);
void               aether_material_destroy(aether_material_t* m);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Texture                                                              │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_texture_t* aether_texture_solid(unsigned int w, unsigned int h, aether_color_t color);
aether_texture_t* aether_texture_gradient(unsigned int w, unsigned int h, aether_color_t a, aether_color_t b);
void              aether_texture_destroy(aether_texture_t* tex);
aether_error_t    aether_texture_set_bilinear(aether_texture_t* tex, int on);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ DirectionalLight                                                     │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_directional_light_t* aether_dir_light_new(aether_vec3_t direction,
                                                 aether_color_t ambient,
                                                 aether_color_t diffuse,
                                                 aether_color_t specular);
void                        aether_dir_light_destroy(aether_directional_light_t* light);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Camera (mesh::Camera)                                                │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_camera_t* aether_camera_new(aether_vec3_t eye, aether_vec3_t target, aether_vec3_t up,
                                   float fovy_radians, float near, float far);
void             aether_camera_destroy(aether_camera_t* cam);
aether_camera_t* aether_camera_default_front(void);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ SceneObject                                                          │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_scene_object_t* aether_scene_object_new(aether_mesh_t* mesh,
                                               aether_transform_t* transform,
                                               aether_material_t* material);
void                   aether_scene_object_destroy(aether_scene_object_t* obj);
aether_error_t         aether_scene_object_set_transform(
    aether_scene_object_t* obj, aether_transform_t* transform);
aether_error_t         aether_scene_object_set_material(
    aether_scene_object_t* obj, aether_material_t* material);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ Scene                                                                │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_scene_t*   aether_scene_new(void);
void              aether_scene_destroy(aether_scene_t* scene);
aether_error_t    aether_scene_add(aether_scene_t* scene, aether_scene_object_t* object);
aether_error_t    aether_scene_clear(aether_scene_t* scene);
unsigned int      aether_scene_len(aether_scene_t* scene);
aether_error_t    aether_scene_set_object_transform(
    aether_scene_t* scene, unsigned int index, aether_transform_t* transform);
aether_error_t    aether_scene_set_object_material(
    aether_scene_t* scene, unsigned int index, aether_material_t* material);

unsigned int      aether_scene_draw(
    aether_scene_t* scene,
    aether_framebuffer_t* fb,
    aether_depth_buffer_t* depth,
    aether_camera_t* camera);

unsigned int      aether_scene_draw_lit_with_shadows(
    aether_scene_t* scene,
    aether_framebuffer_t* fb,
    aether_depth_buffer_t* depth,
    aether_camera_t* camera,
    aether_directional_light_t* light,
    aether_shadow_map_t* shadow_map);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ CPU Renderer (renderer::Renderer)                                    │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_renderer_t* aether_renderer_new(void);
void               aether_renderer_destroy(aether_renderer_t* r);

void               aether_renderer_draw_triangle(
    aether_renderer_t* r,
    aether_framebuffer_t* fb,
    aether_depth_buffer_t* depth,
    const aether_triangle_t* tri);

/* ┌──────────────────────────────────────────────────────────────────────┐ */
/* │ GPU renderer (requires `gpu` feature; returns NULL/unsupported       │ */
/* │ if built without GPU support)                                        │ */
/* └──────────────────────────────────────────────────────────────────────┘ */

aether_gpu_context_t*  aether_gpu_ctx_new(void);
void                   aether_gpu_ctx_destroy(aether_gpu_context_t* ctx);
/* Returns a heap-allocated C string owned by the caller. Must be freed
   with aether_gpu_string_free(). Returns NULL on invalid ctx or error. */
const char*            aether_gpu_ctx_adapter_name(aether_gpu_context_t* ctx);
void                   aether_gpu_string_free(char* s);

aether_gpu_renderer_t* aether_gpu_renderer_new(aether_gpu_context_t* ctx,
                                               unsigned int w, unsigned int h,
                                               unsigned int shadow_res);
void                   aether_gpu_renderer_destroy(aether_gpu_renderer_t* r);
aether_framebuffer_t*  aether_gpu_renderer_render_scene(
    aether_gpu_renderer_t* r,
    aether_scene_t* scene,
    aether_camera_t* camera,
    aether_directional_light_t* light,
    float shadow_center_x, float shadow_center_y, float shadow_center_z,
    float shadow_half_extent);

#ifdef __cplusplus
}
#endif

#endif /* AETHER_H */
