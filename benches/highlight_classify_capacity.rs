//! classify_highlight_wires capacities (pipeline/mod.rs)
//! old: four output Vecs grow from empty. new: exact pre-size from the materialized `per`.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench highlight_classify_capacity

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

fn case_highlight_classify_capacity() {
    // Production element sizes: CircleInstance 144 B, EllipseInstance 128 B.
    type Circ = [u64; 18];
    type Ell = [u64; 16];
    let per: Vec<(Option<Vec<Circ>>, Option<Vec<Ell>>, bool)> = (0..20_000)
        .map(|i| match i % 5 {
            0 => (Some(vec![[1; 18]; 3]), None, false),
            1 => (None, Some(vec![[2; 16]; 2]), false),
            2 => (None, None, true),
            _ => (None, None, false),
        })
        .collect();
    let old_one = |per: &[(Option<Vec<Circ>>, Option<Vec<Ell>>, bool)]| {
        let mut circles: Vec<Circ> = Vec::new();
        let mut ellipses: Vec<Ell> = Vec::new();
        let mut regular: Vec<usize> = Vec::new();
        let mut blocks: Vec<usize> = Vec::new();
        for (idx, (wc, we, is_block)) in per.iter().enumerate() {
            if *is_block {
                blocks.push(idx);
                continue;
            }
            let shaped = wc.is_some() || we.is_some();
            if let Some(v) = wc {
                circles.extend(v.iter().copied());
            }
            if let Some(v) = we {
                ellipses.extend(v.iter().copied());
            }
            if !shaped {
                regular.push(idx);
            }
        }
        (circles.len() + ellipses.len() + regular.len() + blocks.len()) as u64
    };
    let new_one = |per: &[(Option<Vec<Circ>>, Option<Vec<Ell>>, bool)]| {
        let (c_tot, e_tot, r_tot, b_tot) =
            per.iter().fold((0usize, 0usize, 0usize, 0usize), |(c, e, r, b), (wc, we, is_block)| {
                (
                    c + wc.as_ref().map_or(0, Vec::len),
                    e + we.as_ref().map_or(0, Vec::len),
                    r + usize::from(!*is_block && wc.is_none() && we.is_none()),
                    b + usize::from(*is_block),
                )
            });
        let mut circles: Vec<Circ> = Vec::with_capacity(c_tot);
        let mut ellipses: Vec<Ell> = Vec::with_capacity(e_tot);
        let mut regular: Vec<usize> = Vec::with_capacity(r_tot);
        let mut blocks: Vec<usize> = Vec::with_capacity(b_tot);
        for (idx, (wc, we, is_block)) in per.iter().enumerate() {
            if *is_block {
                blocks.push(idx);
                continue;
            }
            let shaped = wc.is_some() || we.is_some();
            if let Some(v) = wc {
                circles.extend(v.iter().copied());
            }
            if let Some(v) = we {
                ellipses.extend(v.iter().copied());
            }
            if !shaped {
                regular.push(idx);
            }
        }
        (circles.len() + ellipses.len() + regular.len() + blocks.len()) as u64
    };
    assert_eq!(old_one(&per), new_one(&per));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&per)));
    let new = measure(iters, || new_one(black_box(&per)));
    report("highlight_classify_capacity", old, new);
}


fn main() {
    case_highlight_classify_capacity();
}
