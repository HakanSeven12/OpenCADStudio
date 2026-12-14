//! preview transform identity (display/wire_model.rs)
//! old: Arc::make_mut deep-clones WireGeom even for delta=0/factor=1.
//! new: identity early-return keeps the shared Arc; tangents mutated in place.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench preview_transform_identity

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

fn case_preview_transform_identity() {
    use std::sync::Arc;
    let geom = Arc::new(vec![[1.5f64, 2.5, 3.5]; 10_000]);
    let tangents: Vec<Vec<[f64; 3]>> = (0..50).map(|_| vec![[1.0, 0.0, 0.0]; 200]).collect();
    let old_one = |geom: &Arc<Vec<[f64; 3]>>, tangents: &[Vec<[f64; 3]>]| {
        let mut g = geom.clone();
        Arc::make_mut(&mut g).iter_mut().for_each(|p| {
            p[0] += 0.0;
            p[1] += 0.0;
            p[2] += 0.0;
        });
        // WireModel::clone already cloned the tangent Vec; the old code then
        // discarded it and collected a fresh transformed Vec from `self`.
        let cloned = tangents.to_vec();
        let tg: Vec<Vec<[f64; 3]>> = cloned
            .iter()
            .map(|t| {
                let mut v = t.clone();
                v.iter_mut().for_each(|p| p[0] += 0.0);
                v
            })
            .collect();
        g.len() as u64 + g[0][0].to_bits() + tg.first().map_or(0, |t| t[0][0].to_bits())
    };
    let new_one = |geom: &Arc<Vec<[f64; 3]>>, tangents: &[Vec<[f64; 3]>]| {
        let g = geom.clone(); // identity: shared geom kept as-is
        let mut tg = tangents.to_vec();
        for t in &mut tg {
            t.iter_mut().for_each(|p| p[0] += 0.0);
        }
        g.len() as u64 + g[0][0].to_bits() + tg.first().map_or(0, |t| t[0][0].to_bits())
    };
    assert_eq!(old_one(&geom, &tangents), new_one(&geom, &tangents));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&geom), black_box(&tangents)));
    let new = measure(iters, || new_one(black_box(&geom), black_box(&tangents)));
    report("preview_transform_identity", old, new);
}


fn main() {
    case_preview_transform_identity();
}
