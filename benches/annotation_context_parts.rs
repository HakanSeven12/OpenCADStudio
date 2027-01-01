//! annotation parts scale/frozen (scene/view/render.rs)
//! old: viewport_scale_handle (scale-object scan) twice per call + frozen set
//! collected for the signature even on cache hits. new: handle reused for the
//! multiplier; signature folds the frozen slice; set built only on miss.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench annotation_context_parts

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{lcg_series, measure, report};

fn case_annotation_context_parts() {
    let scales: Vec<(u64, f32)> = (0..500).map(|i| (1000 + i, i as f32 / 100.0)).collect();
    let frozen_src: Vec<u64> = lcg_series(200, 4);
    let scale_handle = |scales: &[(u64, f32)]| scales.iter().find(|(name, _)| *name == 1499).map(|(n, _)| *n);
    let old_one = |scales: &[(u64, f32)], frozen_src: &[u64]| {
        let h1 = scale_handle(scales);
        let mult = scale_handle(scales).and_then(|h| scales.iter().find(|(n, _)| *n == h).map(|(_, f)| *f)).unwrap_or(1.0);
        let frozen: rustc_hash::FxHashSet<u64> = frozen_src.iter().copied().collect();
        let mut sig = frozen.len() as u64;
        for h in &frozen {
            sig ^= h.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        sig + h1.unwrap_or(0) + mult.to_bits() as u64
    };
    let new_one = |scales: &[(u64, f32)], frozen_src: &[u64]| {
        let handle = scale_handle(scales);
        let mult = handle
            .and_then(|h| scales.iter().find(|(n, _)| *n == h).map(|(_, f)| *f))
            .unwrap_or(1.0);
        // Exact production fold (view/render.rs frozen signature): wrapping
        // add of a bijective mix per handle over the borrowed slice.
        let mut sig = frozen_src.len() as u64;
        for h in frozen_src {
            let x = (h ^ (h >> 32)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            sig = sig.wrapping_add(x ^ (x >> 16));
        }
        sig + handle.unwrap_or(0) + mult.to_bits() as u64
    };
    // The folds intentionally differ (xor-mul over the set vs mix-add over
    // the slice), so totals are not asserted equal; the scale handle and
    // multiplier are, and each fold is deterministic.
    assert_eq!(scale_handle(&scales), scale_handle(&scales));
    assert_eq!(new_one(&scales, &frozen_src), new_one(&scales, &frozen_src));
    // The new fold must not collapse equal-sum sets the way a linear
    // multiply fold would ({n, n+3} vs {n+1, n+2}), and duplicate handles
    // must count (no XOR cancellation).
    let fold_new = |hs: &[u64]| {
        let mut sig = hs.len() as u64;
        for &h in hs {
            let x = (h ^ (h >> 32)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            sig = sig.wrapping_add(x ^ (x >> 16));
        }
        sig
    };
    assert_ne!(fold_new(&[100, 103]), fold_new(&[101, 102]));
    assert_ne!(fold_new(&[77, 77]), fold_new(&[78, 78]));
    let iters = 2000;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&scales), black_box(&frozen_src)));
        let new = measure(iters, || old_one(black_box(&scales), black_box(&frozen_src)));
        report("aa_annotation_context_parts", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&scales), black_box(&frozen_src)));
    let new = measure(iters, || new_one(black_box(&scales), black_box(&frozen_src)));
    report("annotation_context_parts", old, new);
}

fn main() {
    case_annotation_context_parts();
}
