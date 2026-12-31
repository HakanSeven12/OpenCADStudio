//! history drop queue bound (upstreamed fix)
//! old: unbounded mpsc — trimmed snapshots queue without limit when the drop
//! thread falls behind. new: sync_channel(8) + try_send, inline drop when full.
//! Metric: peak queued batches while a throttled consumer drains 200 batches.
//!
//! Metric: peak queued batches (and retained bytes derived from the
//! peak) while a consumer throttled to 200us per batch drains 200
//! batches; asserts the bounded side peaks at most 10 batches. No
//! result-equality assert: the two sides intentionally deliver
//! different batch counts (inline drops on the bounded side).
//!
//! Run: cargo bench --bench history_drop_queue_bound

#[path = "support/paired.rs"]
mod paired;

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
