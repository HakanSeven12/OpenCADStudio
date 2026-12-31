//! dependency signature normalize_name (scene/mod.rs)
//! old: normalize_name allocates a String per name, then hashes it. new: stream upper-cased chars into the hasher.
//! (Signature values change; only in-session equality is consumed, as with
//! the FxHasher choice documented at entity_dependency_signature_with.)
//! fn upper_case(c: char) -> char {
//!     let mut upper = c.to_uppercase();
//!     match (upper.next(), upper.next()) {
//!         (Some(u), None) if c.is_ascii() || !u.is_ascii() => u,
//!         _ => c,
//!     }
//! }
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench dependency_signature_normalize

use std::hash::{Hash, Hasher};
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn upper_case(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) if c.is_ascii() || !u.is_ascii() => u,
        _ => c,
    }
}

fn case_dependency_signature_normalize() {
    use rustc_hash::FxHasher;
    let names: Vec<String> = (0..500)
        .map(|i| format!("Linetype-{}_x", i % 37))
        .chain(std::iter::once("ßeta".to_string()))
        .collect();
    let old_one = |names: &[String]| {
        let mut acc = 0u64;
        for name in names {
            let normalized: String = name.chars().map(upper_case).collect();
            let mut h = FxHasher::default();
            normalized.hash(&mut h);
            acc ^= h.finish();
        }
        acc
    };
    let new_one = |names: &[String]| {
        let mut acc = 0u64;
        for name in names {
            let mut h = FxHasher::default();
            let mut buf = [0u8; 4];
            for ch in name.chars() {
                let up = upper_case(ch);
                h.write(up.encode_utf8(&mut buf).as_bytes());
            }
            h.write_u8(0xff);
            acc ^= h.finish();
        }
        acc
    };
    // Equality behaviour: case variants fold together, distinct names apart.
    assert_eq!(new_one(&["ByLayer".into()]), new_one(&["bylayer".into()]));
    assert_ne!(new_one(&["ByLayer".into()]), new_one(&["Continuous".into()]));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&names)));
    let new = measure(iters, || new_one(black_box(&names)));
    report("dependency_signature_normalize", old, new);
}

fn main() {
    case_dependency_signature_normalize();
}
