//! sysfont families Arc snapshot (text/sysfont.rs)
//! old: canonical resolution clones the whole Vec<String> per miss.
//! new: Arc snapshot bump; the Vec is cloned only by the pub families() API.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench sysfont_families_snapshot

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_sysfont_families_snapshot() {
    let families: Vec<String> = (0..2000).map(|i| format!("Family-{i:04}")).collect();
    let old_one = |families: &[String]| {
        let snapshot: Vec<String> = families.to_vec();
        snapshot.iter().filter(|n| n.eq_ignore_ascii_case("family-1999")).count() as u64
    };
    let arc = std::sync::Arc::new(families);
    let new_one = |arc: &std::sync::Arc<Vec<String>>| {
        let snapshot = std::sync::Arc::clone(arc);
        snapshot.iter().filter(|n| n.eq_ignore_ascii_case("family-1999")).count() as u64
    };
    assert_eq!(old_one(&arc), new_one(&arc));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&arc)));
    let new = measure(iters, || new_one(black_box(&arc)));
    report("sysfont_families_snapshot", old, new);
}

fn main() {
    case_sysfont_families_snapshot();
}
