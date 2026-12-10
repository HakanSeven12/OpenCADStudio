//! shx caches bounded (text/shx.rs)
//! old: file/shape/glyph caches retain every path+code ever loaded.
//! new: two-generation cache (8192 entries per generation): the current
//! generation rotates into previous when full instead of clearing, so a
//! cyclic working set just over the cap still hits in the previous
//! generation (clear-at-cap measured 0 hits and ~3x slower there).
//! Retained entries at most twice the per-generation cap.
//!
//! Measurement: inserts 100,000 entries over 20,000 distinct keys
//! (200 paths x 20,000 codes, repeating with period 20,000) into an
//! unbounded HashMap (old) and a two-generation 8192-per-generation cache
//! (new); asserts retained entries stay at or below twice the cap. A
//! second phase cycles an 8193-key working set (just over one generation)
//! and reports hit counts old vs new. Prints median
//! nanoseconds per operation plus allocation calls and bytes.
//!
//! Run: cargo bench --bench shx_cache_bound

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

fn case_shx_cache_bound() {
    let old_one = || {
        let mut cache: std::collections::HashMap<(String, u16), u64> = std::collections::HashMap::new();
        for i in 0..100_000u64 {
            cache.insert((format!(r"C:\fonts\f{}.shx", i % 200), (i % 20_000) as u16), i);
        }
        cache.len() as u64
    };
    let new_one = || {
        // Two-generation replica of the production cache: (current, previous).
        let mut cache: (
            std::collections::HashMap<(String, u16), u64>,
            std::collections::HashMap<(String, u16), u64>,
        ) = (std::collections::HashMap::new(), std::collections::HashMap::new());
        for i in 0..100_000u64 {
            let key = (format!(r"C:\fonts\f{}.shx", i % 200), (i % 20_000) as u16);
            if !cache.0.contains_key(&key) && !cache.1.contains_key(&key) && cache.0.len() >= 8192 {
                cache.1 = std::mem::take(&mut cache.0);
            }
            cache.0.insert(key, i);
        }
        (cache.0.len() + cache.1.len()) as u64
    };
    assert!(new_one() <= 16384);
    let iters = 5;
    let old = measure(iters, || old_one());
    let new = measure(iters, || new_one());
    report("shx_cache_bound", old, new);

    // Cyclic working set just over the per-generation cap (8193 distinct
    // keys cycled): the clear-at-cap downside case (measured 0 hits, ~3x
    // slower than unbounded) that motivated the two-generation scheme.
    // Compare hit counts and time against the unbounded map.
    let keys: Vec<(String, u16)> = (0..8193u32)
        .map(|i| (format!(r"C:\fonts\f{}.shx", i % 200), i as u16))
        .collect();
    let cyclic = |bounded: bool, keys: &[(String, u16)]| {
        let mut current: std::collections::HashMap<(String, u16), u64> = std::collections::HashMap::new();
        let mut previous: std::collections::HashMap<(String, u16), u64> = std::collections::HashMap::new();
        let (mut hits, mut total) = (0u64, 0u64);
        for _round in 0..20 {
            for key in keys {
                total += 1;
                if current.contains_key(key) || previous.contains_key(key) {
                    hits += 1;
                } else {
                    if bounded && current.len() >= 8192 {
                        previous = std::mem::take(&mut current);
                    }
                    current.insert(key.clone(), total);
                }
            }
        }
        (hits, total)
    };
    let (old_hits, total) = cyclic(false, &keys);
    let (new_hits, _) = cyclic(true, &keys);
    println!(
        "CASE shx_cache_cyclic hits_old={old_hits}/{total} hits_new={new_hits}/{total}"
    );
    let old_cyc = measure(20, || cyclic(false, &keys).0);
    let new_cyc = measure(20, || cyclic(true, &keys).0);
    report("shx_cache_cyclic", old_cyc, new_cyc);

    // Steady state well under the cap (500 keys): the per-glyph hot path.
    // Hits land in the current generation on the first probe, so this must
    // measure ~1.0x against unbounded.
    let steady_keys: Vec<(String, u16)> = (0..500u32)
        .map(|i| (format!(r"C:\fonts\f{}.shx", i % 200), i as u16))
        .collect();
    let (steady_old_hits, steady_total) = cyclic(false, &steady_keys);
    let (steady_new_hits, _) = cyclic(true, &steady_keys);
    println!(
        "CASE shx_cache_steady hits_old={steady_old_hits}/{steady_total} hits_new={steady_new_hits}/{steady_total}"
    );
    let old_ss = measure(200, || cyclic(false, &steady_keys).0);
    let new_ss = measure(200, || cyclic(true, &steady_keys).0);
    report("shx_cache_steady", old_ss, new_ss);
}


fn main() {
    case_shx_cache_bound();
}
