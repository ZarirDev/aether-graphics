//! 2D software rasterization: lines and triangles.
//!
//! All operations work directly on a [`Framebuffer`](crate::framebuffer::Framebuffer)
//! and are `#![no_std]`-compatible. Lines use Bresenham's algorithm; triangles
//! use edge-function bounding-box traversal with linear barycentric color
//! interpolation. Nothing is drawn outside the framebuffer bounds (screen-space
//! clipping via per-pixel bounds checks).

use crate::color::Color;
use crate::framebuffer::Framebuffer;
use crate::math::Vec2;

/// A 2D vertex with a position and a color.
#[derive(Debug, Clone, Copy)]
pub struct Vertex2D {
    /// Position in framebuffer pixel space.
    pub position: Vec2,
    /// Vertex color.
    pub color: Color,
}

/// A screen-space integer point.
#[derive(Debug, Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    #[inline]
    const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Draws a line from `(x0, y0)` to `(x1, y1)` using Bresenham's algorithm.
///
/// Works for all slopes and directions. Pixels outside the framebuffer bounds
/// are skipped (screen-space clipping).
pub fn draw_line(fb: &mut Framebuffer<'_>, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
    let packed = color.pack(fb.format());

    let mut x0 = x0;
    let mut y0 = y0;
    let dx = (x1 - x0).abs();
    let dy = (y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx - dy;

    loop {
        write_pixel(fb, x0, y0, packed);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 > -dy {
            err -= dy;
            x0 += sx;
        }
        if e2 < dx {
            err += dx;
            y0 += sy;
        }
    }
}

/// Draws a filled triangle with per-vertex colors interpolated across its face.
///
/// Uses edge-function bounding-box traversal with linear barycentric
/// interpolation (no perspective divide — appropriate for 2D screen space).
/// Pixels outside the framebuffer bounds are skipped.
pub fn draw_triangle(
    fb: &mut Framebuffer<'_>,
    v0: &Vertex2D,
    v1: &Vertex2D,
    v2: &Vertex2D,
) {
    // Round vertex positions to screen-space integer coordinates.
    let p0 = Point::new(v0.position.x as i32, v0.position.y as i32);
    let p1 = Point::new(v1.position.x as i32, v1.position.y as i32);
    let p2 = Point::new(v2.position.x as i32, v2.position.y as i32);

    // Bounding box of the triangle, clamped to the framebuffer.
    let width = fb.width() as i32;
    let height = fb.height() as i32;
    let min_x = p0.x.min(p1.x).min(p2.x).clamp(0, width - 1);
    let max_x = p0.x.max(p1.x).max(p2.x).clamp(0, width - 1);
    let min_y = p0.y.min(p1.y).min(p2.y).clamp(0, height - 1);
    let max_y = p0.y.max(p1.y).max(p2.y).clamp(0, height - 1);

    // Twice the signed triangle area, computed from edge functions.
    let e01_p2 = edge(p0, p1, p2);
    if e01_p2 == 0 {
        return; // Degenerate triangle
    }

    let format = fb.format();

    for y in min_y..=max_y {
        let row = match fb.row_mut(y as usize) {
            Some(r) => r,
            None => continue,
        };
        for x in min_x..=max_x {
            let w0 = edge(p0, p1, Point::new(x, y));
            let w1 = edge(p1, p2, Point::new(x, y));
            let w2 = edge(p2, p0, Point::new(x, y));

            // Barycentric coordinates: each edge function gives the weight for
            // the opposite vertex. Dividing by signed area handles both CW and
            // CCW winding consistently.
            let area_f = e01_p2 as f32;
            let b0 = w1 as f32 / area_f; // opposite edge (p1, p2) -> vertex 0
            let b1 = w2 as f32 / area_f; // opposite edge (p2, p0) -> vertex 1
            let b2 = w0 as f32 / area_f; // opposite edge (p0, p1) -> vertex 2

            if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                continue; // Outside the triangle
            }

            // Linear barycentric color interpolation (no perspective divide).
            let r = (b0 * v0.color.r as f32 + b1 * v1.color.r as f32 + b2 * v2.color.r as f32)
                .clamp(0.0, 255.0) as u8;
            let g = (b0 * v0.color.g as f32 + b1 * v1.color.g as f32 + b2 * v2.color.g as f32)
                .clamp(0.0, 255.0) as u8;
            let b = (b0 * v0.color.b as f32 + b1 * v1.color.b as f32 + b2 * v2.color.b as f32)
                .clamp(0.0, 255.0) as u8;
            let a = (b0 * v0.color.a as f32 + b1 * v1.color.a as f32 + b2 * v2.color.a as f32)
                .clamp(0.0, 255.0) as u8;

            let color = Color::rgba(r, g, b, a);
            row[x as usize] = color.pack(format);
        }
    }
}

/// Twice the signed area of the triangle `(a, b, p)` using the 2D cross
/// product (edge function). Positive means `p` is to the left of `a->b`
/// (with screen Y pointing down).
#[inline]
fn edge(a: Point, b: Point, p: Point) -> i32 {
    (p.x - a.x) * (b.y - a.y) - (p.y - a.y) * (b.x - a.x)
}

/// Writes a packed pixel if `(x, y)` is inside the framebuffer bounds.
#[inline]
fn write_pixel(fb: &mut Framebuffer<'_>, x: i32, y: i32, packed: u32) {
    if x >= 0 && y >= 0 {
        // `set_pixel_packed` performs its own bounds check against width/height.
        fb.set_pixel_packed(x as usize, y as usize, packed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::PixelFormat;

    #[test]
    fn draw_line_horizontal() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Argb8888).unwrap();
        draw_line(&mut fb, 0, 0, 3, 0, Color::RED);
        let packed = Color::RED.pack(PixelFormat::Argb8888);
        assert_eq!(backing[0], packed);
        assert_eq!(backing[1], packed);
        assert_eq!(backing[2], packed);
        assert_eq!(backing[3], packed);
    }

    #[test]
    fn draw_line_vertical() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Argb8888).unwrap();
        draw_line(&mut fb, 2, 0, 2, 3, Color::GREEN);
        let packed = Color::GREEN.pack(PixelFormat::Argb8888);
        assert_eq!(backing[2], packed);
        assert_eq!(backing[6], packed);
        assert_eq!(backing[10], packed);
        assert_eq!(backing[14], packed);
    }

    #[test]
    fn draw_line_diagonal() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Argb8888).unwrap();
        draw_line(&mut fb, 0, 0, 3, 3, Color::BLUE);
        let packed = Color::BLUE.pack(PixelFormat::Argb8888);
        assert_eq!(backing[0], packed);   // (0,0)
        assert_eq!(backing[5], packed);   // (1,1)
        assert_eq!(backing[10], packed);  // (2,2)
        assert_eq!(backing[15], packed);  // (3,3)
    }

    #[test]
    fn draw_line_out_of_bounds_is_skipped() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Argb8888).unwrap();
        // Line entirely outside the framebuffer — should not panic or write.
        draw_line(&mut fb, -10, -10, -5, -5, Color::RED);
        // Line partially outside — only in-bounds pixels written.
        draw_line(&mut fb, -1, 0, 5, 0, Color::RED);
        let packed = Color::RED.pack(PixelFormat::Argb8888);
        assert_eq!(backing[0], packed); // (0,0) is in bounds
        assert_eq!(backing[1], packed); // (1,0) is in bounds
        assert_eq!(backing[2], packed); // (2,0) is in bounds
        assert_eq!(backing[3], packed); // (3,0) is in bounds
    }

    #[test]
    fn draw_triangle_fills() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Argb8888).unwrap();
        let red = Color::RED;
        let v0 = Vertex2D {
            position: Vec2::new(0.0, 0.0),
            color: red,
        };
        let v1 = Vertex2D {
            position: Vec2::new(3.0, 0.0),
            color: red,
        };
        let v2 = Vertex2D {
            position: Vec2::new(0.0, 3.0),
            color: red,
        };
        draw_triangle(&mut fb, &v0, &v1, &v2);

        let packed = red.pack(PixelFormat::Argb8888);
        // All 10 pixels of the right triangle should be red.
        assert_eq!(backing[0], packed);  // (0,0)
        assert_eq!(backing[1], packed);  // (1,0)
        assert_eq!(backing[2], packed);  // (2,0)
        assert_eq!(backing[3], packed);  // (3,0)
        assert_eq!(backing[4], packed);  // (0,1)
        assert_eq!(backing[5], packed);  // (1,1)
        assert_eq!(backing[6], packed);  // (2,1)
        assert_eq!(backing[8], packed);  // (0,2)
        assert_eq!(backing[9], packed);  // (1,2)
        assert_eq!(backing[12], packed); // (0,3)
    }

    #[test]
    fn draw_triangle_interpolates_color() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Argb8888).unwrap();
        let v0 = Vertex2D {
            position: Vec2::new(0.0, 0.0),
            color: Color::rgba(255, 0, 0, 255),
        };
        let v1 = Vertex2D {
            position: Vec2::new(2.0, 0.0),
            color: Color::rgba(0, 255, 0, 255),
        };
        let v2 = Vertex2D {
            position: Vec2::new(0.0, 2.0),
            color: Color::rgba(0, 0, 255, 255),
        };
        draw_triangle(&mut fb, &v0, &v1, &v2);

        // Pixel (1,1) is the midpoint of v1 (2,0) and v2 (0,2), so its
        // barycentric coordinate is (0.0, 0.5, 0.5) → color ≈ (0, 127, 127, 255).
        let center = fb.get_pixel(1, 1).unwrap();
        assert_eq!(center.r, 0);
        assert_eq!(center.g, 127);
        assert_eq!(center.b, 127);
        assert_eq!(center.a, 255);
    }

    #[test]
    fn draw_triangle_clips_to_bounds() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Argb8888).unwrap();
        let red = Color::RED;
        // Triangle extending well beyond the 4x4 framebuffer.
        let v0 = Vertex2D {
            position: Vec2::new(-5.0, -5.0),
            color: red,
        };
        let v1 = Vertex2D {
            position: Vec2::new(10.0, -5.0),
            color: red,
        };
        let v2 = Vertex2D {
            position: Vec2::new(-5.0, 10.0),
            color: red,
        };
        draw_triangle(&mut fb, &v0, &v1, &v2);

        let packed = red.pack(PixelFormat::Argb8888);
        // All pixels except (3,3) — beyond the hypotenuse — are red.
        for y in 0..4 {
            for x in 0..4 {
                if x == 3 && y == 3 {
                    assert_eq!(backing[y * 4 + x], 0, "pixel ({x},{y}) should be outside");
                } else {
                    assert_eq!(backing[y * 4 + x], packed, "pixel ({x},{y}) should be red");
                }
            }
        }
    }

    #[test]
    fn draw_triangle_degenerate_is_skipped() {
        let mut backing = [0u32; 16];
        let mut fb = Framebuffer::from_slice(&mut backing, 4, 4, 4, PixelFormat::Argb8888).unwrap();
        let red = Color::RED;
        // All three vertices collinear — zero area, nothing drawn.
        let v0 = Vertex2D {
            position: Vec2::new(0.0, 0.0),
            color: red,
        };
        let v1 = Vertex2D {
            position: Vec2::new(1.0, 1.0),
            color: red,
        };
        let v2 = Vertex2D {
            position: Vec2::new(2.0, 2.0),
            color: red,
        };
        draw_triangle(&mut fb, &v0, &v1, &v2);
        assert!(backing.iter().all(|&p| p == 0));
    }

    #[test]
    fn draw_triangle_interpolates_each_corner_color() {
        let mut backing = [0u32; 20 * 20];
        let mut fb =
            Framebuffer::from_slice(&mut backing, 20, 20, 20, PixelFormat::Argb8888).unwrap();
        let v0 = Vertex2D {
            position: Vec2::new(2.0, 2.0),
            color: Color::RED,
        };
        let v1 = Vertex2D {
            position: Vec2::new(18.0, 4.0),
            color: Color::GREEN,
        };
        let v2 = Vertex2D {
            position: Vec2::new(5.0, 18.0),
            color: Color::BLUE,
        };
        draw_triangle(&mut fb, &v0, &v1, &v2);

        assert_eq!(fb.get_pixel(2, 2), Some(Color::RED));
        assert_eq!(fb.get_pixel(18, 4), Some(Color::GREEN));
        assert_eq!(fb.get_pixel(5, 18), Some(Color::BLUE));
    }
}
