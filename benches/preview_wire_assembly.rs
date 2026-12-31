//! preview assembly capacity + owned partition (scene/view/render.rs)
//! old: under-counted capacity + iter().cloned().partition clones every wire again.
//! new: exact capacity + into_iter().partition moves the owned Vec.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench preview_wire_assembly

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_preview_wire_assembly() {
    #[derive(Clone)]
    struct FakeWire {
        halo: bool,
        #[allow(dead_code)] // reason: only copied with the value, as in the measured code
        geom: std::sync::Arc<Vec<u64>>,
    }
    let sources: Vec<Vec<FakeWire>> = (0..5)
        .map(|s| {
            (0..1000)
                .map(|i| FakeWire {
                    halo: i % 10 == 0,
                    geom: std::sync::Arc::new(vec![i as u64; 100]),
                })
                .collect::<Vec<_>>()
                .into_iter()
                .chain(std::iter::once(FakeWire {
                    halo: false,
                    geom: std::sync::Arc::new(vec![s; 100]),
                }))
                .collect()
        })
        .collect();
    let old_one = |sources: &[Vec<FakeWire>]| {
        let mut v: Vec<FakeWire> = Vec::with_capacity(1 + sources[0].len());
        for src in sources {
            v.extend(src.iter().cloned());
        }
        let (halo, drawn): (Vec<FakeWire>, Vec<FakeWire>) =
            v.iter().cloned().partition(|w| w.halo);
        drawn.len() as u64 + halo.len() as u64
    };
    let new_one = |sources: &[Vec<FakeWire>]| {
        let cap: usize = sources.iter().map(Vec::len).sum();
        let mut v: Vec<FakeWire> = Vec::with_capacity(cap);
        for src in sources {
            v.extend(src.iter().cloned());
        }
        let (halo, drawn): (Vec<FakeWire>, Vec<FakeWire>) =
            v.into_iter().partition(|w| w.halo);
        drawn.len() as u64 + halo.len() as u64
    };
    assert_eq!(old_one(&sources), new_one(&sources));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&sources)));
    let new = measure(iters, || new_one(black_box(&sources)));
    report("preview_wire_assembly", old, new);
}

fn main() {
    case_preview_wire_assembly();
}
