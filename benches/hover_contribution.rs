//! set_hover_highlight contribution compare (scene/mod.rs)
//! old: build two difference HashSets and compare. new: symmetric_difference.any outside selected.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench hover_contribution

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_hover_contribution() {
    // Production sets are FxHashSet<Handle> (scene alias); FxHashSet<u64>
    // has identical hash/iteration cost (Handle's Hash writes the u64).
    type HandleSet = rustc_hash::FxHashSet<u64>;
    let expanded_old: HandleSet = lcg_series(512, 1).into_iter().collect();
    let mut expanded_new: HandleSet = expanded_old.clone();
    for v in lcg_series(3, 99) {
        expanded_new.insert(v.wrapping_add(9_000_000));
    }
    let selected: HandleSet = lcg_series(800, 7).into_iter().chain(expanded_old.iter().copied().take(400)).collect();
    let old_one = |a: &HandleSet, b: &HandleSet, s: &HandleSet| {
        let contribution = |expanded: &HandleSet| {
            expanded.iter().filter(|h| !s.contains(*h)).copied().collect::<HandleSet>()
        };
        (contribution(a) != contribution(b)) as u64
    };
    let new_one = |a: &HandleSet, b: &HandleSet, s: &HandleSet| {
        a.symmetric_difference(b).any(|h| !s.contains(h)) as u64
    };
    assert_eq!(
        old_one(&expanded_old, &expanded_new, &selected),
        new_one(&expanded_old, &expanded_new, &selected)
    );
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&expanded_old), black_box(&expanded_new), black_box(&selected)));
    let new = measure(iters, || new_one(black_box(&expanded_old), black_box(&expanded_new), black_box(&selected)));
    report("hover_contribution", old, new);
}

fn main() {
    case_hover_contribution();
}
