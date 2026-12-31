//! from_run_refs collect elimination (scene/pipeline/mod.rs)
//! old: Vec<&WireModel> collected per run before from_run_refs. new: from_run over the slice.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench wire_run_slice_upload

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_wire_run_slice_upload() {
    let wires: Vec<u64> = lcg_series(100_000, 6);
    let kinds: Vec<u8> = wires.iter().map(|v| (v % 4) as u8).collect();
    let old_one = |wires: &[u64], kinds: &[u8]| {
        let mut acc = 0u64;
        let mut i = 0;
        while i < wires.len() {
            if kinds[i] >= 2 {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < wires.len() && kinds[j] == kinds[i] {
                j += 1;
            }
            let refs: Vec<&u64> = wires[i..j].iter().collect();
            acc += refs.iter().map(|w| **w).sum::<u64>() % 1000;
            i = j;
        }
        acc
    };
    let new_one = |wires: &[u64], kinds: &[u8]| {
        let mut acc = 0u64;
        let mut i = 0;
        while i < wires.len() {
            if kinds[i] >= 2 {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < wires.len() && kinds[j] == kinds[i] {
                j += 1;
            }
            acc += wires[i..j].iter().sum::<u64>() % 1000;
            i = j;
        }
        acc
    };
    assert_eq!(old_one(&wires, &kinds), new_one(&wires, &kinds));
    let iters = 50;
    let old = measure(iters, || old_one(black_box(&wires), black_box(&kinds)));
    let new = measure(iters, || new_one(black_box(&wires), black_box(&kinds)));
    report("wire_run_slice_upload", old, new);
}

fn main() {
    case_wire_run_slice_upload();
}
