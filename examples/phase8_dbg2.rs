use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::{Vec2, Vec3};
use aether::mesh::{Camera, IndexBuffer, Material, Mesh, MeshVertex, Scene, Transform};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const W: usize = 400;
    const H: usize = 300;
    let mut owned = OwnedFramebuffer::new(W, H, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(W, H)?;

    let light_dir = Vec3::new(-0.5, 0.9, -0.4);
    let view_dir = Vec3::new(0.0, 0.3, 1.0);

    fn bake(mesh: &Mesh, light_dir: Vec3, view_dir: Vec3, base: Color, specular: Color, shininess: f32) -> Mesh {
        let mut verts = Vec::with_capacity(mesh.vertex_count());
        for v in mesh.vertices() {
            let n = v.normal.normalize_or_zero();
            let ld = light_dir.normalize_or_zero();
            let vd = view_dir.normalize_or_zero();
            let ndotl = n.dot(ld).clamp(0.0, 1.0);
            let ar = (base.r as f32 * 0.25) as u32;
            let ag = (base.g as f32 * 0.25) as u32;
            let ab = (base.b as f32 * 0.25) as u32;
            let dr = (base.r as f32 * ndotl) as u32;
            let dg = (base.g as f32 * ndotl) as u32;
            let db = (base.b as f32 * ndotl) as u32;
            let h = (ld + vd).normalize_or_zero();
            let nh = n.dot(h).clamp(0.0, 1.0);
            let spec = nh.powf(shininess).clamp(0.0, 1.0);
            let sr = (specular.r as f32 * spec) as u32;
            let sg = (specular.g as f32 * spec) as u32;
            let sb = (specular.b as f32 * spec) as u32;
            let r = (ar + dr + sr).min(255) as u8;
            let g = (ag + dg + sg).min(255) as u8;
            let b = (ab + db + sb).min(255) as u8;
            verts.push(MeshVertex::new(v.position, v.normal, v.uv, Color::rgb(r, g, b)));
        }
        Mesh::new(verts, mesh.indices().clone())
    }

    let tetra = bake(
        &Mesh::from_triangles(&[
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(1.0, -1.0, -1.0)),
            (Vec3::new(-1.0, -1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(1.0, -1.0, -1.0)),
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(-1.0, -1.0, 1.0)),
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.0, -1.0, -1.0), Vec3::new(-1.0, 1.0, -1.0)),
        ]),
        light_dir, view_dir,
        Color::rgb(230, 130, 40), Color::WHITE, 48.0,
    );

    let cam = Camera::new(
        Vec3::new(0.0, 0.0, 6.0),
        Vec3::ZERO,
        Vec3::Y,
        60.0_f32.to_radians(),
        0.1,
        200.0,
    );

    // Tetra alone.
    fb.clear(Color::BLACK); depth.clear();
    let mut s = Scene::new();
    s.object(tetra, Transform::new(Vec3::new(3.2, 1.0, 0.6), Vec3::new(0.2,-0.5,0.1), Vec3::ONE),
           Material::new(Color::rgb(230,130,40)));
    s.draw(&mut fb, &mut depth, &cam);
    let mut n=0;
    for y in 0..H { for x in 0..W { let c=fb.get_pixel(x,y).unwrap(); if c.r+c.g+c.b>30 { n+=1; } } }
    println!("tetra alone nonblack={} / {}", n, W*H);

    // Sign alone (reversed winding).
    let sign = Mesh::new(
        vec![
            MeshVertex::new(Vec3::new(-1.5,-1.5,0.0), Vec3::Z, Vec2::new(0.0,1.0), Color::rgb(80,200,255)),
            MeshVertex::new(Vec3::new(1.5,-1.5,0.0), Vec3::Z, Vec2::new(1.0,1.0), Color::rgb(80,200,255)),
            MeshVertex::new(Vec3::new(1.5,1.5,0.0), Vec3::Z, Vec2::new(1.0,0.0), Color::rgb(80,200,255)),
            MeshVertex::new(Vec3::new(-1.5,1.5,0.0), Vec3::Z, Vec2::new(0.0,0.0), Color::rgb(80,200,255)),
        ],
        IndexBuffer::from_slice(&[0,1,2,0,2,3]),
    );
    fb.clear(Color::BLACK); depth.clear();
    let mut s = Scene::new();
    s.object(sign, Transform::new(Vec3::new(0.0, 0.0, -2.0), Vec3::ZERO, Vec3::ONE), Material::new(Color::WHITE));
    s.draw(&mut fb, &mut depth, &cam);
    let mut n=0;
    for y in 0..H { for x in 0..W { let c=fb.get_pixel(x,y).unwrap(); if c.r+c.g+c.b>30 { n+=1; } } }
    println!("sign alone nonblack={} / {}", n, W*H);

    Ok(())
}
