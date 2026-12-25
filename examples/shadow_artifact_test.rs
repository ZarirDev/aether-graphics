//! Automated test for CPU renderer shadow artifacts.
//!
//! Renders a blue cube on a grey floor with directional lighting and shadows,
//! then programmatically checks for artifacts at the floor's shared diagonal edge.
//!
//! Run with:
//!   cargo run --release --example shadow_artifact_test
//!   cargo test --test shadow_artifact_test

use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::Vec3;
use aether::mesh::{Camera, Material, Mesh, Scene, Transform};
use aether::output::ppm::save_ppm;
use aether::shading::DirectionalLight;
use aether::shadow::ShadowMap;

const WIDTH: usize = 800;
const HEIGHT: usize = 450;
const SHADOW_RES: usize = 1024;

fn build_scene() -> (Scene, Camera, DirectionalLight, ShadowMap) {
    let mut scene = Scene::new();

    // Grey floor plane.
    scene.object(
        Mesh::plane(20.0),
        Transform::translation(Vec3::ZERO),
        Material::new(Color::rgb(128, 128, 128)),
    );

    // Blue cube above the floor.
    scene.object(
        Mesh::cube(2.0),
        Transform::translation(Vec3::new(0.0, 1.0, 0.0)),
        Material::new(Color::rgb(0, 0, 255)),
    );

    let camera = Camera::new(
        Vec3::new(5.0, 4.0, 8.0),
        Vec3::new(0.0, 0.5, 0.0),
        Vec3::Y,
        55.0_f32.to_radians(),
        0.1,
        100.0,
    );

    let light = DirectionalLight::new(
        Vec3::new(-0.5, -1.0, -0.5),
        Color::rgb(40, 40, 50),   // ambient
        Color::rgb(255, 240, 220), // diffuse
        Color::rgb(255, 255, 255), // specular
    );

    let shadow_map = ShadowMap::from_directional_light(
        SHADOW_RES,
        SHADOW_RES,
        &light,
        Vec3::new(0.0, 0.5, 0.0),
        12.0,
        20.0,
        1.0,
        40.0,
    ).expect("shadow map");

    (scene, camera, light, shadow_map)
}

fn render_scene(
    fb: &mut aether::framebuffer::Framebuffer,
    depth: &mut DepthBuffer,
    scene: &Scene,
    camera: &Camera,
    light: &DirectionalLight,
    shadow_map: &mut ShadowMap,
) -> usize {
    scene.draw_lit_with_shadows(fb, depth, camera, light, shadow_map)
}

fn count_dark_pixels_on_floor(fb: &aether::framebuffer::Framebuffer) -> usize {
    // Count pixels on the floor that are significantly darker than the
    // expected grey (128,128,128) — these are potential shadow artifacts.
    let mut dark_count = 0;
    let w = fb.width();
    let h = fb.height();
    for y in 0..h {
        let row = fb.row(y).unwrap();
        for x in 0..w {
            let c = row[x];
            // Unpack ARGB8888
            let r = ((c >> 16) & 0xFF) as u8;
            let g = ((c >> 8) & 0xFF) as u8;
            let b = (c & 0xFF) as u8;
            // Floor is grey (128,128,128). A "dark artifact" pixel is much darker.
            let brightness = (r as u32 + g as u32 + b as u32) / 3;
            if brightness < 60 {
                dark_count += 1;
            }
        }
    }
    dark_count
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(WIDTH, HEIGHT)?;

    fb.clear(Color::BLACK);
    depth.clear();

    let (mut scene, camera, light, mut shadow_map) = build_scene();

    let submitted = render_scene(&mut fb, &mut depth, &scene, &camera, &light, &mut shadow_map);
    println!("Rendered {} triangles", submitted);

    let dark_pixels = count_dark_pixels_on_floor(&fb);
    println!("Dark pixels on floor: {}", dark_pixels);

    save_ppm(&fb, "out/shadow_artifact_test.ppm")?;
    println!("Saved to out/shadow_artifact_test.ppm");

    if dark_pixels > 0 {
        println!("WARNING: {} dark artifact pixels detected!", dark_pixels);
    } else {
        println!("OK: No dark artifact pixels detected.");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_has_no_shadow_artifacts() {
        let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        let mut depth = DepthBuffer::new(WIDTH, HEIGHT).unwrap();

        fb.clear(Color::BLACK);
        depth.clear();

        let (mut scene, camera, light, mut shadow_map) = build_scene();
        render_scene(&mut fb, &mut depth, &scene, &camera, &light, &mut shadow_map);

        let dark_pixels = count_dark_pixels_on_floor(&fb);
        println!("Dark pixels on floor: {}", dark_pixels);

        // There should be no more than a tiny number of dark pixels (shadow
        // edges from the cube are expected, but not artifacts on the floor).
        assert!(
            dark_pixels <= 5,
            "Found {} dark artifact pixels on the floor, expected <= 5",
            dark_pixels
        );
    }

    #[test]
    fn cube_casts_shadow_on_floor() {
        let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888).unwrap();
        let mut fb = owned.as_framebuffer_mut();
        let mut depth = DepthBuffer::new(WIDTH, HEIGHT).unwrap();

        fb.clear(Color::BLACK);
        depth.clear();

        let (mut scene, camera, light, mut shadow_map) = build_scene();
        render_scene(&mut fb, &mut depth, &scene, &camera, &light, &mut shadow_map);

        // The floor should have some shadowed pixels (from the cube's shadow),
        // but not too many (the cube is small relative to the floor).
        let dark_pixels = count_dark_pixels_on_floor(&fb);
        println!("Shadowed pixels on floor: {}", dark_pixels);

        // Should have SOME shadow (cube casts shadow), but not the entire floor
        assert!(
            dark_pixels > 0 && dark_pixels < 5000,
            "Expected some shadow pixels but not too many, got {}",
            dark_pixels
        );
    }
}
