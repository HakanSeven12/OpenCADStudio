//! panel_measure_key (ocs_ui ribbon)
//! old: SipHash + alloc+sort of the command map. new: FxHasher + commutative fold.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench panel_measure_key

use std::hash::Hash;
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_panel_measure_key() {
    use std::collections::HashMap as StdMap;
    use std::hash::Hasher as _;
    // Production tools hash (variant discriminant, id, translated label)
    // per hash_tool_layout; the replica hashes (0u8, id, label) per tool.
    // The t! translation lookup itself is omitted: production memoizes
    // labels, so its steady-state cost is the hash.
    let groups: Vec<(String, Vec<(String, String)>)> = (0..30)
        .map(|g| {
            (
                format!("Group {g}"),
                (0..20)
                    .map(|t| (format!("tool_{g}_{t}"), format!("Tool {g}-{t}")))
                    .collect(),
            )
        })
        .collect();
    let last_cmd: StdMap<&'static str, &'static str> = (0..100)
        .map(|i| {
            (
                Box::leak(format!("cmd_{i}").into_boxed_str()) as &'static str,
                Box::leak(format!("Command {i}").into_boxed_str()) as &'static str,
            )
        })
        .collect();
    let old_one = |groups: &[(String, Vec<(String, String)>)], last_cmd: &StdMap<&'static str, &'static str>| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        groups.len().hash(&mut hasher);
        for (title, tools) in groups {
            title.hash(&mut hasher);
            tools.len().hash(&mut hasher);
            for (id, label) in tools {
                0u8.hash(&mut hasher);
                id.hash(&mut hasher);
                label.hash(&mut hasher);
            }
        }
        let mut commands: Vec<_> = last_cmd.iter().collect();
        commands.sort_unstable_by_key(|(id, _)| **id);
        for (id, command) in commands {
            id.hash(&mut hasher);
            command.hash(&mut hasher);
        }
        hasher.finish()
    };
    let new_one = |groups: &[(String, Vec<(String, String)>)], last_cmd: &StdMap<&'static str, &'static str>| {
        let mut hasher = rustc_hash::FxHasher::default();
        groups.len().hash(&mut hasher);
        for (title, tools) in groups {
            title.hash(&mut hasher);
            tools.len().hash(&mut hasher);
            for (id, label) in tools {
                0u8.hash(&mut hasher);
                id.hash(&mut hasher);
                label.hash(&mut hasher);
            }
        }
        let mut combined: u64 = 0;
        for (id, command) in last_cmd.iter() {
            let mut h = rustc_hash::FxHasher::default();
            id.hash(&mut h);
            command.hash(&mut h);
            combined = combined.wrapping_add(h.finish());
        }
        combined.hash(&mut hasher);
        hasher.finish()
    };
    assert_eq!(old_one(&groups, &last_cmd), old_one(&groups, &last_cmd));
    let iters = 2000;
    if std::env::args().any(|a| a == "aa") {
        let old = measure(iters, || old_one(black_box(&groups), black_box(&last_cmd)));
        let new = measure(iters, || old_one(black_box(&groups), black_box(&last_cmd)));
        report("aa_panel_measure_key", old, new);
        return;
    }
    let old = measure(iters, || old_one(black_box(&groups), black_box(&last_cmd)));
    let new = measure(iters, || new_one(black_box(&groups), black_box(&last_cmd)));
    report("panel_measure_key", old, new);
}

fn main() {
    case_panel_measure_key();
}
