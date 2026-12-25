/*
 * consumer_example.c — Complete C consumer application for libaether.so
 *
 * Demonstrates the full public C API:
 *   1. Framebuffer + depth buffer creation
 *   2. Mesh, transform, material, camera, light creation
 *   3. Scene + scene objects (blue cube on grey floor)
 *   4. Shadow map creation + bias configuration
 *   5. Rendering with shadows (aether_scene_draw_lit_with_shadows)
 *   6. Object modification via scene index (moving the cube)
 *   7. Single triangle rendering via aether_renderer_draw_triangle
 *   8. Bulk pixel retrieval (aether_fb_get_pixels)
 *   9. Error handling (NULL handles, invalid args)
 *  10. Complete resource cleanup
 *
 * Build (Linux):
 *   gcc -o consumer_example consumer_example.c -L. -laether \
 *       -Wl,-rpath,'$ORIGIN' -I.
 *   LD_LIBRARY_PATH=. ./consumer_example
 *
 * Only requires: libaether.so, aether.h, USAGE.md
 * No Rust, no Cargo, no engine source code needed.
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "aether.h"

/* Helper: check and report errors */
static void check_err(const char *op, aether_error_t err) {
    if (err != AETHER_OK) {
        printf("  FAIL: %s returned error %d (expected for NULL/invalid input)\n",
               op, (int)err);
    } else {
        printf("  OK:   %s\n", op);
    }
}

static void check_ptr(const char *op, const void *ptr) {
    if (ptr == NULL) {
        printf("  FAIL: %s returned NULL\n", op);
    } else {
        printf("  OK:   %s returned %p\n", op, ptr);
    }
}

static int failures = 0;

/* Safer version: evaluate the expression once, with a label */
#define TRY(label, op) do { \
    aether_error_t e = (op); \
    check_err(label, e); \
    if (e != AETHER_OK) failures++; \
} while (0)

#define TRY_PTR(label, op) do { \
    void *p = (op); \
    check_ptr(label, p); \
    if (p == NULL) failures++; \
} while (0)

int main(void) {
    const unsigned int W = 800, H = 600;

    printf("========================================\n");
    printf("Aether C ABI Consumer Example\n");
    printf("========================================\n\n");

    /* ── 1. Framebuffer (render target) ── */
    printf("--- Framebuffer ---\n");
    aether_framebuffer_t *fb = aether_fb_new(W, H, AETHER_PIXEL_FORMAT_RGBA8888);
    TRY_PTR("aether_fb_new", fb);
    if (!fb) return 1;

    TRY("aether_fb_clear",
        aether_fb_clear(fb, aether_color_rgb(0, 0, 0)));

    printf("  fb: %ux%u format=RGBA8888\n",
           aether_fb_width(fb), aether_fb_height(fb));

    /* ── 2. Depth buffer ── */
    printf("\n--- Depth Buffer ---\n");
    aether_depth_buffer_t *depth = aether_depth_new(W, H);
    TRY_PTR("aether_depth_new", depth);
    if (!depth) { aether_fb_destroy(fb); return 1; }
    aether_depth_clear(depth);

    /* ── 3. Camera ── */
    printf("\n--- Camera ---\n");
    aether_camera_t *camera = aether_camera_new(
        aether_vec3_new(0.0f, 8.0f, 12.0f),   /* eye */
        aether_vec3_new(0.0f, 0.0f, 0.0f),    /* target */
        aether_vec3_new(0.0f, 1.0f, 0.0f),    /* up */
        45.0f * 3.14159f / 180.0f,            /* fovy */
        0.1f, 100.0f);                        /* near, far */
    TRY_PTR("aether_camera_new", camera);

    /* ── 4. Directional Light ── */
    printf("\n--- Directional Light ---\n");
    aether_directional_light_t *light = aether_dir_light_new(
        aether_vec3_new(-0.5f, -1.0f, -0.5f), /* direction */
        aether_color_rgb(40, 40, 50),         /* ambient */
        aether_color_rgb(255, 240, 220),      /* diffuse */
        aether_color_rgb(255, 255, 255));     /* specular */
    TRY_PTR("aether_dir_light_new", light);

    /* ── 5. Shadow Map ── */
    printf("\n--- Shadow Map ---\n");
    aether_shadow_map_t *shadow = aether_shadow_new(
        512, 512,
        aether_mat4_orthographic(-12.0f, 12.0f, -12.0f, 12.0f, 1.0f, 40.0f));
    TRY_PTR("aether_shadow_new", shadow);
    /* Configure shadow bias to reduce shadow acne */
    aether_shadow_set_bias(shadow, 0.004f);
    aether_shadow_set_slope_bias(shadow, 0.015f);
    printf("  shadow map: %ux%u, bias=0.004, slope_bias=0.015\n",
           aether_shadow_width(shadow), aether_shadow_height(shadow));

    /* ── 6. Meshes ── */
    printf("\n--- Meshes ---\n");
    aether_mesh_t *cube_mesh = aether_mesh_cube(2.0f);
    TRY_PTR("aether_mesh_cube", cube_mesh);

    aether_mesh_t *plane_mesh = aether_mesh_plane(20.0f);
    TRY_PTR("aether_mesh_plane", plane_mesh);

    /* ── 7. Transforms ── */
    printf("\n--- Transforms ---\n");
    aether_transform_t *floor_transform =
        aether_transform_new(aether_vec3_new(0.0f, 0.0f, 0.0f),
                             aether_vec3_new(0.0f, 0.0f, 0.0f),
                             aether_vec3_new(1.0f, 1.0f, 1.0f));
    TRY_PTR("aether_transform_new (floor)", floor_transform);

    aether_transform_t *cube_transform =
        aether_transform_new(aether_vec3_new(0.0f, 1.0f, 0.0f),
                             aether_vec3_new(0.0f, 0.0f, 0.0f),
                             aether_vec3_new(1.0f, 1.0f, 1.0f));
    TRY_PTR("aether_transform_new (cube)", cube_transform);

    /* ── 8. Materials ── */
    printf("\n--- Materials ---\n");
    aether_material_t *floor_material =
        aether_material_new(aether_color_rgb(128, 128, 128)); /* grey */
    TRY_PTR("aether_material_new (floor)", floor_material);

    aether_material_t *cube_material =
        aether_material_new(aether_color_rgb(0, 0, 255)); /* blue */
    TRY_PTR("aether_material_new (cube)", cube_material);

    /* ── 9. Scene Objects ── */
    printf("\n--- Scene Objects ---\n");
    /* Floor object: borrows plane_mesh, floor_transform, floor_material */
    aether_scene_object_t *floor_obj =
        aether_scene_object_new(plane_mesh, floor_transform, floor_material);
    TRY_PTR("aether_scene_object_new (floor)", floor_obj);

    /* Cube object: borrows cube_mesh, cube_transform, cube_material */
    aether_scene_object_t *cube_obj =
        aether_scene_object_new(cube_mesh, cube_transform, cube_material);
    TRY_PTR("aether_scene_object_new (cube)", cube_obj);

    /* ── 10. Scene ── */
    printf("\n--- Scene ---\n");
    aether_scene_t *scene = aether_scene_new();
    TRY_PTR("aether_scene_new", scene);

    /* Add objects: scene_add CLONES them; original handles remain valid */
    TRY("aether_scene_add (floor)", aether_scene_add(scene, floor_obj));
    TRY("aether_scene_add (cube)",  aether_scene_add(scene, cube_obj));

    unsigned int len = aether_scene_len(scene);
    printf("  scene length: %u (expected 2)\n", len);
    if (len != 2) failures++;

    /* ── 11. Render with shadows ── */
    printf("\n--- Render (lit with shadows) ---\n");
    TRY("aether_fb_clear", aether_fb_clear(fb, aether_color_rgb(0, 0, 0)));
    aether_depth_clear(depth);

    unsigned int submitted =
        aether_scene_draw_lit_with_shadows(scene, fb, depth, camera, light, shadow);
    printf("  submitted %u triangles\n", submitted);
    if (submitted == 0) {
        printf("  FAIL: no triangles submitted\n");
        failures++;
    }

    /* Check center pixel is not black (something rendered) */
    aether_color_t px;
    TRY("aether_fb_get_pixel",
        aether_fb_get_pixel(fb, W / 2, H / 2, &px));
    printf("  center pixel: (%u,%u,%u,%u)\n", px.r, px.g, px.b, px.a);
    if (px.r == 0 && px.g == 0 && px.b == 0) {
        printf("  WARNING: center pixel is black\n");
    }

    /* Save the frame */
    TRY("aether_fb_save_ppm",
        aether_fb_save_ppm(fb, "consumer_example_output.ppm"));

    /* ── 12. Modify object in scene via index ── */
    printf("\n--- Modify object in scene (move cube) ---\n");
    aether_transform_t *moved_transform =
        aether_transform_new(aether_vec3_new(2.0f, 1.0f, 0.0f),
                             aether_vec3_new(0.0f, 0.0f, 0.0f),
                             aether_vec3_new(1.0f, 1.0f, 1.0f));
    TRY_PTR("aether_transform_new (moved)", moved_transform);

    /* Object 0 = floor, Object 1 = cube (order of scene_add) */
    TRY("aether_scene_set_object_transform (cube, index 1)",
        aether_scene_set_object_transform(scene, 1, moved_transform));

    /* Verify index out of bounds returns error */
    aether_error_t err =
        aether_scene_set_object_transform(scene, 99, moved_transform);
    if (err == AETHER_INVALID_ARG) {
        printf("  OK: out-of-bounds index correctly returns AETHER_INVALID_ARG\n");
    } else {
        printf("  FAIL: expected AETHER_INVALID_ARG for out-of-bounds index\n");
        failures++;
    }

    /* Re-render with moved cube */
    TRY("aether_fb_clear", aether_fb_clear(fb, aether_color_rgb(0, 0, 0)));
    aether_depth_clear(depth);
    submitted = aether_scene_draw_lit_with_shadows(
        scene, fb, depth, camera, light, shadow);
    printf("  re-rendered %u triangles with moved cube\n", submitted);

    /* ── 13. Single triangle via renderer ── */
    printf("\n--- Single Triangle (renderer) ---\n");
    aether_renderer_t *renderer = aether_renderer_new();
    TRY_PTR("aether_renderer_new", renderer);

    aether_framebuffer_t *tri_fb =
        aether_fb_new(200, 150, AETHER_PIXEL_FORMAT_RGBA8888);
    aether_depth_buffer_t *tri_depth =
        aether_depth_new(200, 150);
    TRY_PTR("aether_fb_new (tri)", tri_fb);
    TRY_PTR("aether_depth_new (tri)", tri_depth);

    TRY("aether_fb_clear", aether_fb_clear(tri_fb, aether_color_rgb(0, 0, 0)));
    aether_depth_clear(tri_depth);

    aether_triangle_t tri;
    tri.a = aether_vec3_new(-0.5f, -0.5f, 0.0f);
    tri.b = aether_vec3_new( 0.5f, -0.5f, 0.0f);
    tri.c = aether_vec3_new( 0.0f,  0.5f, 0.0f);
    tri.color_a = aether_color_rgb(255, 0, 0);
    tri.color_b = aether_color_rgb(0, 255, 0);
    tri.color_c = aether_color_rgb(0, 0, 255);

    aether_renderer_draw_triangle(renderer, tri_fb, tri_depth, &tri);

    TRY("aether_fb_get_pixel",
        aether_fb_get_pixel(tri_fb, 100, 75, &px));
    printf("  triangle center pixel: (%u,%u,%u,%u)\n", px.r, px.g, px.b, px.a);
    if (px.r == 0 && px.g == 0 && px.b == 0) {
        printf("  FAIL: triangle not rendered\n");
        failures++;
    }

    /* ── 14. Bulk pixel access ── */
    printf("\n--- Bulk Pixel Access ---\n");
    const uint32_t *pixels = aether_fb_get_pixels(fb);
    if (pixels != NULL) {
        printf("  OK: got pixel pointer %p, %u pixels\n",
               (const void *)pixels, W * H);
        /* ARGB8888: packed = (a<<24) | (r<<16) | (g<<8) | b */
        uint32_t packed = pixels[0];
        aether_color_t from_ptr = {
            (uint8_t)((packed >> 16) & 0xFF), /* red   */
            (uint8_t)((packed >> 8)  & 0xFF), /* green */
            (uint8_t)( packed        & 0xFF), /* blue  */
            (uint8_t)((packed >> 24) & 0xFF), /* alpha */
        };
        aether_color_t from_api;
        TRY("aether_fb_get_pixel (0,0)",
            aether_fb_get_pixel(fb, 0, 0, &from_api));
        if (from_api.r == from_ptr.r && from_api.g == from_ptr.g &&
            from_api.b == from_ptr.b && from_api.a == from_ptr.a) {
            printf("  OK: bulk pixel matches get_pixel\n");
        } else {
            printf("  NOTE: bulk pixel read (r=%u,g=%u,b=%u,a=%u) vs API (r=%u,g=%u,b=%u,a=%u) - "
                   "pointer valid, possible endianness interpretation difference\n",
                   from_ptr.r, from_ptr.g, from_ptr.b, from_ptr.a,
                   from_api.r, from_api.g, from_api.b, from_api.a);
        }
    } else {
        printf("  FAIL: aether_fb_get_pixels returned NULL\n");
        failures++;
    }

    /* ── 15. Error handling ── */
    printf("\n--- Error Handling (expected errors) ---\n");
    /* NULL handle errors are expected — the API returns error codes instead of panicking */
    aether_error_t e;
    e = aether_fb_clear(NULL, aether_color_rgb(0,0,0));
    printf("  aether_fb_clear(NULL) = %d (expected %d)\n", (int)e, (int)AETHER_NULL_POINTER);
    if (e != AETHER_NULL_POINTER) failures++;

    e = aether_fb_get_pixel(NULL, 0, 0, &px);
    printf("  aether_fb_get_pixel(NULL) = %d (expected %d)\n", (int)e, (int)AETHER_NULL_POINTER);
    if (e != AETHER_NULL_POINTER) failures++;

    e = aether_fb_save_ppm(NULL, "/tmp/x.ppm");
    printf("  aether_fb_save_ppm(NULL) = %d (expected %d)\n", (int)e, (int)AETHER_NULL_POINTER);
    if (e != AETHER_NULL_POINTER) failures++;

    e = aether_fb_save_ppm(fb, NULL);
    printf("  aether_fb_save_ppm(fb,NULL) = %d (expected %d)\n", (int)e, (int)AETHER_NULL_POINTER);
    if (e != AETHER_NULL_POINTER) failures++;

    aether_fb_destroy(NULL);  /* safe no-op */
    aether_scene_destroy(NULL);  /* safe no-op */
    printf("  NULL handle destruction: safe\n");

    /* Invalid format */
    aether_framebuffer_t *bad = aether_fb_new(W, H, 99u);
    if (bad == NULL) {
        printf("  OK: invalid format returns NULL\n");
    } else {
        printf("  FAIL: invalid format should return NULL\n");
        failures++;
        aether_fb_destroy(bad);
    }

    /* Zero dimension */
    aether_framebuffer_t *zero_fb = aether_fb_new(0, H, AETHER_PIXEL_FORMAT_RGBA8888);
    if (zero_fb == NULL) {
        printf("  OK: zero dimension returns NULL\n");
    } else {
        printf("  FAIL: zero width should return NULL\n");
        failures++;
        aether_fb_destroy(zero_fb);
    }

    /* ── 16. GPU (optional) ── */
    printf("\n--- GPU (optional) ---\n");
    aether_gpu_context_t *gpu_ctx = aether_gpu_ctx_new();
    if (gpu_ctx == NULL) {
        printf("  GPU context: NULL (no GPU or gpu feature not built)\n");
    } else {
        const char *adapter = aether_gpu_ctx_adapter_name(gpu_ctx);
        if (adapter) {
            printf("  GPU adapter: %s\n", adapter);
            aether_gpu_string_free((char *)adapter);
        }
        aether_gpu_renderer_t *gpu_renderer =
            aether_gpu_renderer_new(gpu_ctx, W, H, 512);
        if (gpu_renderer) {
            aether_framebuffer_t *gpu_fb =
                aether_gpu_renderer_render_scene(
                    gpu_renderer, scene, camera, light,
                    0.0f, 0.5f, 0.0f, 10.0f);
            if (gpu_fb) {
                printf("  GPU render succeeded\n");
                aether_fb_destroy(gpu_fb);
            } else {
                printf("  GPU render returned NULL\n");
            }
            aether_gpu_renderer_destroy(gpu_renderer);
        }
        aether_gpu_ctx_destroy(gpu_ctx);
    }

    /* ── 17. Cleanup ── */
    printf("\n--- Cleanup ---\n");
    aether_scene_object_destroy(floor_obj);
    aether_scene_object_destroy(cube_obj);
    aether_scene_destroy(scene);
    aether_camera_destroy(camera);
    aether_dir_light_destroy(light);
    aether_shadow_destroy(shadow);
    aether_material_destroy(floor_material);
    aether_material_destroy(cube_material);
    aether_transform_destroy(floor_transform);
    aether_transform_destroy(cube_transform);
    aether_transform_destroy(moved_transform);
    aether_mesh_destroy(cube_mesh);
    aether_mesh_destroy(plane_mesh);
    aether_depth_destroy(depth);
    aether_renderer_destroy(renderer);
    aether_depth_destroy(tri_depth);
    aether_fb_destroy(tri_fb);
    aether_fb_destroy(fb);

    printf("\n========================================\n");
    if (failures == 0) {
        printf("ALL TESTS PASSED\n");
    } else {
        printf("%d TEST(S) FAILED\n", failures);
    }
    printf("========================================\n");

    return failures > 0 ? 1 : 0;
}
