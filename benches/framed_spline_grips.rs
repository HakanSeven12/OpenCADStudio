//! framed spline owners (app/view/mod.rs)
//! old: framed.contains() linear scan per grip + per-owner rescan of all grips.
//! new: seen-set for owners; single-pass grouping when many owners.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench framed_spline_grips

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_framed_spline_grips() {
    #[derive(Clone, Copy, PartialEq)]
    enum Shape {
        Circle,
        Square,
    }
    let grips: Vec<(u64, f64, Shape)> = (0..4096u64)
        .map(|i| {
            (
                i % 100,
                i as f64,
                if i % 2 == 0 { Shape::Circle } else { Shape::Square },
            )
        })
        .collect();
    let old_one = |grips: &[(u64, f64, Shape)]| {
        let mut framed: Vec<u64> = Vec::new();
        for (owner, _, _) in grips {
            if !framed.contains(owner) {
                framed.push(*owner);
            }
        }
        let mut acc = 0u64;
        for &handle in &framed {
            for shape in [Shape::Circle, Shape::Square] {
                let pts: Vec<f64> = grips
                    .iter()
                    .filter(|(o, _, s)| *o == handle && *s == shape)
                    .map(|(_, p, _)| *p)
                    .collect();
                acc += pts.len() as u64;
            }
        }
        acc
    };
    let new_one = |grips: &[(u64, f64, Shape)]| {
        let mut framed: Vec<u64> = Vec::new();
        let mut seen: rustc_hash::FxHashSet<u64> = rustc_hash::FxHashSet::default();
        for (owner, _, _) in grips {
            if seen.insert(*owner) {
                framed.push(*owner);
            }
        }
        let mut acc = 0u64;
        if framed.len() <= 2 {
            for &handle in &framed {
                for shape in [Shape::Circle, Shape::Square] {
                    let pts: Vec<f64> = grips
                        .iter()
                        .filter(|(o, _, s)| *o == handle && *s == shape)
                        .map(|(_, p, _)| *p)
                        .collect();
                    acc += pts.len() as u64;
                }
            }
            return acc;
        }
        let mut by_owner: rustc_hash::FxHashMap<u64, (Vec<f64>, Vec<f64>)> =
            rustc_hash::FxHashMap::default();
        for (owner, pos, shape) in grips {
            let entry = by_owner.entry(*owner).or_default();
            match shape {
                Shape::Circle => entry.0.push(*pos),
                Shape::Square => entry.1.push(*pos),
            }
        }
        for handle in &framed {
            if let Some((circles, squares)) = by_owner.get(handle) {
                acc += (circles.len() + squares.len()) as u64;
            }
        }
        acc
    };
    assert_eq!(old_one(&grips), new_one(&grips));
    let iters = 100;
    let old = measure(iters, || old_one(black_box(&grips)));
    let new = measure(iters, || new_one(black_box(&grips)));
    report("framed_spline_grips", old, new);
}

fn main() {
    case_framed_spline_grips();
}
