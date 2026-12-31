//! Batches::finalize WireName (scene/cache/block_cache.rs)
//! old: name.to_string().into() per wire. new: hoist one WireName, clone per wire.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench finalize_wirename

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

#[derive(Clone)]
enum WN {
    Inline(u8, [u8; 22]),
    Shared(std::sync::Arc<str>),
}
impl WN {
    fn as_str(&self) -> &str {
        match self {
            WN::Inline(len, bytes) => std::str::from_utf8(&bytes[..*len as usize]).unwrap_or_default(),
            WN::Shared(text) => text,
        }
    }
    fn from_str(text: &str) -> Self {
        if text.len() <= 22 {
            let mut bytes = [0; 22];
            bytes[..text.len()].copy_from_slice(text.as_bytes());
            WN::Inline(text.len() as u8, bytes)
        } else {
            WN::Shared(text.into())
        }
    }
    fn heap_bytes(&self) -> usize {
        match self {
            WN::Inline(..) => 0,
            WN::Shared(text) => text.len(),
        }
    }
}
impl From<String> for WN {
    fn from(text: String) -> Self {
        WN::from_str(text.as_str())
    }
}

fn case_finalize_wirename() {
    let batch_name = "Style|Block_123";
    let n = 50_000usize;
    let old_one = |n: usize| {
        let mut acc = 0u64;
        for _ in 0..n {
            let w: WN = batch_name.to_string().into();
            acc += w.heap_bytes() as u64 + w.as_str().len() as u64;
        }
        acc
    };
    let new_one = |n: usize| {
        let name = WN::from_str(batch_name);
        let mut acc = 0u64;
        for _ in 0..n {
            let w = name.clone();
            acc += w.heap_bytes() as u64 + w.as_str().len() as u64;
        }
        acc
    };
    assert_eq!(old_one(100), new_one(100));
    let iters = 20;
    let old = measure(iters, || old_one(black_box(n)));
    let new = measure(iters, || new_one(black_box(n)));
    report("finalize_wirename", old, new);
}

fn main() {
    case_finalize_wirename();
}
