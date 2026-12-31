//! crowded segment-mid grid skip (app/view/mod.rs + pick/grip.rs)
//! old: collect (point,is_mid) pairs and build the cell grid even when no
//! grip is a segment mid (result provably all-false). new: any() check first.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench crowded_mid_skip

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_crowded_mid_skip() {
    #[derive(Clone, Copy)]
    struct Pt {
        x: f64,
        y: f64,
    }
    fn crowded(points: &[(Option<Pt>, bool)]) -> Vec<bool> {
        const CELL: f64 = 12.0;
        let cell = |p: Pt| ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64);
        let mut grid: rustc_hash::FxHashMap<(i64, i64), Vec<Pt>> = Default::default();
        for (p, mid) in points {
            if let (Some(p), false) = (p, *mid) {
                grid.entry(cell(*p)).or_default().push(*p);
            }
        }
        points
            .iter()
            .map(|(p, mid)| {
                let Some(p) = p.filter(|_| *mid && !grid.is_empty()) else {
                    return false;
                };
                let (cx, cy) = cell(p);
                (cx - 1..=cx + 1).any(|x| {
                    (cy - 1..=cy + 1).any(|y| {
                        grid.get(&(x, y))
                            .is_some_and(|near| near.iter().any(|q| (q.x - p.x).hypot(q.y - p.y) < CELL))
                    })
                })
            })
            .collect()
    }
    let grips: Vec<(Pt, bool)> = (0..4096)
        .map(|i| (Pt { x: i as f64 % 500.0, y: i as f64 % 300.0 }, false))
        .collect();
    let old_one = |grips: &[(Pt, bool)]| {
        let pts: Vec<(Option<Pt>, bool)> = grips.iter().map(|(p, m)| (Some(*p), *m)).collect();
        crowded(&pts).iter().filter(|b| **b).count() as u64
    };
    let new_one = |grips: &[(Pt, bool)]| {
        if grips.iter().any(|(_, mid)| *mid) {
            let pts: Vec<(Option<Pt>, bool)> = grips.iter().map(|(p, m)| (Some(*p), *m)).collect();
            crowded(&pts).iter().filter(|b| **b).count() as u64
        } else {
            0
        }
    };
    assert_eq!(old_one(&grips), new_one(&grips));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&grips)));
    let new = measure(iters, || new_one(black_box(&grips)));
    report("crowded_mid_skip", old, new);
}

fn main() {
    case_crowded_mid_skip();
}
