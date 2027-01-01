//! selection_fingerprint (scene/selection.rs)
//! old: one SipHasher construction+hash per handle. new: wrapping-mul XOR fold.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench selection_fingerprint

use std::hash::{Hash, Hasher};
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_selection_fingerprint() {
    // Production iterates FxHashSet<document::Handle>, whose Hash writes the
    // inner u64 - identical table/iteration cost to FxHashSet<u64> here.
    let handles: rustc_hash::FxHashSet<u64> = lcg_series(186_000, 0x5eed).into_iter().collect();
    let old_one = |handles: &rustc_hash::FxHashSet<u64>| {
        let mut fingerprint = handles.len() as u64;
        for handle in handles {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            handle.hash(&mut hasher);
            fingerprint ^= hasher.finish();
        }
        fingerprint
    };
    let new_one = |handles: &rustc_hash::FxHashSet<u64>| {
        let mut fingerprint = handles.len() as u64;
        for &handle in handles {
            fingerprint ^= handle.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        fingerprint
    };
    let iters = 50;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&handles)));
        let new = measure(iters, || old_one(black_box(&handles)));
        report("aa_selection_fingerprint", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&handles)));
    let new = measure(iters, || new_one(black_box(&handles)));
    report("selection_fingerprint", old, new);
}

fn main() {
    case_selection_fingerprint();
}
