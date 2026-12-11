//! source registry retention (upstreamed fix)
//! old: every registered source's compressed bytes retained for process life.
//! new: byte-budgeted FIFO eviction with running total (256MiB default in
//! production; scaled to 8MiB here). Metric: retained bytes after 1000
//! registrations of 256KiB each.
//!
//! Metric: retained bytes after 1000 registrations of 256KiB sources;
//! asserts the new side stays within the 8MiB budget. Time and
//! allocation figures are the insert/evict loop cost on both sides
//! (allocations are dominated by the registered payloads themselves).
//! Prints median nanoseconds per operation plus allocation calls and
//! bytes (counting allocator).
//!
//! Run: cargo bench --bench source_registry_retention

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

fn case_source_registry_retention() {
    use std::collections::VecDeque;
    use std::sync::Arc;
    let budget = 8 * 1024 * 1024;
    let old_one = || {
        let mut sources: std::collections::HashMap<String, Arc<Vec<u8>>> =
            std::collections::HashMap::new();
        let mut order: VecDeque<String> = VecDeque::new();
        for i in 0..1000 {
            let name = format!("img_{i}.png");
            if !sources.contains_key(&name) {
                order.push_back(name.clone());
            }
            sources.insert(name, Arc::new(vec![0u8; 256 * 1024]));
        }
        let _ = &order;
        sources.values().map(|v| v.len()).sum::<usize>() as u64
    };
    let new_one = || {
        let mut sources: std::collections::HashMap<String, Arc<Vec<u8>>> =
            std::collections::HashMap::new();
        let mut order: VecDeque<String> = VecDeque::new();
        let mut total = 0usize;
        for i in 0..1000 {
            let name = format!("img_{i}.png");
            if !sources.contains_key(&name) {
                order.push_back(name.clone());
            }
            let bytes = Arc::new(vec![0u8; 256 * 1024]);
            total += bytes.len();
            sources.insert(name, bytes);
            while total > budget && sources.len() > 1 {
                let Some(oldest) = order.pop_front() else { break };
                if let Some(evicted) = sources.remove(&oldest) {
                    total -= evicted.len();
                }
            }
        }
        sources.values().map(|v| v.len()).sum::<usize>() as u64
    };
    let retained_old = old_one();
    let retained_new = new_one();
    assert!(retained_new <= budget as u64 + 256 * 1024, "retained_new={retained_new}");
    let iters = 3;
    let old = measure(iters, || old_one());
    let new = measure(iters, || new_one());
    println!("CASE source_registry_retention retained_old={retained_old} retained_new={retained_new}");
    report("source_registry_retention", old, new);
}


fn main() {
    case_source_registry_retention();
}
