//! shx cache borrow lookup (text/shx.rs)
//! old: (path.to_string(), code) allocated per lookup. new: Borrow<dyn Lookup>.
//! trait ShxLookup {
//!     fn as_pair(&self) -> (&str, u16);
//! }
//! impl ShxLookup for (String, u16) {
//!     fn as_pair(&self) -> (&str, u16) {
//!         (self.0.as_str(), self.1)
//!     }
//! }
//! impl ShxLookup for (&str, u16) {
//!     fn as_pair(&self) -> (&str, u16) {
//!         *self
//!     }
//! }
//! impl<'a> std::borrow::Borrow<dyn ShxLookup + 'a> for (String, u16) {
//!     fn borrow(&self) -> &(dyn ShxLookup + 'a) {
//!         self
//!     }
//! }
//! impl PartialEq for dyn ShxLookup + '_ {
//!     fn eq(&self, other: &Self) -> bool {
//!         self.as_pair() == other.as_pair()
//!     }
//! }
//! impl Eq for dyn ShxLookup + '_ {}
//! impl Hash for dyn ShxLookup + '_ {
//!     fn hash<H: Hasher>(&self, state: &mut H) {
//!         self.as_pair().hash(state);
//!     }
//! }
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench shx_cache_borrow_key

use std::hash::{Hash, Hasher};
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

trait ShxLookup {
    fn as_pair(&self) -> (&str, u16);
}
impl ShxLookup for (String, u16) {
    fn as_pair(&self) -> (&str, u16) {
        (self.0.as_str(), self.1)
    }
}
impl ShxLookup for (&str, u16) {
    fn as_pair(&self) -> (&str, u16) {
        *self
    }
}
impl<'a> std::borrow::Borrow<dyn ShxLookup + 'a> for (String, u16) {
    fn borrow(&self) -> &(dyn ShxLookup + 'a) {
        self
    }
}
impl PartialEq for dyn ShxLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_pair() == other.as_pair()
    }
}
impl Eq for dyn ShxLookup + '_ {}
impl Hash for dyn ShxLookup + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_pair().hash(state);
    }
}

fn case_shx_cache_borrow_key() {
    let cache: std::collections::HashMap<(String, u16), u64> = (0..10_000u64)
        .map(|i| {
            (
                (format!(r"C:\fonts\bigfont_{}.shx", i % 50), (i % 4000) as u16),
                i,
            )
        })
        .collect();
    let path = r"C:\fonts\bigfont_7.shx";
    let old_one = |cache: &std::collections::HashMap<(String, u16), u64>| {
        let mut acc = 0u64;
        for code in 0..1000u16 {
            let key = (path.to_string(), code);
            acc += cache.get(&key).copied().unwrap_or(0);
        }
        acc
    };
    let new_one = |cache: &std::collections::HashMap<(String, u16), u64>| {
        let mut acc = 0u64;
        for code in 0..1000u16 {
            let lookup: &dyn ShxLookup = &(path, code);
            acc += cache.get(lookup).copied().unwrap_or(0);
        }
        acc
    };
    assert_eq!(old_one(&cache), new_one(&cache));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&cache)));
    let new = measure(iters, || new_one(black_box(&cache)));
    report("shx_cache_borrow_key", old, new);
}

fn main() {
    case_shx_cache_borrow_key();
}
