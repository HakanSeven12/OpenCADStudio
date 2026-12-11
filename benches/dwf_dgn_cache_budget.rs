//! vector sheet/raster caches budgeted (media/vector/mod.rs)
//! old: unbounded HashMaps retain every sheet (full parsed geometry) and
//! every DWF raster at every size forever. new: BudgetedRasterCache (64MiB).
//!
//! Measurement: inserts the same entries into an unbounded HashMap (old)
//! and a BudgetedRasterCache (new), asserting the new
//! side stays within budget. Retained figures are payload sums / the
//! cache byte accounting, not live process bytes. Prints median
//! nanoseconds per operation plus allocation calls and bytes.
//!
//! Run: cargo bench --bench dwf_dgn_cache_budget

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

fn case_dwf_dgn_cache_budget() {
    use ocs_model::media::pdf_source::BudgetedRasterCache;
    use std::sync::Arc;
    let budget = 8 * 1024 * 1024;
    let old_one = || {
        let mut cache: std::collections::HashMap<(String, String), Option<Arc<Vec<u8>>>> =
            std::collections::HashMap::new();
        for i in 0..100 {
            cache.insert(
                (format!("file_{i}.dwf"), format!("sheet_{i}")),
                Some(Arc::new(vec![0u8; 1024 * 1024])),
            );
        }
        cache.values().flatten().map(|v| v.len()).sum::<usize>() as u64
    };
    let new_one = || {
        let mut cache: BudgetedRasterCache<(String, String), Option<Arc<Vec<u8>>>> =
            BudgetedRasterCache::new();
        for i in 0..100 {
            let value: Option<Arc<Vec<u8>>> = Some(Arc::new(vec![0u8; 1024 * 1024]));
            let cost = value.as_ref().map_or(0, |v| v.len());
            cache.insert_with_budget(
                (format!("file_{i}.dwf"), format!("sheet_{i}")),
                value,
                cost,
                budget.max(cost),
            );
        }
        cache.bytes as u64
    };
    let retained_old = old_one();
    let retained_new = new_one();
    assert!(retained_new <= budget as u64 + 1024 * 1024, "retained {retained_new}");
    let iters = 5;
    let old = measure(iters, || old_one());
    let new = measure(iters, || new_one());
    println!("CASE dwf_dgn_cache_budget retained_old={retained_old} retained_new={retained_new}");
    report("dwf_dgn_cache_budget", old, new);
}


fn main() {
    case_dwf_dgn_cache_budget();
}
