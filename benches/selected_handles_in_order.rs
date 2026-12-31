//! selected_handles_in_order (scene/selection.rs)
//! old: seen grows from empty, second pass always runs. new: pre-sized + early return when order covers the set.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench selected_handles_in_order

use std::collections::{HashSet};
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_selected_handles_in_order() {
    let selected: HashSet<u64> = lcg_series(2000, 41).into_iter().collect();
    let mut order: Vec<u64> = selected.iter().copied().collect();
    order.reverse();
    let old_one = |order: &[u64], selected: &HashSet<u64>| {
        let mut seen: HashSet<u64> = HashSet::default();
        let mut ordered: Vec<u64> = order
            .iter()
            .copied()
            .filter(|h| selected.contains(h) && seen.insert(*h))
            .collect();
        let mut missing: Vec<u64> =
            selected.iter().copied().filter(|h| seen.insert(*h)).collect();
        missing.sort_unstable();
        ordered.extend(missing);
        ordered.iter().sum::<u64>() + ordered.len() as u64
    };
    let new_one = |order: &[u64], selected: &HashSet<u64>| {
        let mut seen: HashSet<u64> = HashSet::with_capacity(selected.len());
        let mut ordered: Vec<u64> = Vec::with_capacity(order.len());
        ordered.extend(
            order
                .iter()
                .copied()
                .filter(|h| selected.contains(h) && seen.insert(*h)),
        );
        if seen.len() == selected.len() {
            return ordered.iter().sum::<u64>() + ordered.len() as u64;
        }
        let mut missing: Vec<u64> =
            selected.iter().copied().filter(|h| seen.insert(*h)).collect();
        missing.sort_unstable();
        ordered.extend(missing);
        ordered.iter().sum::<u64>() + ordered.len() as u64
    };
    assert_eq!(old_one(&order, &selected), new_one(&order, &selected));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&order), black_box(&selected)));
    let new = measure(iters, || new_one(black_box(&order), black_box(&selected)));
    report("selected_handles_in_order", old, new);
}

fn main() {
    case_selected_handles_in_order();
}
