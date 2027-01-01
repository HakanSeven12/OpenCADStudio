//! menu-grip entity clones (update/viewport/pointer_move.rs)
//! old: find clones the entity, then candidate clones it again. new: borrow, clone once.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench menu_grip_candidate_clone

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_menu_grip_candidate_clone() {
    #[derive(Clone)]
    struct FakeEntity {
        points: Vec<[f64; 3]>,
        #[allow(dead_code)] // reason: only copied with the value, as in the measured code
        attrs: Vec<String>,
    }
    let originals: Vec<(u64, FakeEntity)> = (0..30)
        .map(|i| {
            (
                i,
                FakeEntity {
                    points: vec![[1.0, 2.0, 3.0]; 5000],
                    attrs: (0..40).map(|a| format!("attr_{a}")).collect(),
                },
            )
        })
        .collect();
    let old_one = |originals: &[(u64, FakeEntity)]| {
        let original = originals.iter().find(|(h, _)| *h == 17).map(|(_, e)| e.clone());
        let mut acc = 0u64;
        if let Some(original) = original {
            let mut candidate = original.clone();
            candidate.points[0][0] += 1.0;
            acc += candidate.points.len() as u64;
        }
        acc
    };
    let new_one = |originals: &[(u64, FakeEntity)]| {
        let original = originals.iter().find(|(h, _)| *h == 17).map(|(_, e)| e);
        let mut acc = 0u64;
        if let Some(original) = original {
            let mut candidate = original.clone();
            candidate.points[0][0] += 1.0;
            acc += candidate.points.len() as u64;
        }
        acc
    };
    assert_eq!(old_one(&originals), new_one(&originals));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&originals)));
    let new = measure(iters, || new_one(black_box(&originals)));
    report("menu_grip_candidate_clone", old, new);
}

fn main() {
    case_menu_grip_candidate_clone();
}
