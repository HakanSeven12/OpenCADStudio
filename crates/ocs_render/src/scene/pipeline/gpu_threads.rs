//! Threads that use the GPU beside the one that draws.

/// Whoever started such threads keeps them here, and waits for them when it goes. The program
/// ends soon after the last viewport, and a driver taken down under a thread that still uses it
/// crashes.
#[derive(Default)]
pub(super) struct GpuThreads<T>(Vec<std::thread::JoinHandle<T>>);

impl<T> GpuThreads<T> {
    pub(super) fn push(&mut self, thread: std::thread::JoinHandle<T>) {
        for ended in self.0.extract_if(.., |thread| thread.is_finished()) {
            let _ = ended.join();
        }
        self.0.push(thread);
    }
}

impl<T> Drop for GpuThreads<T> {
    fn drop(&mut self) {
        for thread in self.0.drain(..) {
            let _ = thread.join();
        }
    }
}
