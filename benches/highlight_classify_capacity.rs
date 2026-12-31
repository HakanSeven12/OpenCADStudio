//! classify_highlight_wires capacities (pipeline/mod.rs)
//! old: four output Vecs grow from empty. new: exact pre-size from the materialized `per`.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench highlight_classify_capacity

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_highlight_classify_capacity() {
    // Production element sizes: CircleInstance 144 B, EllipseInstance 128 B.
    type Circ = [u64; 18];
    type Ell = [u64; 16];
    /// A wire's circles and ellipses, and whether it belongs to a block.
    type Shaped = (Option<Vec<Circ>>, Option<Vec<Ell>>, bool);
    let per: Vec<Shaped> = (0..20_000)
        .map(|i| match i % 5 {
            0 => (Some(vec![[1; 18]; 3]), None, false),
            1 => (None, Some(vec![[2; 16]; 2]), false),
            2 => (None, None, true),
            _ => (None, None, false),
        })
        .collect();
    let old_one = |per: &[Shaped]| {
        let mut circles: Vec<Circ> = Vec::new();
        let mut ellipses: Vec<Ell> = Vec::new();
        let mut regular: Vec<usize> = Vec::new();
        let mut blocks: Vec<usize> = Vec::new();
        for (idx, (wc, we, is_block)) in per.iter().enumerate() {
            if *is_block {
                blocks.push(idx);
                continue;
            }
            let shaped = wc.is_some() || we.is_some();
            if let Some(v) = wc {
                circles.extend(v.iter().copied());
            }
            if let Some(v) = we {
                ellipses.extend(v.iter().copied());
            }
            if !shaped {
                regular.push(idx);
            }
        }
        (circles.len() + ellipses.len() + regular.len() + blocks.len()) as u64
    };
    let new_one = |per: &[Shaped]| {
        let (c_tot, e_tot, r_tot, b_tot) =
            per.iter().fold((0usize, 0usize, 0usize, 0usize), |(c, e, r, b), (wc, we, is_block)| {
                (
                    c + wc.as_ref().map_or(0, Vec::len),
                    e + we.as_ref().map_or(0, Vec::len),
                    r + usize::from(!*is_block && wc.is_none() && we.is_none()),
                    b + usize::from(*is_block),
                )
            });
        let mut circles: Vec<Circ> = Vec::with_capacity(c_tot);
        let mut ellipses: Vec<Ell> = Vec::with_capacity(e_tot);
        let mut regular: Vec<usize> = Vec::with_capacity(r_tot);
        let mut blocks: Vec<usize> = Vec::with_capacity(b_tot);
        for (idx, (wc, we, is_block)) in per.iter().enumerate() {
            if *is_block {
                blocks.push(idx);
                continue;
            }
            let shaped = wc.is_some() || we.is_some();
            if let Some(v) = wc {
                circles.extend(v.iter().copied());
            }
            if let Some(v) = we {
                ellipses.extend(v.iter().copied());
            }
            if !shaped {
                regular.push(idx);
            }
        }
        (circles.len() + ellipses.len() + regular.len() + blocks.len()) as u64
    };
    assert_eq!(old_one(&per), new_one(&per));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&per)));
    let new = measure(iters, || new_one(black_box(&per)));
    report("highlight_classify_capacity", old, new);
}

fn main() {
    case_highlight_classify_capacity();
}
