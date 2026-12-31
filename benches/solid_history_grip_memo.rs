//! solid-history predicate memo (app/update/viewport/pointer_move.rs)
//! old: edit_operand materializes tree+leaves and clones the operation per grip.
//! new: last-handle memo (grips of one solid are consecutive).
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench solid_history_grip_memo

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_solid_history_grip_memo() {
    let tree: Vec<Vec<u64>> = (0..500u64).map(|i| vec![i; 200]).collect();
    let grips: Vec<u64> = {
        let mut v = Vec::new();
        for h in 0..20u64 {
            for _ in 0..25 {
                v.push(h);
            }
        }
        v
    };
    let edit_operand = |tree: &[Vec<u64>], handle: u64| -> Option<Vec<u64>> {
        let leaves: Vec<u64> = tree.iter().flatten().copied().collect();
        let _ = leaves.len();
        tree.get(handle as usize).cloned()
    };
    let old_one = |grips: &[u64]| {
        grips
            .iter()
            .filter(|&&h| edit_operand(&tree, h).is_some())
            .count() as u64
    };
    let new_one = |grips: &[u64]| {
        let mut last: Option<(u64, bool)> = None;
        grips
            .iter()
            .filter(|&&h| match last {
                Some((lh, v)) if lh == h => v,
                _ => {
                    let v = edit_operand(&tree, h).is_some();
                    last = Some((h, v));
                    v
                }
            })
            .count() as u64
    };
    assert_eq!(old_one(&grips), new_one(&grips));
    let iters = 50;
    let old = measure(iters, || old_one(black_box(&grips)));
    let new = measure(iters, || new_one(black_box(&grips)));
    report("solid_history_grip_memo", old, new);
}

fn main() {
    case_solid_history_grip_memo();
}
