//! refresh_layer_highlight compare-first (update/command/layer_manager.rs)
//! old: eye_layers cloned twice before the equality check. new: compare borrowed, clone on miss only.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench layer_eye_highlight_compare

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_layer_eye_highlight_compare() {
    let eye: Vec<String> = (0..50).map(|i| format!("EyeLayer-{i}")).collect();
    let stored: Vec<String> = eye.clone();
    let old_one = |eye: &[String], stored: &[String]| {
        let names = eye.to_vec();
        let key = names.clone();
        (key.as_slice() == stored) as u64 + eye.len() as u64
    };
    let new_one = |eye: &[String], stored: &[String]| {
        if eye == stored {
            return 1 + eye.len() as u64;
        }
        let key = eye.to_vec();
        (key.as_slice() == stored) as u64 + eye.len() as u64
    };
    assert_eq!(old_one(&eye, &stored), new_one(&eye, &stored));
    let iters = 20_000;
    let old = measure(iters, || old_one(black_box(&eye), black_box(&stored)));
    let new = measure(iters, || new_one(black_box(&eye), black_box(&stored)));
    report("layer_eye_highlight_compare", old, new);
}

fn main() {
    case_layer_eye_highlight_compare();
}
