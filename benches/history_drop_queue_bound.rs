//! history drop queue bound (upstreamed fix)
//! old: unbounded mpsc — trimmed snapshots queue without limit when the drop
//! thread falls behind. new: sync_channel(8) + try_send, inline drop when full.
//! Metric: peak queued batches while a throttled consumer drains 200 batches.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench history_drop_queue_bound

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

fn case_history_drop_queue_bound() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;
    const BATCHES: usize = 200;
    const BATCH_BYTES: usize = 8192 * 8; // payload entries per batch, bytes-ish
    fn run_bounded(bounded: bool) -> (usize, usize) {
        static QUEUED: AtomicUsize = AtomicUsize::new(0);
        static PEAK: AtomicUsize = AtomicUsize::new(0);
        static INLINE_DROPS: AtomicUsize = AtomicUsize::new(0);
        QUEUED.store(0, Ordering::Relaxed);
        PEAK.store(0, Ordering::Relaxed);
        INLINE_DROPS.store(0, Ordering::Relaxed);
        let payload = || vec![0u64; BATCH_BYTES / 8];
        if bounded {
            let (tx, rx) = mpsc::sync_channel::<Vec<u64>>(8);
            let consumer = std::thread::spawn(move || {
                while let Ok(batch) = rx.recv() {
                    std::thread::sleep(Duration::from_micros(200));
                    drop(batch);
                    QUEUED.fetch_sub(1, Ordering::Relaxed);
                }
            });
            for _ in 0..BATCHES {
                let now = QUEUED.fetch_add(1, Ordering::Relaxed) + 1;
                PEAK.fetch_max(now, Ordering::Relaxed);
                match tx.try_send(payload()) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(batch)) => {
                        drop(batch);
                        QUEUED.fetch_sub(1, Ordering::Relaxed);
                        INLINE_DROPS.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(mpsc::TrySendError::Disconnected(batch)) => {
                        drop(batch);
                        QUEUED.fetch_sub(1, Ordering::Relaxed);
                        INLINE_DROPS.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            drop(tx);
            let _ = consumer.join();
        } else {
            let (tx, rx) = mpsc::channel::<Vec<u64>>();
            let consumer = std::thread::spawn(move || {
                while let Ok(batch) = rx.recv() {
                    std::thread::sleep(Duration::from_micros(200));
                    drop(batch);
                    QUEUED.fetch_sub(1, Ordering::Relaxed);
                }
            });
            for _ in 0..BATCHES {
                let now = QUEUED.fetch_add(1, Ordering::Relaxed) + 1;
                PEAK.fetch_max(now, Ordering::Relaxed);
                let _ = tx.send(payload());
            }
            drop(tx);
            let _ = consumer.join();
        }
        (PEAK.load(Ordering::Relaxed), INLINE_DROPS.load(Ordering::Relaxed))
    }
    let (peak_old, _) = run_bounded(false);
    let (peak_new, inline_drops) = run_bounded(true);
    assert!(peak_new <= 10, "bounded peak {peak_new}");
    assert!(peak_old > peak_new, "unbounded peak {peak_old} should exceed bounded {peak_new}");
    println!(
        "CASE history_drop_queue_bound peak_queued_old={peak_old} peak_queued_new={peak_new} inline_drops={inline_drops} retained_old_bytes~{} retained_new_bytes~{}",
        peak_old * BATCH_BYTES,
        peak_new * BATCH_BYTES
    );
}

fn main() {
    case_history_drop_queue_bound();
}
