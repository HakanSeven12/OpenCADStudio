//! grip overlay collects capacity (app/view/mod.rs)
//! old: owned_grips/markers collect from capacity 0 (doubling reallocs) per frame.
//! new: extend into with_capacity(screen_grips.len()) vectors.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench grip_overlay_capacity

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_grip_overlay_capacity() {
    #[derive(Clone, Copy)]
    struct Grip {
        screen: (f64, f64),
        mid: bool,
    }
    let grips: Vec<Grip> = (0..4096)
        .map(|i| Grip { screen: (i as f64 % 800.0, i as f64 % 600.0), mid: i % 3 == 0 })
        .collect();
    let old_one = |grips: &[Grip]| {
        let owned: Vec<(usize, f64)> = grips
            .iter()
            .enumerate()
            .filter_map(|(i, g)| ((g.screen.0).is_finite()).then_some((i, g.screen.0)))
            .collect();
        let markers: Vec<(usize, f64, bool)> = grips
            .iter()
            .enumerate()
            .filter(|(_, g)| g.screen.0.is_finite())
            .map(|(i, g)| (i, g.screen.0, g.mid))
            .collect();
        owned.len() as u64 + markers.len() as u64
    };
    let new_one = |grips: &[Grip]| {
        let mut owned: Vec<(usize, f64)> = Vec::with_capacity(grips.len());
        owned.extend(
            grips
                .iter()
                .enumerate()
                .filter_map(|(i, g)| ((g.screen.0).is_finite()).then_some((i, g.screen.0))),
        );
        let mut markers: Vec<(usize, f64, bool)> = Vec::with_capacity(grips.len());
        markers.extend(
            grips
                .iter()
                .enumerate()
                .filter(|(_, g)| g.screen.0.is_finite())
                .map(|(i, g)| (i, g.screen.0, g.mid)),
        );
        owned.len() as u64 + markers.len() as u64
    };
    assert_eq!(old_one(&grips), new_one(&grips));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&grips)));
    let new = measure(iters, || new_one(black_box(&grips)));
    report("grip_overlay_capacity", old, new);
}

fn main() {
    case_grip_overlay_capacity();
}
