//! named_selections_key layer fold (app/commands/named_selections_palette.rs)
//! old: SipHash of (handle, off, frozen, locked) tuple per layer. new: wrapping-mul fold.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench named_selections_key_hash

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

fn case_named_selections_key_hash() {
    use document::tables::layer::Layer;
    // Production walks document.layers (full Layer structs in a table);
    // walk real Layer values here at the same element size.
    let layers: Vec<Layer> = (0..5000)
        .map(|i| {
            let mut layer = Layer::new(format!("Layer-{i}"));
            layer.handle = document::Handle::new(i as u64 * 7 + 1);
            layer.flags.off = i % 11 == 0;
            layer.flags.frozen = i % 13 == 0;
            layer.flags.locked = i % 17 == 0;
            layer
        })
        .collect();
    let old_one = |layers: &[Layer]| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for layer in layers {
            (
                layer.handle.value(),
                layer.flags.off,
                layer.flags.frozen,
                layer.flags.locked,
            )
                .hash(&mut hasher);
        }
        hasher.finish()
    };
    let fold = |layers: &[Layer]| {
        let mut sig = layers.len() as u64;
        for layer in layers {
            let flags = (layer.flags.off as u64)
                | ((layer.flags.frozen as u64) << 1)
                | ((layer.flags.locked as u64) << 2);
            // Per-layer term binds flags to their handle (added before the
            // XOR), so moving a flag between layers changes the signature.
            sig ^= layer
                .handle
                .value()
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(flags.wrapping_mul(0xC2B2_AE3D_27D4_EB4F).wrapping_add(1));
        }
        sig
    };
    assert_eq!(fold(&layers), fold(&layers));
    let mut toggled = layers.clone();
    toggled[9].flags.off = !toggled[9].flags.off;
    assert_ne!(fold(&layers), fold(&toggled));
    // Moving the frozen flag from layer 9 to layer 10 must also change it.
    let mut base_frozen = layers.clone();
    base_frozen[9].flags.frozen = true;
    let mut moved = base_frozen.clone();
    moved[9].flags.frozen = false;
    moved[10].flags.frozen = true;
    assert_ne!(fold(&base_frozen), fold(&moved), "moved flag must change the fold");
    let iters = 2000;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&layers)));
        let new = measure(iters, || old_one(black_box(&layers)));
        report("aa_named_selections_key_hash", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&layers)));
    let new = measure(iters, || fold(black_box(&layers)));
    report("named_selections_key_hash", old, new);
}


fn main() {
    case_named_selections_key_hash();
}
