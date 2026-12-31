//! same_file_name scan (media/image_source.rs)
//! old: two to_ascii_lowercase allocations per comparison. new: trailing-slice eq_ignore_ascii_case.
//! fn old_same_file_name(a: &str, b: &str) -> bool {
//!     let key = |path: &str| {
//!         path.rsplit(['/', '\\'])
//!             .next()
//!             .unwrap_or_default()
//!             .to_ascii_lowercase()
//!     };
//!     let (a, b) = (key(a), key(b));
//!     !a.is_empty() && a == b
//! }
//! fn trailing_component(path: &str) -> &str {
//!     path.rsplit(['/', '\\']).next().unwrap_or_default()
//! }
//! fn new_same_file_name(a: &str, b: &str) -> bool {
//!     let a = trailing_component(a);
//!     !a.is_empty() && a.eq_ignore_ascii_case(trailing_component(b))
//! }
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench same_file_name_scan

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn old_same_file_name(a: &str, b: &str) -> bool {
    let key = |path: &str| {
        path.rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let (a, b) = (key(a), key(b));
    !a.is_empty() && a == b
}
fn trailing_component(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default()
}
fn new_same_file_name(a: &str, b: &str) -> bool {
    let a = trailing_component(a);
    !a.is_empty() && a.eq_ignore_ascii_case(trailing_component(b))
}

fn case_same_file_name_scan() {
    let keys: Vec<String> = (0..10_000)
        .map(|i| format!(r"C:\drawings\sub folder\Image_{i:05}.PNG"))
        .collect();
    let query = r"D:\picked\image_05000.png";
    let scan = |f: &dyn Fn(&str, &str) -> bool| {
        keys.iter().filter(|k| f(k.as_str(), query)).count() as u64
    };
    assert_eq!(scan(&old_same_file_name), scan(&new_same_file_name));
    let iters = 100;
    let old = measure(iters, || scan(&old_same_file_name));
    let new = measure(iters, || scan(&new_same_file_name));
    report("same_file_name_scan", old, new);
}

fn main() {
    case_same_file_name_scan();
}
