use aether::color::{Color, PixelFormat};
use aether::depth::DepthBuffer;
use aether::framebuffer::OwnedFramebuffer;
use aether::math::Vec3;
use aether::mesh::{Camera, Material, Mesh, Scene, Transform};
use aether::texture::Texture;

fn checker_texture(size: u32, squares: u32) -> Texture {
    let mut pixels = Vec::new();
    let cell = size / squares;
    for y in 0..size {
        for x in 0..size {
            let parity = ((x / cell) + (y / cell)) % 2;
            pixels.push(if parity == 0 { Color::rgb(230, 230, 230) } else { Color::rgb(50, 50, 50) });
        }
    }
    Texture::new(size as usize, size as usize, pixels).unwrap()
}

fn main() {
    let w = 400; let h = 300;
    let checker = checker_texture(64, 8);
    let cam = Camera::new(Vec3::new(0.0, 9.0, 14.0), Vec3::new(0.0, 1.0, 0.0), Vec3::Y, 60.0_f32.to_radians(), 0.1, 200.0);
    let cube = Mesh::cube(2.0);
    let ct = Transform::new(Vec3::new(-3.0, 1.0, 0.0), Vec3::new(0.4, 0.9, 0.2), Vec3::ONE);
    let cm = Material::with_texture(Color::WHITE, checker.clone());
    let mut owned = OwnedFramebuffer::new(w, h, PixelFormat::Argb8888).unwrap();
    let mut fb = owned.as_framebuffer_mut();
    let mut depth = DepthBuffer::new(w, h).unwrap();

    // cube alone: mask + depth
    fb.clear(Color::BLACK); depth.clear();
    let mut cs = Scene::new();
    cs.object(cube.clone(), ct, cm.clone());
    cs.draw(&mut fb, &mut depth, &cam);
    let mut cmask = vec![false; w*h]; let mut cdepth = vec![f32::INFINITY; w*h];
    for y in 0..h { for x in 0..w { let c=fb.get_pixel(x,y).unwrap(); if c.r+c.g+c.b>30 { cmask[y*w+x]=true; cdepth[y*w+x]=depth.depth(x,y).unwrap(); } } }

    // ground alone: depth
    fb.clear(Color::BLACK); depth.clear();
    let mut gs = Scene::new();
    gs.object(Mesh::plane(22.0), Transform::translation(Vec3::ZERO), Material::new(Color::rgb(35,35,45)));
    gs.draw(&mut fb, &mut depth, &cam);
    let gdepth: Vec<f32> = (0..w*h).map(|i| depth.depth(i%w, i/w).unwrap()).collect();

    // print a few cube pixel depths
    let mut n=0;
    for i in 0..w*h { if cmask[i] && n<6 { println!("cubepix({},{}) gdepth={:.4} cdepth={:.4}", i%w, i/w, gdepth[i], cdepth[i]); n+=1; } }

    // Combined ground-then-cube: at cube pixels, is cube color visible?
    fb.clear(Color::BLACK); depth.clear();
    let mut both = Scene::new();
    both.object(Mesh::plane(22.0), Transform::translation(Vec3::ZERO), Material::new(Color::rgb(35,35,45)));
    both.object(cube.clone(), ct, cm.clone());
    both.draw(&mut fb, &mut depth, &cam);
    let mut cube_visible=0; let mut ground_wins=0;
    for y in 0..h { for x in 0..w { if cmask[y*w+x] { let c=fb.get_pixel(x,y).unwrap(); let is_ground=(c.r as i32-35).abs()<4&&(c.g as i32-35).abs()<4&&(c.b as i32-45).abs()<4; if !is_ground && c.r+c.g+c.b>30 { cube_visible+=1 } else if is_ground { ground_wins+=1 } } } }
    println!("combined: cube_visible={cube_visible} ground_wins_at_cube_px={ground_wins} total_cube_px={}", cmask.iter().filter(|&&v|v).count());
}
