//! hatch panel layer sort (app/view/mod.rs)
//! old: sort_by_key recomputes lowercase key per comparison. new: sort_by_cached_key.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench hatch_panel_layer_sort

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_hatch_panel_layer_sort() {
    let base: Vec<String> = (0..5000)
        .map(|i| {
            if i % 2 == 0 {
                format!("Layer-{i:04}")
            } else {
                format!("layer-{i:04}")
            }
        })
        .collect();
    let old_one = |base: &[String]| {
        let mut layers: Vec<String> = base.to_vec();
        layers.sort_by_key(|name| name.to_lowercase());
        layers.first().map_or(0, |s| s.len()) as u64
    };
    let new_one = |base: &[String]| {
        let mut layers: Vec<String> = base.to_vec();
        layers.sort_by_cached_key(|name| name.to_lowercase());
        layers.first().map_or(0, |s| s.len()) as u64
    };
    let mut a = base.clone();
    let mut b = base.clone();
    a.sort_by_key(|n| n.to_lowercase());
    b.sort_by_cached_key(|n| n.to_lowercase());
    assert_eq!(a, b);
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&base)));
    let new = measure(iters, || new_one(black_box(&base)));
    report("hatch_panel_layer_sort", old, new);
}

fn main() {
    case_hatch_panel_layer_sort();
}
