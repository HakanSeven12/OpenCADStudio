//! highlight_regular_wires counting (pipeline/mod.rs)
//! old: counts + wire_counts + ineligible as three maps/sets. new: one map of tuples.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench highlight_wire_counts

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

fn case_highlight_wire_counts() {
    use ocs_model::display::wire_model::WireModel;
    use rustc_hash::FxHashMap;
    let parsed: Vec<Option<(u64, bool)>> = lcg_series(100_000, 3)
        .into_iter()
        .map(|h| Some((h % 50_000, h % 7 != 0)))
        .collect();
    // Real WireModels at production stride: the counting loops dereference
    // each wire to read points.len(), as production highlight_regular_wires
    // does over &[&WireModel]. Point counts are the actual vec lengths.
    let wires: Vec<WireModel> = lcg_series(100_000, 9)
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            WireModel::solid(
                i.to_string(),
                vec![[0.0; 3]; (v % 128) as usize + 1],
                [1.0; 4],
                false,
            )
        })
        .collect();
    let wire_refs: Vec<&WireModel> = wires.iter().collect();
    const MIN_POINTS: usize = 8192;
    let old_one = |parsed: &[Option<(u64, bool)>], wires: &[&WireModel]| {
        let mut counts = FxHashMap::<u64, usize>::default();
        let mut wire_counts = FxHashMap::<u64, usize>::default();
        let mut ineligible = rustc_hash::FxHashSet::default();
        for (wire, p) in wires.iter().zip(parsed.iter()) {
            if let Some((handle, regular)) = *p {
                *counts.entry(handle).or_default() += wire.points.len();
                *wire_counts.entry(handle).or_default() += 1;
                if !regular {
                    ineligible.insert(handle);
                }
            }
        }
        let dense_min = if wire_counts.len() > 2048 { 0 } else { MIN_POINTS };
        wire_counts.retain(|h, _| {
            !ineligible.contains(h) && counts.get(h).copied().unwrap_or(0) >= dense_min
        });
        wire_counts.values().sum::<usize>() as u64
    };
    let new_one = |parsed: &[Option<(u64, bool)>], wires: &[&WireModel]| {
        let mut counts: FxHashMap<u64, (usize, usize, bool)> = FxHashMap::default();
        for (wire, p) in wires.iter().zip(parsed.iter()) {
            if let Some((handle, regular)) = *p {
                let e = counts.entry(handle).or_default();
                e.0 += wire.points.len();
                e.1 += 1;
                e.2 |= !regular;
            }
        }
        let dense_min = if counts.len() > 2048 { 0 } else { MIN_POINTS };
        counts
            .values()
            .filter(|(pts, _, inelig)| !inelig && *pts >= dense_min)
            .map(|(_, c, _)| *c as u64)
            .sum()
    };
    assert_eq!(old_one(&parsed, &wire_refs), new_one(&parsed, &wire_refs));
    let iters = 100;
    let old = measure(iters, || old_one(black_box(&parsed), black_box(&wire_refs)));
    let new = measure(iters, || new_one(black_box(&parsed), black_box(&wire_refs)));
    report("highlight_wire_counts", old, new);
}


fn main() {
    case_highlight_wire_counts();
}
