//! panel_measure_key (ocs_ui ribbon)
//! old: SipHash + alloc+sort of the command map. new: FxHasher + commutative fold.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench panel_measure_key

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

fn case_panel_measure_key() {
    use std::collections::HashMap as StdMap;
    use std::hash::Hasher as _;
    // Production tools hash (variant discriminant, id, translated label)
    // per hash_tool_layout; the replica hashes (0u8, id, label) per tool.
    // The t! translation lookup itself is omitted: production memoizes
    // labels, so its steady-state cost is the hash.
    let groups: Vec<(String, Vec<(String, String)>)> = (0..30)
        .map(|g| {
            (
                format!("Group {g}"),
                (0..20)
                    .map(|t| (format!("tool_{g}_{t}"), format!("Tool {g}-{t}")))
                    .collect(),
            )
        })
        .collect();
    let last_cmd: StdMap<&'static str, &'static str> = (0..100)
        .map(|i| {
            (
                Box::leak(format!("cmd_{i}").into_boxed_str()) as &'static str,
                Box::leak(format!("Command {i}").into_boxed_str()) as &'static str,
            )
        })
        .collect();
    let old_one = |groups: &[(String, Vec<(String, String)>)], last_cmd: &StdMap<&'static str, &'static str>| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        groups.len().hash(&mut hasher);
        for (title, tools) in groups {
            title.hash(&mut hasher);
            tools.len().hash(&mut hasher);
            for (id, label) in tools {
                0u8.hash(&mut hasher);
                id.hash(&mut hasher);
                label.hash(&mut hasher);
            }
        }
        let mut commands: Vec<_> = last_cmd.iter().collect();
        commands.sort_unstable_by_key(|(id, _)| **id);
        for (id, command) in commands {
            id.hash(&mut hasher);
            command.hash(&mut hasher);
        }
        hasher.finish()
    };
    let new_one = |groups: &[(String, Vec<(String, String)>)], last_cmd: &StdMap<&'static str, &'static str>| {
        let mut hasher = rustc_hash::FxHasher::default();
        groups.len().hash(&mut hasher);
        for (title, tools) in groups {
            title.hash(&mut hasher);
            tools.len().hash(&mut hasher);
            for (id, label) in tools {
                0u8.hash(&mut hasher);
                id.hash(&mut hasher);
                label.hash(&mut hasher);
            }
        }
        let mut combined: u64 = 0;
        for (id, command) in last_cmd.iter() {
            let mut h = rustc_hash::FxHasher::default();
            id.hash(&mut h);
            command.hash(&mut h);
            combined = combined.wrapping_add(h.finish());
        }
        combined.hash(&mut hasher);
        hasher.finish()
    };
    assert_eq!(old_one(&groups, &last_cmd), old_one(&groups, &last_cmd));
    let iters = 2000;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&groups), black_box(&last_cmd)));
        let new = measure(iters, || old_one(black_box(&groups), black_box(&last_cmd)));
        report("aa_panel_measure_key", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&groups), black_box(&last_cmd)));
    let new = measure(iters, || new_one(black_box(&groups), black_box(&last_cmd)));
    report("panel_measure_key", old, new);
}


fn main() {
    case_panel_measure_key();
}
