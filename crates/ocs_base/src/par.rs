// Parallel-iterator prelude that degrades to sequential iteration on the web.
//
// Native builds re-export `rayon::prelude`. wasm32 has no threads, so the same
// call sites (`.par_iter()`, `.into_par_iter()`, `.flat_map_iter()`) resolve to
// plain sequential `std` iterators instead — identical results, just single
// threaded. Bring it in with `use crate::par::prelude::*;`.

#[cfg(not(target_arch = "wasm32"))]
pub mod prelude {
    pub use rayon::prelude::*;
}

#[cfg(target_arch = "wasm32")]
pub mod prelude {
    use std::collections::{HashMap, HashSet};

    /// `.par_iter()` over a shared reference → sequential `std` iterator.
    pub trait ParRefShim<'a> {
        type Iter;
        fn par_iter(&'a self) -> Self::Iter;
    }

    impl<'a, T: 'a> ParRefShim<'a> for [T] {
        type Iter = core::slice::Iter<'a, T>;
        fn par_iter(&'a self) -> Self::Iter {
            self.iter()
        }
    }

    impl<'a, T: 'a> ParRefShim<'a> for Vec<T> {
        type Iter = core::slice::Iter<'a, T>;
        fn par_iter(&'a self) -> Self::Iter {
            self.iter()
        }
    }

    impl<'a, K: 'a, V: 'a, S> ParRefShim<'a> for HashMap<K, V, S> {
        type Iter = std::collections::hash_map::Iter<'a, K, V>;
        fn par_iter(&'a self) -> Self::Iter {
            self.iter()
        }
    }

    impl<'a, T: 'a, S> ParRefShim<'a> for HashSet<T, S> {
        type Iter = std::collections::hash_set::Iter<'a, T>;
        fn par_iter(&'a self) -> Self::Iter {
            self.iter()
        }
    }

    /// `.par_chunks(n)` → sequential `chunks(n)`.
    pub trait ParChunksShim<T> {
        fn par_chunks(&self, size: usize) -> core::slice::Chunks<'_, T>;
    }

    impl<T> ParChunksShim<T> for [T] {
        fn par_chunks(&self, size: usize) -> core::slice::Chunks<'_, T> {
            self.chunks(size)
        }
    }

    /// `.into_par_iter()` → sequential `into_iter()`.
    pub trait IntoParShim {
        type IntoIter;
        fn into_par_iter(self) -> Self::IntoIter;
    }

    impl<I: IntoIterator> IntoParShim for I {
        type IntoIter = I::IntoIter;
        fn into_par_iter(self) -> Self::IntoIter {
            self.into_iter()
        }
    }

    /// rayon's `flat_map_iter` has no `std` equivalent name; map it to
    /// `flat_map`.
    pub trait IterParExt: Iterator + Sized {
        fn flat_map_iter<U, F>(self, f: F) -> std::iter::FlatMap<Self, U, F>
        where
            F: FnMut(Self::Item) -> U,
            U: IntoIterator,
        {
            self.flat_map(f)
        }

        /// rayon's task-size bound means nothing to a sequential iterator.
        fn with_max_len(self, _max: usize) -> Self {
            self
        }
    }

    impl<I: Iterator> IterParExt for I {}
}

#[cfg(not(target_arch = "wasm32"))]
pub use rayon::join;

/// The pool of [`background`], started by its first job.
#[cfg(not(target_arch = "wasm32"))]
static BACKGROUND: std::sync::OnceLock<Option<rayon::ThreadPool>> = std::sync::OnceLock::new();

/// Run `work` with every parallel iterator and `join` inside it on a pool of
/// its own, apart from the global pool the UI thread uses.
///
/// Rayon hands a job from a thread outside the pool to its workers only once
/// they run out of work of their own and of their peers. A background job
/// (an open's sheet preparation building every block definition) kept the
/// global pool busy for seconds, and each `par_iter` the UI thread started
/// meanwhile waited for it: gathering the glyphs of a 271-wire paper sheet
/// froze the window for 2.2 s. Work that runs off the UI thread goes through
/// here, so the two never queue behind each other. On the web, where there
/// are no threads, `work` simply runs.
#[cfg(not(target_arch = "wasm32"))]
pub fn background<R: Send>(work: impl FnOnce() -> R + Send) -> R {
    let pool = BACKGROUND.get_or_init(|| {
        // One core less than the machine has: the UI thread keeps one while
        // both pools are busy.
        let threads =
            std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1));
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|index| format!("ocs-background-{index}"))
            .build()
            .ok()
    });
    match pool {
        Some(pool) => pool.install(work),
        // No pool could be started: the global one still does the work.
        None => work(),
    }
}

/// Run `work` once on every worker of the global pool and of the background
/// pool, and wait for them. A worker that is busy runs it when it is free.
#[cfg(not(target_arch = "wasm32"))]
pub fn on_every_worker(work: impl Fn() + Sync) {
    rayon::broadcast(|_| work());
    if let Some(Some(pool)) = BACKGROUND.get() {
        pool.broadcast(|_| work());
    }
}

#[cfg(target_arch = "wasm32")]
pub fn background<R>(work: impl FnOnce() -> R) -> R {
    work()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::prelude::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// A background job that holds every worker it gets does not hold up
    /// parallel work started elsewhere, as it did on the global pool.
    #[test]
    fn background_work_leaves_the_global_pool_free() {
        let (release, released) = mpsc::channel::<()>();
        let released = std::sync::Mutex::new(released);
        let (started, busy) = mpsc::channel();
        let job = std::thread::spawn(move || {
            super::background(|| {
                // More items than any pool has threads: each worker that takes
                // one waits until the test ends.
                let items = rayon::current_num_threads() * 4 + 64;
                let _ = started.send(());
                (0..items).into_par_iter().for_each(|_| {
                    let _ = released
                        .lock()
                        .map(|rx| rx.recv_timeout(Duration::from_secs(20)));
                });
            });
        });
        busy.recv().expect("background job started");
        // Let the job's items spread over the workers.
        std::thread::sleep(Duration::from_millis(200));
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let sum: u64 = (0..10_000u64).into_par_iter().sum();
            let _ = done.send(sum);
        });
        let sum = finished.recv_timeout(Duration::from_secs(10));
        drop(release);
        job.join().expect("background job");
        assert_eq!(
            sum,
            Ok(49_995_000),
            "global pool work waited for the background job"
        );
    }
}

#[cfg(target_arch = "wasm32")]
pub fn join<A, B>(a: impl FnOnce() -> A, b: impl FnOnce() -> B) -> (A, B) {
    (a(), b())
}
