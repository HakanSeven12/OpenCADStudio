//! arc refit entity borrow (update/viewport/pointer_move.rs)
//! old: grip original cloned per arc handle per move for a read-only refit.
//! new: borrow the original; only reads happen.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench arc_refit_borrow

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_arc_refit_borrow() {
    #[derive(Clone)]
    struct FakeEntity {
        points: Vec<[f64; 3]>,
    }
    let originals: Vec<(u64, FakeEntity)> = (0..8_u64)
        .map(|i| (i, FakeEntity { points: vec![[i as f64, 0.0, 0.0]; 4000] }))
        .collect();
    let old_one = |originals: &[(u64, FakeEntity)]| {
        let mut acc = 0u64;
        for handle in 0..8u64 {
            let original = originals
                .iter()
                .find(|(h, _)| *h == handle)
                .map(|(_, e)| e.clone());
            if let Some(original) = original {
                acc += original.points.iter().map(|p| p[0].to_bits()).sum::<u64>() % 7;
            }
        }
        acc
    };
    let new_one = |originals: &[(u64, FakeEntity)]| {
        let mut acc = 0u64;
        for handle in 0..8u64 {
            let original = originals.iter().find(|(h, _)| *h == handle).map(|(_, e)| e);
            if let Some(original) = original {
                acc += original.points.iter().map(|p| p[0].to_bits()).sum::<u64>() % 7;
            }
        }
        acc
    };
    assert_eq!(old_one(&originals), new_one(&originals));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&originals)));
    let new = measure(iters, || new_one(black_box(&originals)));
    report("arc_refit_borrow", old, new);
}

fn main() {
    case_arc_refit_borrow();
}
