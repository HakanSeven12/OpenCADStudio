//! hatch span sort + spans growth (display/hatch_model.rs)
//! old: stable sort_by(total_cmp) + Vec::new spans. new: sort_unstable_by + with_capacity.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench hatch_spans_sort

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_hatch_spans_sort() {
    let base: Vec<f64> = lcg_series(8192, 0x7c01).iter().map(|v| (*v % 100_000) as f64 / 7.0).collect();
    let old_one = |base: &[f64]| {
        let mut cuts: Vec<f64> = base.to_vec();
        cuts.sort_by(f64::total_cmp);
        let mut spans: Vec<[f64; 2]> = Vec::new();
        for pair in cuts.windows(2).step_by(2) {
            spans.push([pair[0], pair[1]]);
        }
        spans.len() as u64 + spans.first().map_or(0, |s| s[0].to_bits())
    };
    let new_one = |base: &[f64]| {
        let mut cuts: Vec<f64> = base.to_vec();
        cuts.sort_unstable_by(f64::total_cmp);
        let mut spans: Vec<[f64; 2]> = Vec::with_capacity(cuts.len().saturating_sub(1));
        for pair in cuts.windows(2).step_by(2) {
            spans.push([pair[0], pair[1]]);
        }
        spans.len() as u64 + spans.first().map_or(0, |s| s[0].to_bits())
    };
    assert_eq!(old_one(&base), new_one(&base));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&base)));
    let new = measure(iters, || new_one(black_box(&base)));
    report("hatch_spans_sort", old, new);
}

fn main() {
    case_hatch_spans_sort();
}
