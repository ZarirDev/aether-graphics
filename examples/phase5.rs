//! Phase 5 smoke test: Performance Engineering.
//!
//! Demonstrates:
//! - Tiled (cache-friendly) traversal of a framebuffer via `TileIterator`.
//! - Benchmarking with `Timer` / `throughput` (iterations/sec, sec/iter).
//! - Comparing tiled vs. naive full-frame traversal throughput.
//!
//! Writes a PPM built by tiled pass and prints benchmark results.
//!
//! Run with:
//!   cargo run --release --example phase5

use aether::color::{Color, PixelFormat};
use aether::framebuffer::OwnedFramebuffer;
use aether::perf::{throughput, TileIterator};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const WIDTH: usize = 800;
    const HEIGHT: usize = 600;
    const TILE: u32 = 32;

    let mut owned = OwnedFramebuffer::new(WIDTH, HEIGHT, PixelFormat::Argb8888)?;
    let mut fb = owned.as_framebuffer_mut();
    fb.clear(Color::BLACK);

    // --- Tiled fill: traverse the framebuffer tile-by-tile for cache locality.
    // Each tile gets a color based on its position (checkerboard-ish), drawn
    // row-major within the tile.
    let mut tiles = Vec::new();
    let mut it = TileIterator::new(WIDTH, HEIGHT, TILE);
    while let Some(tile) = it.next_tile() {
        tiles.push(tile);
        // Fill the tile's visible region.
        for ty in tile.y_range() {
            let y = ty as usize;
            if y >= HEIGHT {
                continue;
            }
            for tx in tile.x_range() {
                let x = tx as usize;
                if x >= WIDTH {
                    continue;
                }
                // Checkerboard per tile: dark vs light blue by tile parity.
                let parity = ((tile.x / TILE as i32) + (tile.y / TILE as i32)) % 2;
                let color = if parity == 0 {
                    Color::rgb(20, 20, 60)
                } else {
                    Color::rgb(40, 40, 90)
                };
                fb.set_pixel(x, y, color);
            }
        }
    }
    println!("Filled {WIDTH}x{HEIGHT} in {} tiles", tiles.len());

    // --- Benchmark: naive row-major traversal vs. tiled traversal ---
    //
    // Fairness notes:
    // - Both loops write the same pixels with the same work. The tiled loop uses
    //   `Tile::clamped_ranges` so it does NOT add per-pixel bounds checks (the
    //   naive loop indexes a slice directly and has none either). This isolates
    //   the effect of traversal order from artifacts like redundant bounds
    //   checks or iterator overhead.
    // - Results depend heavily on build mode and memory layout. Debug builds are
    //   dominated by bounds checks / no optimization and produce meaningless
    //   relative numbers; run with `--release` for a meaningful comparison.
    // - For a tight, stride-free framebuffer naive row-major is often as fast as
    //   or faster than tiled (no per-tile state to reuse). Tiling's benefit
    //   appears with padded/hardware strides or per-tile working state.
    let debug = cfg!(debug_assertions);
    if debug {
        println!("WARNING: debug build — timings are dominated by bounds checks and");
        println!("         no optimization and are NOT representative. Re-run with:");
        println!("           cargo run --release --example phase5");
        println!();
    }

    let (ips_naive, per_naive) = throughput(100, || {
        let mut sum = 0u64;
        for y in 0..HEIGHT {
            // One bounds check per row (row_mut returns None if y out of range,
            // which it isn't here), then contiguous per-pixel writes.
            let Some(row) = fb.row_mut(y) else { continue };
            for x in 0..WIDTH {
                row[x] = (x as u32) << 16 | (y as u32);
                sum = sum.wrapping_add(1);
            }
        }
        std::hint::black_box(sum);
    });

    let (ips_tiled, per_tiled) = throughput(100, || {
        let mut sum = 0u64;
        let mut it = TileIterator::new(WIDTH, HEIGHT, TILE);
        while let Some(tile) = it.next_tile() {
            let (xr, yr) = tile.clamped_ranges(WIDTH, HEIGHT).unwrap();
            for y in yr {
                let Some(row) = fb.row_mut(y as usize) else { continue };
                for x in xr.clone() {
                    // x is clamped in-range, so direct index is safe.
                    row[x as usize] = (x as u32) << 16 | (y as u32);
                    sum = sum.wrapping_add(1);
                }
            }
        }
        std::hint::black_box(sum);
    });

    let naive_us = per_naive * 1e6;
    let tiled_us = per_tiled * 1e6;
    // Ratio > 1 means tiled takes longer than naive (naive is faster);
    // ratio < 1 means tiled is faster. Named clearly to avoid ambiguity.
    let tiled_over_naive = per_tiled / per_naive;
    let winner = if tiled_over_naive < 1.0 {
        "tiled"
    } else {
        "naive"
    };
    println!("Naive traversal: {ips_naive:.0} iters/s  ({naive_us:.1} us/iter)");
    println!("Tiled traversal: {ips_tiled:.0} iters/s  ({tiled_us:.1} us/iter)");
    println!(
        "Tiled/naive time ratio: {tiled_over_naive:.2}x  (lower is better; faster method: {winner})"
    );

    let out_path = "out/phase5_test.ppm";
    aether::output::ppm::save_ppm(&fb, out_path)?;
    println!("Wrote {WIDTH}x{HEIGHT} frame to {out_path}");

    Ok(())
}
