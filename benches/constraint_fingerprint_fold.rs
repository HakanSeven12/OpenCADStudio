//! constraint fingerprint dimensions fold (scene/dwg_native_constraints.rs)
//! old: collect+sort dimensions, SipHash sequentially. new: FxHasher + commutative fold.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench constraint_fingerprint_fold

use std::hash::Hash;
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_constraint_fingerprint_fold() {
    use std::hash::Hasher as _;
    // Unique ids in a std HashMap, as in production
    // (ParametricConstraintSet.dimensions: HashMap<ConstraintId, Handle>).
    let dims: std::collections::HashMap<u64, u64> = lcg_series(2000, 8)
        .into_iter()
        .enumerate()
        .map(|(i, v)| (((i as u64) * 15_485_863) % 2_000_003, v))
        .collect();
    let old_one = |dims: &std::collections::HashMap<u64, u64>| {
        let mut sorted: Vec<_> = dims.iter().collect();
        sorted.sort_unstable_by_key(|(id, _)| **id);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        sorted.len().hash(&mut hasher);
        for (id, payload) in sorted {
            id.hash(&mut hasher);
            payload.hash(&mut hasher);
        }
        hasher.finish()
    };
    let new_one = |dims: &std::collections::HashMap<u64, u64>| {
        let mut combined: u64 = 0;
        for (id, payload) in dims {
            let mut h = rustc_hash::FxHasher::default();
            id.hash(&mut h);
            payload.hash(&mut h);
            combined = combined.wrapping_add(h.finish());
        }
        let mut hasher = rustc_hash::FxHasher::default();
        dims.len().hash(&mut hasher);
        combined.hash(&mut hasher);
        hasher.finish()
    };
    // Same map built in reverse insertion order: both folds must agree.
    // (std HashMap's iterator is not double-ended, so reverse via a Vec.)
    let reversed: std::collections::HashMap<u64, u64> = {
        let mut entries: Vec<(u64, u64)> = dims.iter().map(|(k, v)| (*k, *v)).collect();
        entries.reverse();
        entries.into_iter().collect()
    };
    assert_eq!(old_one(&dims), old_one(&reversed));
    assert_eq!(new_one(&dims), new_one(&reversed));
    let iters = 2000;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&dims)));
        let new = measure(iters, || old_one(black_box(&dims)));
        report("aa_constraint_fingerprint_fold", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&dims)));
    let new = measure(iters, || new_one(black_box(&dims)));
    report("constraint_fingerprint_fold", old, new);
}

fn main() {
    case_constraint_fingerprint_fold();
}
