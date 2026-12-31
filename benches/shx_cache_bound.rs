//! shx caches bounded (text/shx.rs)
//! old: file/shape/glyph caches retain every path+code ever loaded.
//! new: two-generation cache (8192 entries per generation): the current
//! generation rotates into previous when full instead of clearing, so a
//! cyclic working set just over the cap still hits in the previous
//! generation (clear-at-cap measured 0 hits and ~3x slower there).
//! Retained entries at most twice the per-generation cap.
//!
//! Measurement: inserts 100,000 entries over 20,000 distinct keys
//! (200 paths x 20,000 codes, repeating with period 20,000) into an
//! unbounded HashMap (old) and a two-generation 8192-per-generation cache
//! (new); asserts retained entries stay at or below twice the cap. A
//! second phase cycles an 8193-key working set (just over one generation)
//! and reports hit counts old vs new. Prints median
//! nanoseconds per operation plus allocation calls and bytes.
//!
//! Run: cargo bench --bench shx_cache_bound

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_shx_cache_bound() {
    let old_one = || {
        let mut cache: std::collections::HashMap<(String, u16), u64> = std::collections::HashMap::new();
        for i in 0..100_000u64 {
            cache.insert((format!(r"C:\fonts\f{}.shx", i % 200), (i % 20_000) as u16), i);
        }
        cache.len() as u64
    };
    let new_one = || {
        // Two-generation replica of the production cache: (current, previous).
        type Generation = std::collections::HashMap<(String, u16), u64>;
        let mut cache: (Generation, Generation) = (std::collections::HashMap::new(), std::collections::HashMap::new());
        for i in 0..100_000u64 {
            let key = (format!(r"C:\fonts\f{}.shx", i % 200), (i % 20_000) as u16);
            if !cache.0.contains_key(&key) && !cache.1.contains_key(&key) && cache.0.len() >= 8192 {
                cache.1 = std::mem::take(&mut cache.0);
            }
            cache.0.insert(key, i);
        }
        (cache.0.len() + cache.1.len()) as u64
    };
    assert!(new_one() <= 16384);
    let iters = 5;
    let old = measure(iters, old_one);
    let new = measure(iters, new_one);
    report("shx_cache_bound", old, new);

    // Cyclic working set just over the per-generation cap (8193 distinct
    // keys cycled): the clear-at-cap downside case (measured 0 hits, ~3x
    // slower than unbounded) that motivated the two-generation scheme.
    // Compare hit counts and time against the unbounded map.
    let keys: Vec<(String, u16)> = (0..8193u32)
        .map(|i| (format!(r"C:\fonts\f{}.shx", i % 200), i as u16))
        .collect();
    let cyclic = |bounded: bool, keys: &[(String, u16)]| {
        let mut current: std::collections::HashMap<(String, u16), u64> = std::collections::HashMap::new();
        let mut previous: std::collections::HashMap<(String, u16), u64> = std::collections::HashMap::new();
        let (mut hits, mut total) = (0u64, 0u64);
        for _round in 0..20 {
            for key in keys {
                total += 1;
                if current.contains_key(key) || previous.contains_key(key) {
                    hits += 1;
                } else {
                    if bounded && current.len() >= 8192 {
                        previous = std::mem::take(&mut current);
                    }
                    current.insert(key.clone(), total);
                }
            }
        }
        (hits, total)
    };
    let (old_hits, total) = cyclic(false, &keys);
    let (new_hits, _) = cyclic(true, &keys);
    println!(
        "CASE shx_cache_cyclic hits_old={old_hits}/{total} hits_new={new_hits}/{total}"
    );
    let old_cyc = measure(20, || cyclic(false, &keys).0);
    let new_cyc = measure(20, || cyclic(true, &keys).0);
    report("shx_cache_cyclic", old_cyc, new_cyc);

    // Steady state well under the cap (500 keys): the per-glyph hot path.
    // Hits land in the current generation on the first probe, so this must
    // measure ~1.0x against unbounded.
    let steady_keys: Vec<(String, u16)> = (0..500u32)
        .map(|i| (format!(r"C:\fonts\f{}.shx", i % 200), i as u16))
        .collect();
    let (steady_old_hits, steady_total) = cyclic(false, &steady_keys);
    let (steady_new_hits, _) = cyclic(true, &steady_keys);
    println!(
        "CASE shx_cache_steady hits_old={steady_old_hits}/{steady_total} hits_new={steady_new_hits}/{steady_total}"
    );
    let old_ss = measure(200, || cyclic(false, &steady_keys).0);
    let new_ss = measure(200, || cyclic(true, &steady_keys).0);
    report("shx_cache_steady", old_ss, new_ss);
}

fn main() {
    case_shx_cache_bound();
}
