//! Giving back the memory idle worker threads keep.
//!
//! The allocator keeps freed memory in the heap of the thread that used it,
//! for that thread to reuse. The rayon workers that read or write a drawing
//! or build a sheet's viewports go idle right after, so what they freed stays
//! reserved until they allocate again, which may be never. The binary that
//! installs the allocator registers how a thread collects
//! ([`set_collector`]); [`trim_soon`] runs it on every worker of both pools
//! once the heavy work has been quiet for [`QUIET`].
//!
//! A thread made for one open or save needs no call: when it ends, the
//! allocator takes its heap over, and the next collect of any thread returns
//! the free part to the system. The application's own thread needs none
//! either: after a drawing of 200,000 objects it held at most 5 MB.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// How long after the last request the workers collect: long enough that a
/// burst of heavy frames asks once, short enough that the memory is back
/// before anyone looks.
pub const QUIET: Duration = Duration::from_secs(1);

static COLLECTOR: OnceLock<fn()> = OnceLock::new();
static PENDING: AtomicBool = AtomicBool::new(false);
static LAST_REQUEST_MS: AtomicU64 = AtomicU64::new(0);

/// How the calling thread hands its freed memory back. Only the first call
/// counts; without one, [`trim_soon`] does nothing.
pub fn set_collector(collect: fn()) {
    let _ = COLLECTOR.set(collect);
}

/// Ask every worker thread to collect once the work has been quiet for
/// [`QUIET`]. Cheap to call after each heavy piece of work: requests that
/// arrive while one is pending only push it back.
pub fn trim_soon() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(&collect) = COLLECTOR.get() else {
            return;
        };
        LAST_REQUEST_MS.store(now_ms(), Ordering::Relaxed);
        if PENDING.swap(true, Ordering::AcqRel) {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("memory-trim".into())
            .spawn(move || run_when_quiet(collect));
        if spawned.is_err() {
            PENDING.store(false, Ordering::Release);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_when_quiet(collect: fn()) {
    let quiet = QUIET.as_millis() as u64;
    loop {
        let since = now_ms().saturating_sub(LAST_REQUEST_MS.load(Ordering::Relaxed));
        if since < quiet {
            std::thread::sleep(Duration::from_millis(quiet - since));
            continue;
        }
        let started = now_ms();
        crate::par::on_every_worker(collect);
        collect();
        PENDING.store(false, Ordering::Release);
        // A request that came in while collecting found the flag still set
        // and returned: take it over instead of losing it.
        if LAST_REQUEST_MS.load(Ordering::Relaxed) <= started
            || PENDING.swap(true, Ordering::AcqRel)
        {
            return;
        }
    }
}

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    // Start at 1 so a request is never confused with "none yet".
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static COLLECTED: AtomicUsize = AtomicUsize::new(0);

    fn count() {
        COLLECTED.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn a_burst_of_requests_collects_once_on_every_worker_after_the_quiet() {
        set_collector(count);
        let workers =
            rayon::current_num_threads() + crate::par::background(rayon::current_num_threads);
        for _ in 0..5 {
            trim_soon();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(COLLECTED.load(Ordering::Relaxed), 0, "nothing runs before the quiet");
        let deadline = Instant::now() + QUIET * 4;
        while PENDING.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        // Every worker of both pools, plus the thread that waited.
        assert_eq!(COLLECTED.load(Ordering::Relaxed), workers + 1);
    }
}
