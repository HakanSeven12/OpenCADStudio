//! block_cache changed-name membership
//! old: uppercase HashSet + to_ascii_uppercase per key on miss. new: eq_ignore_ascii_case scan (small changed set).
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench block_cache_uppercase

use std::collections::{HashSet};
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_block_cache_uppercase() {
    let keys: Vec<String> = (0..5000).map(|i| format!("Block_{i}")).collect();
    let changed: Vec<String> = vec!["door_double".into(), "WINDOW-1".into(), "arch_title".into()];
    let old_one = |keys: &[String], changed: &[String]| {
        let changed_upper: HashSet<String> =
            changed.iter().map(|name| name.to_ascii_uppercase()).collect();
        keys.iter()
            .filter(|name| {
                changed_upper.contains(name.as_str())
                    || changed_upper.contains(&name.to_ascii_uppercase())
            })
            .count() as u64
    };
    let new_one = |keys: &[String], changed: &[String]| {
        keys.iter()
            .filter(|name| changed.iter().any(|c| c.eq_ignore_ascii_case(name.as_str())))
            .count() as u64
    };
    assert_eq!(old_one(&keys, &changed), new_one(&keys, &changed));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&keys), black_box(&changed)));
    let new = measure(iters, || new_one(black_box(&keys), black_box(&changed)));
    report("block_cache_uppercase", old, new);
}

fn main() {
    case_block_cache_uppercase();
}
