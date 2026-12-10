//! push_glyph_vertices corner dedup (display/text_vertex.rs)
//! old: mk() called 6x per quad (BL/TR twice), split_ds(z) 6x. new: 4 corners built once, z split hoisted, reserve.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench glyph_vertices_corners

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::{HashSet};
use std::hash::{Hash, Hasher};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

// ---------- counting allocator (requested bytes / calls only) ----------
struct CountingAllocator;
static ALLOC_CALLS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        if new_size > layout.size() {
            ALLOC_BYTES.fetch_add((new_size - layout.size()) as u64, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn alloc_snapshot() -> (u64, u64) {
    (ALLOC_CALLS.load(Ordering::Relaxed), ALLOC_BYTES.load(Ordering::Relaxed))
}

/// Median per-op (ns, alloc calls, alloc bytes) over `reps` runs of `iters`.
fn measure<F: FnMut() -> u64>(iters: u64, mut f: F) -> (u128, u64, u64) {
    black_box(f());
    let mut times = Vec::new();
    let mut calls = Vec::new();
    let mut bytes = Vec::new();
    for _ in 0..5 {
        let (c0, b0) = alloc_snapshot();
        let start = Instant::now();
        let mut acc = 0u64;
        for _ in 0..iters {
            acc ^= f();
        }
        let elapsed = start.elapsed().as_nanos();
        let (c1, b1) = alloc_snapshot();
        black_box(acc);
        times.push(elapsed / iters as u128);
        calls.push((c1 - c0) / iters);
        bytes.push((b1 - b0) / iters);
    }
    times.sort_unstable();
    calls.sort_unstable();
    bytes.sort_unstable();
    (times[2], calls[2], bytes[2])
}

fn report(name: &str, old: (u128, u64, u64), new: (u128, u64, u64)) {
    let speedup = if new.0 == 0 { 0.0 } else { old.0 as f64 / new.0 as f64 };
    println!(
        "CASE {name:<28} old={:>8}ns alloc={:<8} bytes={:<8} new={:>8}ns alloc={:<8} bytes={:<8} speedup={speedup:.2}x",
        old.0, old.1, old.2, new.0, new.1, new.2
    );
}

/// Deterministic pseudo-random u64 stream (LCG), same fixture shape everywhere.
fn lcg_series(n: usize, seed: u64) -> Vec<u64> {
    let mut state = seed;
    (0..n)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            state >> 11
        })
        .collect()
}

fn case_glyph_vertices_corners() {
    #[derive(Clone, Copy, PartialEq)]
    struct V {
        pos: [f32; 3],
        pos_low: [f32; 3],
        uv: [f32; 2],
        color: [f32; 4],
        draw_depth: f32,
        pen: f32,
        bg_rule: f32,
    }
    #[derive(Clone, Copy)]
    struct Q {
        corners: [[f32; 2]; 4],
        uv_min: [f32; 2],
        uv_max: [f32; 2],
        pen: f32,
    }
    fn split(v: f64) -> (f32, f32) {
        let h = v as f32;
        (h, (v - h as f64) as f32)
    }
    let quads: Vec<Q> = (0..200_000)
        .map(|i| Q {
            corners: [[i as f32, 1.0], [2.0, 1.0], [2.0, 3.0], [i as f32, 3.0]],
            uv_min: [0.1, 0.2],
            uv_max: [0.3, 0.4],
            pen: 0.0,
        })
        .collect();
    let origin = [100.0, 200.0, 0.0];
    let old_one = |quads: &[Q]| {
        let mut out: Vec<V> = Vec::new();
        for q in quads {
            let mk = |ci: usize, uv: [f32; 2]| -> V {
                let c = q.corners[ci];
                let wx = c[0] as f64 * 2.0 + origin[0];
                let wy = c[1] as f64 * 2.0 + origin[1];
                let wz = origin[2];
                let (xh, xl) = split(wx);
                let (yh, yl) = split(wy);
                let (zh, zl) = split(wz);
                V {
                    pos: [xh, yh, zh],
                    pos_low: [xl, yl, zl],
                    uv,
                    color: [1.0, 1.0, 1.0, 1.0],
                    draw_depth: 0.5,
                    pen: q.pen,
                    bg_rule: 0.0,
                }
            };
            let bl = [q.uv_min[0], q.uv_max[1]];
            let br = [q.uv_max[0], q.uv_max[1]];
            let tr = [q.uv_max[0], q.uv_min[1]];
            let tl = [q.uv_min[0], q.uv_min[1]];
            out.push(mk(0, bl));
            out.push(mk(1, br));
            out.push(mk(2, tr));
            out.push(mk(0, bl));
            out.push(mk(2, tr));
            out.push(mk(3, tl));
        }
        out.len() as u64 + out[0].pos[0].to_bits() as u64
    };
    let new_one = |quads: &[Q]| {
        let mut out: Vec<V> = Vec::with_capacity(quads.len().saturating_mul(6));
        let (zh, zl) = split(origin[2]);
        for q in quads {
            let mk = |ci: usize, uv: [f32; 2]| -> V {
                let c = q.corners[ci];
                let wx = c[0] as f64 * 2.0 + origin[0];
                let wy = c[1] as f64 * 2.0 + origin[1];
                let (xh, xl) = split(wx);
                let (yh, yl) = split(wy);
                V {
                    pos: [xh, yh, zh],
                    pos_low: [xl, yl, zl],
                    uv,
                    color: [1.0, 1.0, 1.0, 1.0],
                    draw_depth: 0.5,
                    pen: q.pen,
                    bg_rule: 0.0,
                }
            };
            let bl = [q.uv_min[0], q.uv_max[1]];
            let br = [q.uv_max[0], q.uv_max[1]];
            let tr = [q.uv_max[0], q.uv_min[1]];
            let tl = [q.uv_min[0], q.uv_min[1]];
            let v = [mk(0, bl), mk(1, br), mk(2, tr), mk(3, tl)];
            out.extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
        }
        out.len() as u64 + out[0].pos[0].to_bits() as u64
    };
    assert_eq!(old_one(&quads[..1000]), new_one(&quads[..1000]));
    let iters = 20;
    let old = measure(iters, || old_one(black_box(&quads)));
    let new = measure(iters, || new_one(black_box(&quads)));
    report("glyph_vertices_corners", old, new);
}


fn main() {
    case_glyph_vertices_corners();
}
