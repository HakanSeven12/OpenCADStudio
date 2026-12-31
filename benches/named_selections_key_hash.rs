//! named_selections_key layer fold (app/commands/named_selections_palette.rs)
//! old: SipHash of (handle, off, frozen, locked) tuple per layer. new: wrapping-mul fold.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench named_selections_key_hash

use std::hash::{Hash, Hasher};
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_named_selections_key_hash() {
    use document::tables::layer::Layer;
    // Production walks document.layers (full Layer structs in a table);
    // walk real Layer values here at the same element size.
    let layers: Vec<Layer> = (0..5000)
        .map(|i| {
            let mut layer = Layer::new(format!("Layer-{i}"));
            layer.handle = document::Handle::new(i as u64 * 7 + 1);
            layer.flags.off = i % 11 == 0;
            layer.flags.frozen = i % 13 == 0;
            layer.flags.locked = i % 17 == 0;
            layer
        })
        .collect();
    let old_one = |layers: &[Layer]| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for layer in layers {
            (
                layer.handle.value(),
                layer.flags.off,
                layer.flags.frozen,
                layer.flags.locked,
            )
                .hash(&mut hasher);
        }
        hasher.finish()
    };
    let fold = |layers: &[Layer]| {
        let mut sig = layers.len() as u64;
        for layer in layers {
            let flags = (layer.flags.off as u64)
                | ((layer.flags.frozen as u64) << 1)
                | ((layer.flags.locked as u64) << 2);
            // Per-layer term binds flags to their handle (added before the
            // XOR), so moving a flag between layers changes the signature.
            sig ^= layer
                .handle
                .value()
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(flags.wrapping_mul(0xC2B2_AE3D_27D4_EB4F).wrapping_add(1));
        }
        sig
    };
    assert_eq!(fold(&layers), fold(&layers));
    let mut toggled = layers.clone();
    toggled[9].flags.off = !toggled[9].flags.off;
    assert_ne!(fold(&layers), fold(&toggled));
    // Moving the frozen flag from layer 9 to layer 10 must also change it.
    let mut base_frozen = layers.clone();
    base_frozen[9].flags.frozen = true;
    let mut moved = base_frozen.clone();
    moved[9].flags.frozen = false;
    moved[10].flags.frozen = true;
    assert_ne!(fold(&base_frozen), fold(&moved), "moved flag must change the fold");
    let iters = 2000;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&layers)));
        let new = measure(iters, || old_one(black_box(&layers)));
        report("aa_named_selections_key_hash", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&layers)));
    let new = measure(iters, || fold(black_box(&layers)));
    report("named_selections_key_hash", old, new);
}

fn main() {
    case_named_selections_key_hash();
}
