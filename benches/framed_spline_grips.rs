//! framed spline owners (app/view/mod.rs)
//! old: framed.contains() linear scan per grip + per-owner rescan of all grips.
//! new: seen-set for owners; single-pass grouping when many owners.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench framed_spline_grips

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

fn case_framed_spline_grips() {
    #[derive(Clone, Copy, PartialEq)]
    enum Shape {
        Circle,
        Square,
    }
    let grips: Vec<(u64, f64, Shape)> = (0..4096u64)
        .map(|i| {
            (
                i % 100,
                i as f64,
                if i % 2 == 0 { Shape::Circle } else { Shape::Square },
            )
        })
        .collect();
    let old_one = |grips: &[(u64, f64, Shape)]| {
        let mut framed: Vec<u64> = Vec::new();
        for (owner, _, _) in grips {
            if !framed.contains(owner) {
                framed.push(*owner);
            }
        }
        let mut acc = 0u64;
        for &handle in &framed {
            for shape in [Shape::Circle, Shape::Square] {
                let pts: Vec<f64> = grips
                    .iter()
                    .filter(|(o, _, s)| *o == handle && *s == shape)
                    .map(|(_, p, _)| *p)
                    .collect();
                acc += pts.len() as u64;
            }
        }
        acc
    };
    let new_one = |grips: &[(u64, f64, Shape)]| {
        let mut framed: Vec<u64> = Vec::new();
        let mut seen: rustc_hash::FxHashSet<u64> = rustc_hash::FxHashSet::default();
        for (owner, _, _) in grips {
            if seen.insert(*owner) {
                framed.push(*owner);
            }
        }
        let mut acc = 0u64;
        if framed.len() <= 2 {
            for &handle in &framed {
                for shape in [Shape::Circle, Shape::Square] {
                    let pts: Vec<f64> = grips
                        .iter()
                        .filter(|(o, _, s)| *o == handle && *s == shape)
                        .map(|(_, p, _)| *p)
                        .collect();
                    acc += pts.len() as u64;
                }
            }
            return acc;
        }
        let mut by_owner: rustc_hash::FxHashMap<u64, (Vec<f64>, Vec<f64>)> =
            rustc_hash::FxHashMap::default();
        for (owner, pos, shape) in grips {
            let entry = by_owner.entry(*owner).or_default();
            match shape {
                Shape::Circle => entry.0.push(*pos),
                Shape::Square => entry.1.push(*pos),
            }
        }
        for handle in &framed {
            if let Some((circles, squares)) = by_owner.get(handle) {
                acc += (circles.len() + squares.len()) as u64;
            }
        }
        acc
    };
    assert_eq!(old_one(&grips), new_one(&grips));
    let iters = 100;
    let old = measure(iters, || old_one(black_box(&grips)));
    let new = measure(iters, || new_one(black_box(&grips)));
    report("framed_spline_grips", old, new);
}


fn main() {
    case_framed_spline_grips();
}
