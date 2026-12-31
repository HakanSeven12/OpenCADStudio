//! ttf glyph cache key (text/ttf_glyph.rs)
//! old: (family.to_string(), ch) allocated per lookup. new: Borrow<dyn Lookup> (ShapeKeyLookup precedent).
//! trait FamCharLookup {
//!     fn as_pair(&self) -> (&str, char);
//! }
//! impl FamCharLookup for (String, char) {
//!     fn as_pair(&self) -> (&str, char) {
//!         (self.0.as_str(), self.1)
//!     }
//! }
//! impl FamCharLookup for (&str, char) {
//!     fn as_pair(&self) -> (&str, char) {
//!         *self
//!     }
//! }
//! impl<'a> std::borrow::Borrow<dyn FamCharLookup + 'a> for (String, char) {
//!     fn borrow(&self) -> &(dyn FamCharLookup + 'a) {
//!         self
//!     }
//! }
//! impl PartialEq for dyn FamCharLookup + '_ {
//!     fn eq(&self, other: &Self) -> bool {
//!         self.as_pair() == other.as_pair()
//!     }
//! }
//! impl Eq for dyn FamCharLookup + '_ {}
//! impl Hash for dyn FamCharLookup + '_ {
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
//! Run: cargo bench --bench ttf_glyph_cache_borrow_key

use std::hash::{Hash, Hasher};
use std::hint::black_box;

#[path = "support/paired.rs"]
mod paired;
use paired::{measure, report};

trait FamCharLookup {
    fn as_pair(&self) -> (&str, char);
}
impl FamCharLookup for (String, char) {
    fn as_pair(&self) -> (&str, char) {
        (self.0.as_str(), self.1)
    }
}
impl FamCharLookup for (&str, char) {
    fn as_pair(&self) -> (&str, char) {
        *self
    }
}
impl<'a> std::borrow::Borrow<dyn FamCharLookup + 'a> for (String, char) {
    fn borrow(&self) -> &(dyn FamCharLookup + 'a) {
        self
    }
}
impl PartialEq for dyn FamCharLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_pair() == other.as_pair()
    }
}
impl Eq for dyn FamCharLookup + '_ {}
impl Hash for dyn FamCharLookup + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_pair().hash(state);
    }
}

fn case_ttf_glyph_cache_borrow_key() {
    let cache: std::collections::HashMap<(String, char), u64> = (0..10_000u64)
        .map(|i| (("Liberation Sans".to_string(), char::from_u32(0x21 + (i % 90) as u32).unwrap()), i))
        .collect();
    let key_of = |i: u64| ("Liberation Sans", char::from_u32(0x21 + (i % 90) as u32).unwrap());
    let old_one = |cache: &std::collections::HashMap<(String, char), u64>| {
        let mut acc = 0u64;
        for i in 0..1000u64 {
            let (family, ch) = key_of(i);
            let key = (family.to_string(), ch);
            acc += cache.get(&key).copied().unwrap_or(0);
        }
        acc
    };
    let new_one = |cache: &std::collections::HashMap<(String, char), u64>| {
        let mut acc = 0u64;
        for i in 0..1000u64 {
            let lookup: &dyn FamCharLookup = &key_of(i);
            acc += cache.get(lookup).copied().unwrap_or(0);
        }
        acc
    };
    assert_eq!(old_one(&cache), new_one(&cache));
    let iters = 2000;
    let old = measure(iters, || old_one(black_box(&cache)));
    let new = measure(iters, || new_one(black_box(&cache)));
    report("ttf_glyph_cache_borrow_key", old, new);
}

fn main() {
    case_ttf_glyph_cache_borrow_key();
}
