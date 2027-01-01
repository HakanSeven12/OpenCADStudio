//! hover_only set elimination (scene/pipeline/mod.rs)
//! old: hovered.difference(selected) collected into a new set per refresh,
//! then both callees re-filter by an empty selected set. new: pass the real
//! selected set as the exclude set (callees already filter internally).
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench hover_exclusion_set

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_hover_exclusion_set() {
    let selected: rustc_hash::FxHashSet<u64> = lcg_series(5000, 11).into_iter().collect();
    let hovered: rustc_hash::FxHashSet<u64> = lcg_series(5000, 12)
        .into_iter()
        .chain(selected.iter().copied().take(4000))
        .collect();
    let old_one = |selected: &rustc_hash::FxHashSet<u64>, hovered: &rustc_hash::FxHashSet<u64>| {
        let hover_only: rustc_hash::FxHashSet<u64> =
            hovered.difference(selected).copied().collect();
        hover_only
            .iter()
            .filter(|h| !rustc_hash::FxHashSet::<u64>::default().contains(h))
            .map(|h| h % 7)
            .sum::<u64>()
    };
    let new_one = |selected: &rustc_hash::FxHashSet<u64>, hovered: &rustc_hash::FxHashSet<u64>| {
        hovered
            .iter()
            .filter(|h| !selected.contains(h))
            .map(|h| h % 7)
            .sum::<u64>()
    };
    assert_eq!(old_one(&selected, &hovered), new_one(&selected, &hovered));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&selected), black_box(&hovered)));
    let new = measure(iters, || new_one(black_box(&selected), black_box(&hovered)));
    report("hover_exclusion_set", old, new);
}

fn main() {
    case_hover_exclusion_set();
}
