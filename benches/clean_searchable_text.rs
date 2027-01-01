//! clean_searchable_text plain fast path (display/wire_model.rs)
//! Times the PRODUCTION fn: run before the fix (two-pass) and after (fast path).
//! Workload: plain labels (fast-path eligible) + control-laden MTEXT strings.
//!
//! Times the production function directly (no replicas): run this bench
//! at the bench commit for the before numbers and at the optimization
//! commit for the after numbers. Prints median nanoseconds per
//! operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench clean_searchable_text

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_clean_searchable_text() {
    use ocs_model::display::wire_model::clean_searchable_text;
    let plain: Vec<String> = (0..1000)
        .map(|i| format!("Section detail {i} - wall plate 250x10"))
        .collect();
    let control: Vec<String> = (0..200)
        .map(|i| format!(r"{{\Farial;T{i}\P}} 50%%d \S1/2; note"))
        .collect();
    let one = |plain: &[String], control: &[String]| {
        let mut acc = 0u64;
        for s in plain.iter().chain(control.iter()) {
            acc += clean_searchable_text(s).len() as u64;
        }
        acc
    };
    let iters = 200;
    let (ns, allocs, bytes) = measure(iters, || one(black_box(&plain), black_box(&control)));
    report("clean_searchable_text", (ns, allocs, bytes), (ns, allocs, bytes));
}

fn main() {
    case_clean_searchable_text();
}
