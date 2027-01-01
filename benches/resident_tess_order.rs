//! resident patch tess_order (scene/resident_wires.rs)
//! old: clone deltas + sort_by_key probing maps per comparison key extraction.
//! new: decorate once (Reverse(len), original index) + sort_unstable_by_key.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench resident_tess_order

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_resident_tess_order() {
    let deltas: Vec<(u64, u8)> =
        lcg_series(5000, 5).into_iter().map(|h| (h % 100_000, (h % 3) as u8)).collect();
    let ranges: std::collections::HashMap<u64, (usize, usize)> =
        deltas.iter().map(|(h, _)| (*h, (0usize, (*h % 997) as usize))).collect();
    let vacant: std::collections::HashMap<u64, (usize, usize)> = std::collections::HashMap::new();
    let len_of = |h: &u64, ranges: &std::collections::HashMap<u64, (usize, usize)>| {
        ranges.get(h).or_else(|| vacant.get(h)).map_or(0, |&(_, len)| len)
    };
    let old_one = |deltas: &[(u64, u8)], ranges: &std::collections::HashMap<u64, (usize, usize)>| {
        let mut tess_order: Vec<(u64, u8)> = deltas.to_vec();
        tess_order.sort_by_key(|(h, _)| std::cmp::Reverse(len_of(h, ranges)));
        tess_order.iter().map(|(h, _)| *h).sum::<u64>()
    };
    let new_one = |deltas: &[(u64, u8)], ranges: &std::collections::HashMap<u64, (usize, usize)>| {
        let mut decorated: Vec<(std::cmp::Reverse<usize>, usize, u64, u8)> = deltas
            .iter()
            .enumerate()
            .map(|(i, (h, k))| (std::cmp::Reverse(len_of(h, ranges)), i, *h, *k))
            .collect();
        decorated.sort_unstable_by_key(|d| (d.0, d.1));
        decorated.iter().map(|d| d.2).sum::<u64>()
    };
    // Order equality (sum alone is order-blind): compare full sequences.
    let mut a: Vec<(u64, u8)> = deltas.clone();
    a.sort_by_key(|(h, _)| std::cmp::Reverse(len_of(h, &ranges)));
    let mut decorated: Vec<(std::cmp::Reverse<usize>, usize, u64, u8)> = deltas
        .iter()
        .enumerate()
        .map(|(i, (h, k))| (std::cmp::Reverse(len_of(h, &ranges)), i, *h, *k))
        .collect();
    decorated.sort_unstable_by_key(|d| (d.0, d.1));
    let b: Vec<(u64, u8)> = decorated.into_iter().map(|d| (d.2, d.3)).collect();
    assert_eq!(a, b);
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&deltas), black_box(&ranges)));
    let new = measure(iters, || new_one(black_box(&deltas), black_box(&ranges)));
    report("resident_tess_order", old, new);
}

fn main() {
    case_resident_tess_order();
}
