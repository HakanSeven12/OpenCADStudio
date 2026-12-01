//! Last-used values that belong to the thread running the application rather
//! than to the process: the UI thread has one copy, and every test thread its
//! own, so tests that change them need not run one after another.

/// Declare a per-thread `&'static` value: `per_thread! { static NAME: Ty = init; }`
/// is read as `NAME.with(|v| *v)`. Each thread that touches it gets its own,
/// made on first use and kept for the thread's life.
#[macro_export]
macro_rules! per_thread {
    ($(#[$meta:meta])* $vis:vis static $name:ident: $ty:ty = $init:expr;) => {
        thread_local! {
            $(#[$meta])*
            // ponytail: one leaked value per thread that uses it; a thread-scoped
            // owner if threads ever come and go in numbers.
            $vis static $name: &'static $ty = Box::leak(Box::new($init));
        }
    };
}
