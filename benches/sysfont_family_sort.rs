//! sysfont family sort (text/sysfont.rs)
//! old: sort_by_key recomputes the lowercase key per comparison. new: sort_by_cached_key.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench sysfont_family_sort

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_sysfont_family_sort() {
    let mut base: Vec<String> = (0..2000)
        .map(|i| {
            if i % 2 == 0 {
                format!("FontFamily-{i:04}")
            } else {
                format!("fontfamily-{i:04}")
            }
        })
        .collect();
    base.reverse();
    let old_one = |base: &[String]| {
        let mut families: Vec<String> = base.to_vec();
        families.sort_by_key(|n| n.to_lowercase());
        families.dedup();
        families.len() as u64 + families.first().map_or(0, |s| s.len() as u64)
    };
    let new_one = |base: &[String]| {
        let mut families: Vec<String> = base.to_vec();
        families.sort_by_cached_key(|n| n.to_lowercase());
        families.dedup();
        families.len() as u64 + families.first().map_or(0, |s| s.len() as u64)
    };
    let mut a = base.clone();
    let mut b = base.clone();
    a.sort_by_key(|n| n.to_lowercase());
    b.sort_by_cached_key(|n| n.to_lowercase());
    assert_eq!(a, b);
    assert_eq!(old_one(&base), new_one(&base));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&base)));
    let new = measure(iters, || new_one(black_box(&base)));
    report("sysfont_family_sort", old, new);
}

fn main() {
    case_sysfont_family_sort();
}
