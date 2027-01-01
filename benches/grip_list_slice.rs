//! grip list clone -> slice (app/view/mod.rs)
//! old: Vec<GripDef> deep-cloned every frame of a drag (to project it).
//! new: project the borrowed slice directly.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench grip_list_slice

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_grip_list_slice() {
    // Sized to match production GripDef (112 bytes), and the projection
    // below does representative per-grip float work on both sides, so the
    // clone fraction is comparable to production (an earlier version used
    // a 136-byte replica and a handle+id sum, inflating the speedup).
    #[derive(Clone, Copy)]
    struct GripDef {
        handle: u64,
        id: u32,
        world: [f64; 3],
        #[allow(dead_code)] // reason: only copied with the value, as in the measured code
        extra: [u64; 9],
    }
    assert_eq!(std::mem::size_of::<GripDef>(), 112);
    let grips: Vec<GripDef> = (0..4096)
        .map(|i| GripDef { handle: i, id: i as u32, world: [i as f64, 0.0, 0.0], extra: [0; 9] })
        .collect();
    let project = |list: &[GripDef]| -> u64 {
        list.iter()
            .map(|g| {
                let sx = g.world[0] * 1.5 - g.world[1] * 0.25 + 800.0;
                let sy = g.world[1] * 1.5 + g.world[2] * 0.25 + 600.0;
                (sx.to_bits() ^ sy.to_bits()) + g.handle + g.id as u64
            })
            .sum()
    };
    let old_one = |grips: &[GripDef]| {
        let list = grips.to_vec();
        project(&list)
    };
    let new_one = |grips: &[GripDef]| project(grips);
    assert_eq!(old_one(&grips), new_one(&grips));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&grips)));
    let new = measure(iters, || new_one(black_box(&grips)));
    report("grip_list_slice", old, new);
}

fn main() {
    case_grip_list_slice();
}
