//! i18n marker replacement (ocs_base i18n.rs)
//! old: str::replace copies the whole string per marker even when absent.
//! new: contains-guard skips absent-marker copies.
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench i18n_marker_replace_guard

use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

fn case_i18n_marker_replace_guard() {
    let translated = "Value __ocs_arg_a__ was applied to %d entities in the drawing \
                      and the command completed successfully";
    let args: Vec<(&str, String)> = vec![
        ("a", "42".to_string()),
        ("b", "Block_7".to_string()),
        ("c", "x".to_string()),
    ];
    let old_one = |args: &[(&str, String)]| {
        let mut t = translated.to_string();
        for (name, value) in args {
            t = t.replace(&format!("__ocs_arg_{name}__"), value);
            t = t.replace(&format!("%{{{name}}}"), value);
        }
        t.len() as u64 + t.bytes().take(4).map(u64::from).sum::<u64>()
    };
    let new_one = |args: &[(&str, String)]| {
        fn sub(h: &mut String, marker: &str, value: &str) {
            if h.contains(marker) {
                *h = h.replace(marker, value);
            }
        }
        let mut t = translated.to_string();
        for (name, value) in args {
            sub(&mut t, &format!("__ocs_arg_{name}__"), value);
            sub(&mut t, &format!("%{{{name}}}"), value);
        }
        t.len() as u64 + t.bytes().take(4).map(u64::from).sum::<u64>()
    };
    assert_eq!(old_one(&args), new_one(&args));
    let iters = 20_000;
    let old = measure(iters, || old_one(black_box(&args)));
    let new = measure(iters, || new_one(black_box(&args)));
    report("i18n_marker_replace_guard", old, new);
}

fn main() {
    case_i18n_marker_replace_guard();
}
