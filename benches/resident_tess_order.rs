//! resident patch tess_order (scene/resident_wires.rs)
//! old: clone deltas + sort_by_key probing maps per comparison key extraction.
//! new: decorate once (Reverse(len), original index) + sort_unstable_by_key.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench resident_tess_order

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

fn case_resident_tess_order() {
    let deltas: Vec<(u64, u8)> =
        lcg_series(5000, 5).into_iter().map(|h| (h % 100_000, (h % 3) as u8)).collect();
    let ranges: std::collections::HashMap<u64, (usize, usize)> =
        deltas.iter().map(|(h, _)| (*h, (0usize, (*h % 997) as usize))).collect();
    let vacant: std::collections::HashMap<u64, (usize, usize)> = std::collections::HashMap::new();
    let len_of = |h: &u64, ranges: &std::collections::HashMap<u64, (usize, usize)>| {
        ranges.get(h).or_else(|| vacant.get(h)).map_or(0, |&(_, len)| len)
    };
    let old_one = |deltas: &[(u64, u8)], ranges: &std::collections::HashMap<u64, (usize, usize)>| {
        let mut tess_order: Vec<(u64, u8)> = deltas.to_vec();
        tess_order.sort_by_key(|(h, _)| std::cmp::Reverse(len_of(h, ranges)));
        tess_order.iter().map(|(h, _)| *h).sum::<u64>()
    };
    let new_one = |deltas: &[(u64, u8)], ranges: &std::collections::HashMap<u64, (usize, usize)>| {
        let mut decorated: Vec<(std::cmp::Reverse<usize>, usize, u64, u8)> = deltas
            .iter()
            .enumerate()
            .map(|(i, (h, k))| (std::cmp::Reverse(len_of(h, ranges)), i, *h, *k))
            .collect();
        decorated.sort_unstable_by_key(|d| (d.0, d.1));
        decorated.iter().map(|d| d.2).sum::<u64>()
    };
    // Order equality (sum alone is order-blind): compare full sequences.
    let mut a: Vec<(u64, u8)> = deltas.clone();
    a.sort_by_key(|(h, _)| std::cmp::Reverse(len_of(h, &ranges)));
    let mut decorated: Vec<(std::cmp::Reverse<usize>, usize, u64, u8)> = deltas
        .iter()
        .enumerate()
        .map(|(i, (h, k))| (std::cmp::Reverse(len_of(h, &ranges)), i, *h, *k))
        .collect();
    decorated.sort_unstable_by_key(|d| (d.0, d.1));
    let b: Vec<(u64, u8)> = decorated.into_iter().map(|d| (d.2, d.3)).collect();
    assert_eq!(a, b);
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&deltas), black_box(&ranges)));
    let new = measure(iters, || new_one(black_box(&deltas), black_box(&ranges)));
    report("resident_tess_order", old, new);
}


fn main() {
    case_resident_tess_order();
}
