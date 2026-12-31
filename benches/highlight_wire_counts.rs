//! highlight_regular_wires counting (pipeline/mod.rs)
//! old: counts + wire_counts + ineligible as three maps/sets. new: one map of tuples.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench highlight_wire_counts

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_highlight_wire_counts() {
    use ocs_model::display::wire_model::WireModel;
    use rustc_hash::FxHashMap;
    let parsed: Vec<Option<(u64, bool)>> = lcg_series(100_000, 3)
        .into_iter()
        .map(|h| Some((h % 50_000, h % 7 != 0)))
        .collect();
    // Real WireModels at production stride: the counting loops dereference
    // each wire to read points.len(), as production highlight_regular_wires
    // does over &[&WireModel]. Point counts are the actual vec lengths.
    let wires: Vec<WireModel> = lcg_series(100_000, 9)
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            WireModel::solid(
                i.to_string(),
                vec![[0.0; 3]; (v % 128) as usize + 1],
                [1.0; 4],
                false,
            )
        })
        .collect();
    let wire_refs: Vec<&WireModel> = wires.iter().collect();
    const MIN_POINTS: usize = 8192;
    let old_one = |parsed: &[Option<(u64, bool)>], wires: &[&WireModel]| {
        let mut counts = FxHashMap::<u64, usize>::default();
        let mut wire_counts = FxHashMap::<u64, usize>::default();
        let mut ineligible = rustc_hash::FxHashSet::default();
        for (wire, p) in wires.iter().zip(parsed.iter()) {
            if let Some((handle, regular)) = *p {
                *counts.entry(handle).or_default() += wire.points.len();
                *wire_counts.entry(handle).or_default() += 1;
                if !regular {
                    ineligible.insert(handle);
                }
            }
        }
        let dense_min = if wire_counts.len() > 2048 { 0 } else { MIN_POINTS };
        wire_counts.retain(|h, _| {
            !ineligible.contains(h) && counts.get(h).copied().unwrap_or(0) >= dense_min
        });
        wire_counts.values().sum::<usize>() as u64
    };
    let new_one = |parsed: &[Option<(u64, bool)>], wires: &[&WireModel]| {
        let mut counts: FxHashMap<u64, (usize, usize, bool)> = FxHashMap::default();
        for (wire, p) in wires.iter().zip(parsed.iter()) {
            if let Some((handle, regular)) = *p {
                let e = counts.entry(handle).or_default();
                e.0 += wire.points.len();
                e.1 += 1;
                e.2 |= !regular;
            }
        }
        let dense_min = if counts.len() > 2048 { 0 } else { MIN_POINTS };
        counts
            .values()
            .filter(|(pts, _, inelig)| !inelig && *pts >= dense_min)
            .map(|(_, c, _)| *c as u64)
            .sum()
    };
    assert_eq!(old_one(&parsed, &wire_refs), new_one(&parsed, &wire_refs));
    let iters = 100;
    let old = measure(iters, || old_one(black_box(&parsed), black_box(&wire_refs)));
    let new = measure(iters, || new_one(black_box(&parsed), black_box(&wire_refs)));
    report("highlight_wire_counts", old, new);
}

fn main() {
    case_highlight_wire_counts();
}
