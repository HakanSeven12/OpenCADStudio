//! preview transform identity (display/wire_model.rs)
//! old: Arc::make_mut deep-clones WireGeom even for delta=0/factor=1.
//! new: identity early-return keeps the shared Arc; tangents mutated in place.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench preview_transform_identity

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_preview_transform_identity() {
    use std::sync::Arc;
    let geom = Arc::new(vec![[1.5f64, 2.5, 3.5]; 10_000]);
    let tangents: Vec<Vec<[f64; 3]>> = (0..50).map(|_| vec![[1.0, 0.0, 0.0]; 200]).collect();
    let old_one = |geom: &Arc<Vec<[f64; 3]>>, tangents: &[Vec<[f64; 3]>]| {
        let mut g = geom.clone();
        Arc::make_mut(&mut g).iter_mut().for_each(|p| {
            p[0] += 0.0;
            p[1] += 0.0;
            p[2] += 0.0;
        });
        // WireModel::clone already cloned the tangent Vec; the old code then
        // discarded it and collected a fresh transformed Vec from `self`.
        let cloned = tangents.to_vec();
        let tg: Vec<Vec<[f64; 3]>> = cloned
            .iter()
            .map(|t| {
                let mut v = t.clone();
                v.iter_mut().for_each(|p| p[0] += 0.0);
                v
            })
            .collect();
        g.len() as u64 + g[0][0].to_bits() + tg.first().map_or(0, |t| t[0][0].to_bits())
    };
    let new_one = |geom: &Arc<Vec<[f64; 3]>>, tangents: &[Vec<[f64; 3]>]| {
        let g = geom.clone(); // identity: shared geom kept as-is
        let mut tg = tangents.to_vec();
        for t in &mut tg {
            t.iter_mut().for_each(|p| p[0] += 0.0);
        }
        g.len() as u64 + g[0][0].to_bits() + tg.first().map_or(0, |t| t[0][0].to_bits())
    };
    assert_eq!(old_one(&geom, &tangents), new_one(&geom, &tangents));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&geom), black_box(&tangents)));
    let new = measure(iters, || new_one(black_box(&geom), black_box(&tangents)));
    report("preview_transform_identity", old, new);
}

fn main() {
    case_preview_transform_identity();
}
