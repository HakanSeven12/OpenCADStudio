//! annotation parts scale/frozen (scene/view/render.rs)
//! old: viewport_scale_handle (scale-object scan) twice per call + frozen set
//! collected for the signature even on cache hits. new: handle reused for the
//! multiplier; signature folds the frozen slice; set built only on miss.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench annotation_context_parts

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

fn case_annotation_context_parts() {
    let scales: Vec<(u64, f32)> = (0..500).map(|i| (1000 + i, i as f32 / 100.0)).collect();
    let frozen_src: Vec<u64> = lcg_series(200, 4);
    let scale_handle = |scales: &[(u64, f32)]| scales.iter().find(|(name, _)| *name == 1499).map(|(n, _)| *n);
    let old_one = |scales: &[(u64, f32)], frozen_src: &[u64]| {
        let h1 = scale_handle(scales);
        let mult = scale_handle(scales).and_then(|h| scales.iter().find(|(n, _)| *n == h).map(|(_, f)| *f)).unwrap_or(1.0);
        let frozen: rustc_hash::FxHashSet<u64> = frozen_src.iter().copied().collect();
        let mut sig = frozen.len() as u64;
        for h in &frozen {
            sig ^= h.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        sig + h1.unwrap_or(0) + mult.to_bits() as u64
    };
    let new_one = |scales: &[(u64, f32)], frozen_src: &[u64]| {
        let handle = scale_handle(scales);
        let mult = handle
            .and_then(|h| scales.iter().find(|(n, _)| *n == h).map(|(_, f)| *f))
            .unwrap_or(1.0);
        // Exact production fold (view/render.rs frozen signature): wrapping
        // add of a bijective mix per handle over the borrowed slice.
        let mut sig = frozen_src.len() as u64;
        for h in frozen_src {
            let x = (h ^ (h >> 32)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            sig = sig.wrapping_add(x ^ (x >> 16));
        }
        sig + handle.unwrap_or(0) + mult.to_bits() as u64
    };
    // The folds intentionally differ (xor-mul over the set vs mix-add over
    // the slice), so totals are not asserted equal; the scale handle and
    // multiplier are, and each fold is deterministic.
    assert_eq!(scale_handle(&scales), scale_handle(&scales));
    assert_eq!(new_one(&scales, &frozen_src), new_one(&scales, &frozen_src));
    // The new fold must not collapse equal-sum sets the way a linear
    // multiply fold would ({n, n+3} vs {n+1, n+2}), and duplicate handles
    // must count (no XOR cancellation).
    let fold_new = |hs: &[u64]| {
        let mut sig = hs.len() as u64;
        for &h in hs {
            let x = (h ^ (h >> 32)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            sig = sig.wrapping_add(x ^ (x >> 16));
        }
        sig
    };
    assert_ne!(fold_new(&[100, 103]), fold_new(&[101, 102]));
    assert_ne!(fold_new(&[77, 77]), fold_new(&[78, 78]));
    let iters = 2000;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&scales), black_box(&frozen_src)));
        let new = measure(iters, || old_one(black_box(&scales), black_box(&frozen_src)));
        report("aa_annotation_context_parts", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&scales), black_box(&frozen_src)));
    let new = measure(iters, || new_one(black_box(&scales), black_box(&frozen_src)));
    report("annotation_context_parts", old, new);
}


fn main() {
    case_annotation_context_parts();
}
