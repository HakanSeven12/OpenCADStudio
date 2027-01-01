//! properties attr_key clone (app/properties.rs)
//! old: closure clones tag String per candidate comparison. new: borrowed (&str, usize) keys.
//! #[derive(Clone)]
//! struct Prop {
//!     field: &'static str,
//!     attr: Option<(String, usize)>, // tag, nth
//! }
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench properties_attr_key

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

#[derive(Clone)]
struct Prop {
    field: &'static str,
    attr: Option<(String, usize)>, // tag, nth
}

fn case_properties_attr_key() {
    let mk = |prefix: &str, n: usize| -> Vec<Prop> {
        (0..n)
            .map(|i| Prop {
                field: if i % 3 == 0 { "attr" } else { "other" },
                attr: (i % 3 == 0).then(|| (format!("{prefix}{}", i % 37), i / 37)),
            })
            .collect()
    };
    let acc = mk("TAG_", 200);
    let other = mk("TAG_", 200);
    let old_one = |acc: &[Prop], other: &[Prop]| {
        let mut hits = 0u64;
        for prop in acc.iter().filter(|p| p.attr.is_some()) {
            let attr_key = |p: &Prop| p.attr.clone();
            let key = attr_key(prop);
            if other
                .iter()
                .find(|o| o.field == prop.field && attr_key(o) == key)
                .is_some()
            {
                hits += 1;
            }
        }
        hits
    };
    let new_one = |acc: &[Prop], other: &[Prop]| {
        let mut hits = 0u64;
        for prop in acc.iter().filter(|p| p.attr.is_some()) {
            let key = prop.attr.as_ref().map(|(t, n)| (t.as_str(), *n));
            if other
                .iter()
                .find(|o| {
                    o.field == prop.field
                        && o.attr.as_ref().map(|(t, n)| (t.as_str(), *n)) == key
                })
                .is_some()
            {
                hits += 1;
            }
        }
        hits
    };
    assert_eq!(old_one(&acc, &other), new_one(&acc, &other));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&acc), black_box(&other)));
    let new = measure(iters, || new_one(black_box(&acc), black_box(&other)));
    report("properties_attr_key", old, new);
}

fn main() {
    case_properties_attr_key();
}
