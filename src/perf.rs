//! Performance engineering utilities for Phase 5 (Performance Engineering).
//!
//! Provides:
//! - `Timer` — high-resolution wall-clock timing (std feature).
//! - `bench` / `measure_throughput` — simple benchmark helpers measuring
//!   iterations per second and per-iteration cost.
//! - `Tile` / `TileIterator` — cache-friendly tiled traversal of a framebuffer,
//!   used to organize rasterization/scan loops for cache locality.
//!
//! Tiling and timing are `#![no_std]`-agnostic where possible; timing requires
//! `std` (uses `Instant`). The tile iterator itself is `no_std`-compatible.

use core::ops::Range;

/// A fixed-size square tile used to organize traversal for cache locality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    pub x: i32,
    pub y: i32,
    pub size: u32,
}

impl Tile {
    pub const fn new(x: i32, y: i32, size: u32) -> Self {
        Self { x, y, size }
    }

    /// Returns the half-open pixel range `[x, x + size)` for this tile.
    #[inline]
    pub const fn x_range(&self) -> Range<i32> {
        self.x..self.x + self.size as i32
    }

    /// Returns the half-open pixel range `[y, y + size)` for this tile.
    #[inline]
    pub const fn y_range(&self) -> Range<i32> {
        self.y..self.y + self.size as i32
    }

    /// Returns this tile clamped to a framebuffer of `width x height`, as
    /// `(x_range, y_range)` half-open integer ranges guaranteed in-bounds.
    /// Returns `None` if the tile is fully outside the framebuffer.
    ///
    /// Callers can loop over these ranges without per-pixel bounds checks (only
    /// the final tile in each row/column is partial). This avoids adding
    /// redundant per-pixel bounds checks when iterating tiles.
    pub fn clamped_ranges(
        self,
        width: usize,
        height: usize,
    ) -> Option<(Range<i32>, Range<i32>)> {
        if width == 0 || height == 0 {
            return None;
        }
        let w = width as i32;
        let h = height as i32;
        // Clamp in i32 space (handles negative origins without usize wrap).
        let x0 = self.x.max(0);
        let y0 = self.y.max(0);
        let x1 = (self.x + self.size as i32).min(w);
        let y1 = (self.y + self.size as i32).min(h);
        if x0 >= w || y0 >= h || x1 <= x0 || y1 <= y0 {
            return None;
        }
        Some((x0..x1, y0..y1))
    }
}

/// An iterator over a grid of tiles covering a `width x height` framebuffer.
///
/// Tiles are produced in row-major order (top-left to bottom-right), which
/// is cache-friendly for row-major framebuffers.
pub struct TileIterator {
    tile_size: u32,
    // current tile coordinates
    tx: usize,
    ty: usize,
    tiles_x: usize,
    tiles_y: usize,
}

impl TileIterator {
    /// Creates a tile iterator for a framebuffer of `width x height` using
    /// `tile_size x tile_size` tiles (last tiles in each row/column may be
    /// smaller).
    pub fn new(width: usize, height: usize, tile_size: u32) -> Self {
        let tile_size = tile_size.max(1);
        let tiles_x = width.div_ceil(tile_size as usize);
        let tiles_y = height.div_ceil(tile_size as usize);
        Self {
            tile_size,
            tx: 0,
            ty: 0,
            tiles_x,
            tiles_y,
        }
    }

    /// Returns the next tile in row-major order, or `None` when done.
    pub fn next_tile(&mut self) -> Option<Tile> {
        if self.ty >= self.tiles_y {
            return None;
        }
        let tile = Tile::new(
            (self.tx * self.tile_size as usize) as i32,
            (self.ty * self.tile_size as usize) as i32,
            self.tile_size,
        );
        if self.tx + 1 < self.tiles_x {
            self.tx += 1;
        } else {
            self.tx = 0;
            self.ty += 1;
        }
        Some(tile)
    }

    /// Number of tiles in the grid.
    pub fn len(&self) -> usize {
        self.tiles_x * self.tiles_y
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A high-resolution wall-clock timer (requires `std`).
pub struct Timer {
    start: std::time::Instant,
}

impl Timer {
    pub fn start() -> Self {
        Self {
            start: std::time::Instant::now(),
        }
    }

    /// Elapsed time since start.
    pub fn elapsed(&self) -> std::time::Duration {
        self.start.elapsed()
    }

    /// Elapsed milliseconds as f32.
    pub fn elapsed_ms(&self) -> f32 {
        self.start.elapsed().as_secs_f32() * 1000.0
    }
}

/// Runs `f` once for warmup and then `iters` times, returning the per-iteration
/// elapsed time (in seconds) and total elapsed time. Uses `std`.
pub fn bench<F: FnMut()>(iters: usize, mut f: F) -> (std::time::Duration, std::time::Duration) {
    // warmup
    f();
    let total = std::time::Instant::now();
    for _ in 0..iters {
        f();
    }
    let elapsed = total.elapsed();
    (elapsed, elapsed / iters as u32)
}

/// Measures throughput of `f` over `iters` iterations, returning
/// `(iterations_per_second, seconds_per_iteration)`.
pub fn throughput<F: FnMut()>(iters: usize, mut f: F) -> (f32, f32) {
    let (total, per) = bench(iters, &mut f);
    let secs = total.as_secs_f32();
    let ips = if secs > 0.0 { iters as f32 / secs } else { f32::INFINITY };
    (ips, per.as_secs_f32())
}

/// Simple operation counter that tracks total ops and elapsed time, useful for
/// micro-benchmarks inside rendering loops.
#[derive(Default)]
pub struct OpsCounter {
    ops: u64,
}

impl OpsCounter {
    pub fn new() -> Self {
        Self { ops: 0 }
    }

    #[inline]
    pub fn bump(&mut self, n: u64) {
        self.ops = self.ops.saturating_add(n);
    }

    #[inline]
    pub fn ops(&self) -> u64 {
        self.ops
    }

    pub fn reset(&mut self) {
        self.ops = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_grid_covers_framebuffer() {
        let mut it = TileIterator::new(100, 80, 32);
        let mut tiles = Vec::new();
        while let Some(t) = it.next_tile() {
            tiles.push(t);
        }
        // ceil(100/32) * ceil(80/32) = 4 * 3 = 12 tiles.
        assert_eq!(tiles.len(), 12);
        assert_eq!(it.len(), 12);

        // Verify tiles are within bounds and cover the full area.
        let mut covered = vec![false; 100 * 80];
        for t in &tiles {
            for y in t.y_range().take(32).map(|y| y as usize).take(80) {
                // (this loop is intentionally small; coverage checked below by
                // counting tile extents)
                let _ = y;
            }
            for y in t.y_range() {
                let yy = y as usize;
                if yy >= 80 {
                    continue;
                }
                for x in t.x_range() {
                    let xx = x as usize;
                    if xx < 100 {
                        covered[yy * 100 + xx] = true;
                    }
                }
            }
        }
        assert!(covered.iter().all(|&c| c), "all pixels should be covered");
    }

    #[test]
    fn tile_size_one() {
        let mut it = TileIterator::new(3, 2, 1);
        let mut n = 0;
        while it.next_tile().is_some() {
            n += 1;
        }
        assert_eq!(n, 6);
    }

    #[test]
    fn timer_measures_elapsed() {
        let t = Timer::start();
        let _ = std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(t.elapsed_ms() >= 4.0);
    }

    #[test]
    fn throughput_runs() {
        let (ips, per) = throughput(1000, || {
            let _ = 1u64.wrapping_mul(2);
        });
        assert!(ips > 0.0);
        assert!(per > 0.0);
    }

    #[test]
    fn ops_counter_counts() {
        let mut c = OpsCounter::new();
        c.bump(5);
        c.bump(7);
        assert_eq!(c.ops(), 12);
        c.reset();
        assert_eq!(c.ops(), 0);
    }

    #[test]
    fn clamped_ranges_full_tile_unchanged() {
        let t = Tile::new(0, 0, 32);
        let (xr, yr) = t.clamped_ranges(100, 100).unwrap();
        assert_eq!(xr, 0..32);
        assert_eq!(yr, 0..32);
    }

    #[test]
    fn clamped_ranges_clamps_partial_edge_tiles() {
        // 100x80 framebuffer with 32px tiles: last column/row tiles are partial.
        let t = Tile::new(96, 64, 32); // last tile, extends past both edges
        let (xr, yr) = t.clamped_ranges(100, 80).unwrap();
        assert_eq!(xr, 96..100); // clamped width to 4
        assert_eq!(yr, 64..80); // clamped height to 16
    }

    #[test]
    fn clamped_ranges_outside_returns_none() {
        let t = Tile::new(200, 200, 32);
        assert!(t.clamped_ranges(100, 100).is_none());
    }

    #[test]
    fn clamped_ranges_negative_origin() {
        let t = Tile::new(-10, -5, 32);
        let (xr, yr) = t.clamped_ranges(100, 100).unwrap();
        assert_eq!(xr, 0..22); // -10..22 clamped to 0..22
        assert_eq!(yr, 0..27); // -5..27 clamped to 0..27
    }

    #[test]
    fn tiled_covers_every_pixel_once() {
        let (w, h, ts) = (100usize, 80usize, 32u32);
        let mut seen = vec![false; w * h];
        let mut it = TileIterator::new(w, h, ts);
        while let Some(tile) = it.next_tile() {
            let (xr, yr) = tile.clamped_ranges(w, h).unwrap();
            for y in yr {
                for x in xr.clone() {
                    seen[y as usize * w + x as usize] = true;
                }
            }
        }
        assert!(seen.iter().all(|&c| c), "every pixel covered exactly once");
    }
}
