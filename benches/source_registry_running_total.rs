//! evict_oldest_sources running total (media/pdf_source.rs)
//! old: re-sums every source's length on every insert (O(N) under lock).
//! new: running total maintained by the two insert paths.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench source_registry_running_total

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_source_registry_running_total() {
    use std::collections::VecDeque;
    fn evict_old(
        sources: &mut std::collections::HashMap<String, std::sync::Arc<Vec<u8>>>,
        order: &mut VecDeque<String>,
        budget: usize,
    ) {
        let mut total: usize = sources.values().map(|b| b.len()).sum();
        while total > budget && sources.len() > 1 {
            let Some(oldest) = order.pop_front() else { break };
            if let Some(evicted) = sources.remove(&oldest) {
                total -= evicted.len();
            }
        }
    }
    fn evict_new(
        sources: &mut std::collections::HashMap<String, std::sync::Arc<Vec<u8>>>,
        order: &mut VecDeque<String>,
        budget: usize,
        total: &mut usize,
    ) {
        while *total > budget && sources.len() > 1 {
            let Some(oldest) = order.pop_front() else { break };
            if let Some(evicted) = sources.remove(&oldest) {
                *total -= evicted.len();
            }
        }
    }
    let budget = 8 * 1024 * 1024;
    let mk = |i: usize| (format!("src_{i}.bin"), std::sync::Arc::new(vec![0u8; 1024]));
    let old_one = || {
        let mut sources = std::collections::HashMap::new();
        let mut order = VecDeque::new();
        for i in 0..10_000 {
            let (name, bytes) = mk(i);
            if !sources.contains_key(&name) {
                order.push_back(name.clone());
            }
            sources.insert(name, bytes);
            evict_old(&mut sources, &mut order, budget);
        }
        sources.len() as u64
    };
    let new_one = || {
        let mut sources = std::collections::HashMap::new();
        let mut order = VecDeque::new();
        let mut total = 0usize;
        for i in 0..10_000 {
            let (name, bytes) = mk(i);
            if !sources.contains_key(&name) {
                order.push_back(name.clone());
            }
            total += bytes.len();
            sources.insert(name, bytes);
            evict_new(&mut sources, &mut order, budget, &mut total);
        }
        sources.len() as u64
    };
    assert_eq!(old_one(), new_one());
    let iters = 5;
    let old = measure(iters, old_one);
    let new = measure(iters, new_one);
    report("source_registry_running_total", old, new);
}

fn main() {
    case_source_registry_running_total();
}
