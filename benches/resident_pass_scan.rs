//! resident patch face/text scan merge (scene/resident_wires.rs)
//! old: two any() scans over every changed run. new: one pass computing both flags.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench resident_pass_scan

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_resident_pass_scan() {
    // Element shaped like production access: two Vec headers (fill_tris,
    // text_verts) inside a WireModel-sized (~208B) stride, so the scan
    // touches the same cache-line pattern as the real WireGeom fields.
    #[derive(Clone)]
    struct FakeWire {
        fill_tris: Vec<u32>,
        text_verts: Vec<u32>,
        _pad: [u8; 160],
    }
    let owned: Vec<FakeWire> = vec![
        FakeWire {
            fill_tris: Vec::new(),
            text_verts: Vec::new(),
            _pad: [0; 160],
        };
        100_000
    ];
    let ranges: Vec<(usize, usize)> = (0..2000).map(|i| (i * 50, 50)).collect();
    let old_one = |owned: &[FakeWire], ranges: &[(usize, usize)]| {
        let face = ranges
            .iter()
            .any(|&(s, l)| owned[s..s + l].iter().any(|w| !w.fill_tris.is_empty()));
        let text = ranges
            .iter()
            .any(|&(s, l)| owned[s..s + l].iter().any(|w| !w.text_verts.is_empty()));
        face as u64 + text as u64
    };
    let new_one = |owned: &[FakeWire], ranges: &[(usize, usize)]| {
        let (mut face, mut text) = (false, false);
        for &(s, l) in ranges {
            for w in &owned[s..s + l] {
                face |= !w.fill_tris.is_empty();
                text |= !w.text_verts.is_empty();
                if face && text {
                    break;
                }
            }
            if face && text {
                break;
            }
        }
        face as u64 + text as u64
    };
    assert_eq!(old_one(&owned, &ranges), new_one(&owned, &ranges));
    let iters = 200;
    let old = measure(iters, || old_one(black_box(&owned), black_box(&ranges)));
    let new = measure(iters, || new_one(black_box(&owned), black_box(&ranges)));
    report("resident_pass_scan", old, new);
}

fn main() {
    case_resident_pass_scan();
}
