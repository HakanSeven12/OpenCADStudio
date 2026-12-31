//! vector sheet/raster caches budgeted (media/vector/mod.rs)
//! old: unbounded HashMaps retain every sheet (full parsed geometry) and
//! every DWF raster at every size forever. new: BudgetedRasterCache (64MiB).
//!
//! Measurement: inserts the same entries into an unbounded HashMap (old)
//! and a BudgetedRasterCache (new), asserting the new
//! side stays within budget. Retained figures are payload sums / the
//! cache byte accounting, not live process bytes. Prints median
//! nanoseconds per operation plus allocation calls and bytes.
//!
//! Run: cargo bench --bench dwf_dgn_cache_budget

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_dwf_dgn_cache_budget() {
    use ocs_model::media::pdf_source::BudgetedRasterCache;
    use std::sync::Arc;
    let budget = 8 * 1024 * 1024;
    let old_one = || {
        let mut cache: std::collections::HashMap<(String, String), Option<Arc<Vec<u8>>>> =
            std::collections::HashMap::new();
        for i in 0..100 {
            cache.insert(
                (format!("file_{i}.dwf"), format!("sheet_{i}")),
                Some(Arc::new(vec![0u8; 1024 * 1024])),
            );
        }
        cache.values().flatten().map(|v| v.len()).sum::<usize>() as u64
    };
    let new_one = || {
        let mut cache: BudgetedRasterCache<(String, String), Option<Arc<Vec<u8>>>> =
            BudgetedRasterCache::new();
        for i in 0..100 {
            let value: Option<Arc<Vec<u8>>> = Some(Arc::new(vec![0u8; 1024 * 1024]));
            let cost = value.as_ref().map_or(0, |v| v.len());
            cache.insert_with_budget(
                (format!("file_{i}.dwf"), format!("sheet_{i}")),
                value,
                cost,
                budget.max(cost),
            );
        }
        cache.bytes as u64
    };
    let retained_old = old_one();
    let retained_new = new_one();
    assert!(retained_new <= budget as u64 + 1024 * 1024, "retained {retained_new}");
    let iters = 5;
    let old = measure(iters, old_one);
    let new = measure(iters, new_one);
    println!("CASE dwf_dgn_cache_budget retained_old={retained_old} retained_new={retained_new}");
    report("dwf_dgn_cache_budget", old, new);
}

fn main() {
    case_dwf_dgn_cache_budget();
}
