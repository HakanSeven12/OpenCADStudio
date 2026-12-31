//! source registry retention (upstreamed fix)
//! old: every registered source's compressed bytes retained for process life.
//! new: byte-budgeted FIFO eviction with running total (256MiB default in
//! production; scaled to 8MiB here). Metric: retained bytes after 1000
//! registrations of 256KiB each.
//!
//! Metric: retained bytes after 1000 registrations of 256KiB sources;
//! asserts the new side stays within the 8MiB budget. Time and
//! allocation figures are the insert/evict loop cost on both sides
//! (allocations are dominated by the registered payloads themselves).
//! Prints median nanoseconds per operation plus allocation calls and
//! bytes (counting allocator).
//!
//! Run: cargo bench --bench source_registry_retention

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_source_registry_retention() {
    use std::collections::VecDeque;
    use std::sync::Arc;
    let budget = 8 * 1024 * 1024;
    let old_one = || {
        let mut sources: std::collections::HashMap<String, Arc<Vec<u8>>> =
            std::collections::HashMap::new();
        let mut order: VecDeque<String> = VecDeque::new();
        for i in 0..1000 {
            let name = format!("img_{i}.png");
            if !sources.contains_key(&name) {
                order.push_back(name.clone());
            }
            sources.insert(name, Arc::new(vec![0u8; 256 * 1024]));
        }
        let _ = &order;
        sources.values().map(|v| v.len()).sum::<usize>() as u64
    };
    let new_one = || {
        let mut sources: std::collections::HashMap<String, Arc<Vec<u8>>> =
            std::collections::HashMap::new();
        let mut order: VecDeque<String> = VecDeque::new();
        let mut total = 0usize;
        for i in 0..1000 {
            let name = format!("img_{i}.png");
            if !sources.contains_key(&name) {
                order.push_back(name.clone());
            }
            let bytes = Arc::new(vec![0u8; 256 * 1024]);
            total += bytes.len();
            sources.insert(name, bytes);
            while total > budget && sources.len() > 1 {
                let Some(oldest) = order.pop_front() else { break };
                if let Some(evicted) = sources.remove(&oldest) {
                    total -= evicted.len();
                }
            }
        }
        sources.values().map(|v| v.len()).sum::<usize>() as u64
    };
    let retained_old = old_one();
    let retained_new = new_one();
    assert!(retained_new <= budget as u64 + 256 * 1024, "retained_new={retained_new}");
    let iters = 3;
    let old = measure(iters, old_one);
    let new = measure(iters, new_one);
    println!("CASE source_registry_retention retained_old={retained_old} retained_new={retained_new}");
    report("source_registry_retention", old, new);
}

fn main() {
    case_source_registry_retention();
}
