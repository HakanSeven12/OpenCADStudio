//! WireName preview prefix (display/wire_model.rs)
//! old: format! allocates a String, then From<String> copies it into Inline.
//! new: build the inline bytes directly, no intermediate String.
//! #[derive(Clone)]
//! enum WN {
//!     Inline(u8, [u8; 22]),
//!     Shared(std::sync::Arc<str>),
//! }
//! impl WN {
//!     fn as_str(&self) -> &str {
//!         match self {
//!             WN::Inline(len, bytes) => std::str::from_utf8(&bytes[..*len as usize]).unwrap_or_default(),
//!             WN::Shared(text) => text,
//!         }
//!     }
//!     fn from_str(text: &str) -> Self {
//!         if text.len() <= 22 {
//!             let mut bytes = [0; 22];
//!             bytes[..text.len()].copy_from_slice(text.as_bytes());
//!             WN::Inline(text.len() as u8, bytes)
//!         } else {
//!             WN::Shared(text.into())
//!         }
//!     }
//!     fn prefixed(&self, prefix: &str) -> Self {
//!         let s = self.as_str();
//!         let total = prefix.len() + s.len();
//!         if total <= 22 {
//!             let mut bytes = [0; 22];
//!             bytes[..prefix.len()].copy_from_slice(prefix.as_bytes());
//!             bytes[prefix.len()..total].copy_from_slice(s.as_bytes());
//!             WN::Inline(total as u8, bytes)
//!         } else {
//!             format!("{prefix}{s}").into()
//!         }
//!     }
//!     fn heap_bytes(&self) -> usize {
//!         match self {
//!             WN::Inline(..) => 0,
//!             WN::Shared(text) => text.len(),
//!         }
//!     }
//! }
//! impl From<String> for WN {
//!     fn from(text: String) -> Self {
//!         WN::from_str(text.as_str())
//!     }
//! }
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench wirename_preview_prefix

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

#[derive(Clone)]
enum WN {
    Inline(u8, [u8; 22]),
    Shared(std::sync::Arc<str>),
}
impl WN {
    fn as_str(&self) -> &str {
        match self {
            WN::Inline(len, bytes) => std::str::from_utf8(&bytes[..*len as usize]).unwrap_or_default(),
            WN::Shared(text) => text,
        }
    }
    fn from_str(text: &str) -> Self {
        if text.len() <= 22 {
            let mut bytes = [0; 22];
            bytes[..text.len()].copy_from_slice(text.as_bytes());
            WN::Inline(text.len() as u8, bytes)
        } else {
            WN::Shared(text.into())
        }
    }
    fn prefixed(&self, prefix: &str) -> Self {
        let s = self.as_str();
        let total = prefix.len() + s.len();
        if total <= 22 {
            let mut bytes = [0; 22];
            bytes[..prefix.len()].copy_from_slice(prefix.as_bytes());
            bytes[prefix.len()..total].copy_from_slice(s.as_bytes());
            WN::Inline(total as u8, bytes)
        } else {
            format!("{prefix}{s}").into()
        }
    }
    fn heap_bytes(&self) -> usize {
        match self {
            WN::Inline(..) => 0,
            WN::Shared(text) => text.len(),
        }
    }
}
impl From<String> for WN {
    fn from(text: String) -> Self {
        WN::from_str(text.as_str())
    }
}

fn case_wirename_preview_prefix() {
    let names: Vec<WN> = (0..100_000).map(|i| WN::from_str(&i.to_string())).collect();
    let old_one = |names: &[WN]| {
        let mut acc = 0u64;
        for name in names {
            let w: WN = format!("preview_{}", name.as_str()).into();
            acc += w.heap_bytes() as u64 + w.as_str().len() as u64;
        }
        acc
    };
    let new_one = |names: &[WN]| {
        let mut acc = 0u64;
        for name in names {
            let w = name.prefixed("preview_");
            acc += w.heap_bytes() as u64 + w.as_str().len() as u64;
        }
        acc
    };
    assert_eq!(old_one(&names[..100]), new_one(&names[..100]));
    let iters = 20;
    let old = measure(iters, || old_one(black_box(&names)));
    let new = measure(iters, || new_one(black_box(&names)));
    report("wirename_preview_prefix", old, new);
}


fn main() {
    case_wirename_preview_prefix();
}
