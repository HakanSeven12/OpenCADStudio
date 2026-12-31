//! civil decode cache bounded (entities/civil.rs)
//! old: never-evicting HashMap (the file's own ponytail comment says so).
//! new: LruCache capped at 256 entries + FxHasher key hash.
//!
//! Measurement: inserts 100,000 entries over 97,000 distinct keys
//! (handle mod 1000 x tag mod 97) into an unbounded HashMap (old) and
//! an LruCache capped at 256 (new); asserts retained entries == 256.
//! Prints median nanoseconds per operation plus allocation calls
//! and bytes (counting allocator).
//!
//! Run: cargo bench --bench civil_cache_bound

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_civil_cache_bound() {
    use lru::LruCache;
    use std::num::NonZeroUsize;
    use std::sync::Arc;
    let old_one = || {
        let mut cache: std::collections::HashMap<(usize, usize, u64), Arc<Vec<u8>>> =
            std::collections::HashMap::new();
        for i in 0..100_000u64 {
            cache.insert(((i % 1000) as usize, 4096, i % 97), Arc::new(vec![0u8; 64]));
        }
        cache.len() as u64
    };
    let new_one = || {
        let mut cache: LruCache<(usize, usize, u64), Arc<Vec<u8>>> =
            LruCache::new(NonZeroUsize::new(256).unwrap());
        for i in 0..100_000u64 {
            cache.put(((i % 1000) as usize, 4096, i % 97), Arc::new(vec![0u8; 64]));
        }
        cache.len() as u64
    };
    assert_eq!(new_one(), 256);
    let iters = 5;
    let old = measure(iters, old_one);
    let new = measure(iters, new_one);
    report("civil_cache_bound", old, new);
}

fn main() {
    case_civil_cache_bound();
}
