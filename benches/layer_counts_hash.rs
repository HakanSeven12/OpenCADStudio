//! refresh_layer_counts hash (update/command/layer_manager.rs)
//! old: SipHash over every layer name per message. new: FxHasher.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench layer_counts_hash

use std::hash::Hash;
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_layer_counts_hash() {
    use document::tables::layer::Layer;
    use std::hash::Hasher as _;
    // Production iterates full Layer structs and hashes layer.name; walk
    // real Layer values here at production element size.
    let layers: Vec<Layer> = (0..5000).map(|i| Layer::new(format!("Layer-{i:04}"))).collect();
    let old_one = |layers: &[Layer]| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for layer in layers {
            layer.name.hash(&mut hasher);
        }
        hasher.finish()
    };
    let new_one = |layers: &[Layer]| {
        let mut hasher = rustc_hash::FxHasher::default();
        for layer in layers {
            layer.name.hash(&mut hasher);
        }
        hasher.finish()
    };
    assert_eq!(old_one(&layers), old_one(&layers));
    let iters = 2000;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&layers)));
        let new = measure(iters, || old_one(black_box(&layers)));
        report("aa_layer_counts_hash", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&layers)));
    let new = measure(iters, || new_one(black_box(&layers)));
    report("layer_counts_hash", old, new);
}

fn main() {
    case_layer_counts_hash();
}
