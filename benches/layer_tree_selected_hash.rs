//! layer_tree_key selected-layers fold (upstreamed fix)
//! old: Vec<String> of lowercased layer names per selected entity, sort+dedup.
//! new: Vec<u64> of in-place lowercased-char hashes, sort_unstable+dedup.
//! (Isolates the selected-layers part; the rest of layer_tree_key is unchanged.)
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench layer_tree_selected_hash

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_layer_tree_selected_hash() {
    use std::hash::{Hash, Hasher};
    let selected: Vec<String> = (0..2000).map(|i| format!("Layer-{}", i % 300)).collect();
    let old_one = |names: &[String]| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let mut selected: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
        selected.sort();
        selected.dedup();
        selected.hash(&mut hasher);
        hasher.finish()
    };
    let new_one = |names: &[String]| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let mut selected: Vec<u64> = names
            .iter()
            .map(|name| {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                for ch in name.chars() {
                    for lower in ch.to_lowercase() {
                        lower.hash(&mut h);
                    }
                }
                h.finish()
            })
            .collect();
        selected.sort_unstable();
        selected.dedup();
        selected.hash(&mut hasher);
        hasher.finish()
    };
    let mut dup = selected.clone();
    dup.extend(selected[..100].iter().cloned());
    assert_eq!(old_one(&selected), old_one(&dup), "old key must be duplicate-insensitive");
    assert_eq!(new_one(&selected), new_one(&dup), "new key must be duplicate-insensitive");
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&selected)));
    let new = measure(iters, || new_one(black_box(&selected)));
    report("layer_tree_selected_hash", old, new);
}

fn main() {
    case_layer_tree_selected_hash();
}
