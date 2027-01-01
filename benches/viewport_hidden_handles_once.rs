//! viewport_hidden_handles computed once (scene/view/render.rs)
//! Proxy: hidden-set build = collect 200 frozen handles into a set + a name-map probe.
//! old: built twice per content viewport per frame. new: built once, passed in.
//!
//! Proxy measurement: one hidden-set build (collecting 200 handles into
//! a set plus a name-map probe) is timed; old builds it twice per call,
//! new once. The production saving is structural (one build per
//! content viewport per frame instead of two identical builds), not
//! measured end-to-end here. Prints median nanoseconds per operation
//! plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench viewport_hidden_handles_once

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_viewport_hidden_handles_once() {
    let frozen: Vec<u64> = lcg_series(200, 3);
    let classes: std::collections::HashMap<&str, u64> = [("ACIDBLOCKREFERENCE", 7)].into_iter().collect();
    let build = |frozen: &[u64], classes: &std::collections::HashMap<&str, u64>| {
        let set: rustc_hash::FxHashSet<u64> = frozen.iter().copied().collect();
        let probe = classes.get("ACIDBLOCKREFERENCE").copied().unwrap_or(0);
        set.len() as u64 + probe
    };
    let old_one = |frozen: &[u64], classes: &std::collections::HashMap<&str, u64>| {
        build(frozen, classes) + build(frozen, classes)
    };
    let new_one = |frozen: &[u64], classes: &std::collections::HashMap<&str, u64>| {
        build(frozen, classes)
    };
    let iters = 20_000;
    let old = measure(iters, || old_one(black_box(&frozen), black_box(&classes)));
    let new = measure(iters, || new_one(black_box(&frozen), black_box(&classes)));
    report("viewport_hidden_handles_once", old, new);
}

fn main() {
    case_viewport_hidden_handles_once();
}
