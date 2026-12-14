//! shx cache borrow lookup (text/shx.rs)
//! old: (path.to_string(), code) allocated per lookup. new: Borrow<dyn Lookup>.
//! trait ShxLookup {
//!     fn as_pair(&self) -> (&str, u16);
//! }
//! impl ShxLookup for (String, u16) {
//!     fn as_pair(&self) -> (&str, u16) {
//!         (self.0.as_str(), self.1)
//!     }
//! }
//! impl ShxLookup for (&str, u16) {
//!     fn as_pair(&self) -> (&str, u16) {
//!         *self
//!     }
//! }
//! impl<'a> std::borrow::Borrow<dyn ShxLookup + 'a> for (String, u16) {
//!     fn borrow(&self) -> &(dyn ShxLookup + 'a) {
//!         self
//!     }
//! }
//! impl PartialEq for dyn ShxLookup + '_ {
//!     fn eq(&self, other: &Self) -> bool {
//!         self.as_pair() == other.as_pair()
//!     }
//! }
//! impl Eq for dyn ShxLookup + '_ {}
//! impl Hash for dyn ShxLookup + '_ {
//!     fn hash<H: Hasher>(&self, state: &mut H) {
//!         self.as_pair().hash(state);
//!     }
//! }
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench shx_cache_borrow_key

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

trait ShxLookup {
    fn as_pair(&self) -> (&str, u16);
}
impl ShxLookup for (String, u16) {
    fn as_pair(&self) -> (&str, u16) {
        (self.0.as_str(), self.1)
    }
}
impl ShxLookup for (&str, u16) {
    fn as_pair(&self) -> (&str, u16) {
        *self
    }
}
impl<'a> std::borrow::Borrow<dyn ShxLookup + 'a> for (String, u16) {
    fn borrow(&self) -> &(dyn ShxLookup + 'a) {
        self
    }
}
impl PartialEq for dyn ShxLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_pair() == other.as_pair()
    }
}
impl Eq for dyn ShxLookup + '_ {}
impl Hash for dyn ShxLookup + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_pair().hash(state);
    }
}

fn case_shx_cache_borrow_key() {
    let cache: std::collections::HashMap<(String, u16), u64> = (0..10_000u64)
        .map(|i| {
            (
                (format!(r"C:\fonts\bigfont_{}.shx", i % 50), (i % 4000) as u16),
                i,
            )
        })
        .collect();
    let path = r"C:\fonts\bigfont_7.shx";
    let old_one = |cache: &std::collections::HashMap<(String, u16), u64>| {
        let mut acc = 0u64;
        for code in 0..1000u16 {
            let key = (path.to_string(), code);
            acc += cache.get(&key).copied().unwrap_or(0);
        }
        acc
    };
    let new_one = |cache: &std::collections::HashMap<(String, u16), u64>| {
        let mut acc = 0u64;
        for code in 0..1000u16 {
            let lookup: &dyn ShxLookup = &(path, code);
            acc += cache.get(lookup).copied().unwrap_or(0);
        }
        acc
    };
    assert_eq!(old_one(&cache), new_one(&cache));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&cache)));
    let new = measure(iters, || new_one(black_box(&cache)));
    report("shx_cache_borrow_key", old, new);
}


fn main() {
    case_shx_cache_borrow_key();
}
