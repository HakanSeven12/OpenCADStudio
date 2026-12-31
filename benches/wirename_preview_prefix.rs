//! WireName preview prefix (display/wire_model.rs)
//! old: format! allocates a String, then From<String> copies it into Inline.
//! new: build the inline bytes directly, no intermediate String.
//! #[derive(Clone)]
//! enum WN {
//!     Inline(u8, [u8; 22]),
//!     Shared(std::sync::Arc<str>),
//! }
//! impl WN {
//!     fn as_str(&self) -> &str {
//!         match self {
//!             WN::Inline(len, bytes) => std::str::from_utf8(&bytes[..*len as usize]).unwrap_or_default(),
//!             WN::Shared(text) => text,
//!         }
//!     }
//!     fn from_str(text: &str) -> Self {
//!         if text.len() <= 22 {
//!             let mut bytes = [0; 22];
//!             bytes[..text.len()].copy_from_slice(text.as_bytes());
//!             WN::Inline(text.len() as u8, bytes)
//!         } else {
//!             WN::Shared(text.into())
//!         }
//!     }
//!     fn prefixed(&self, prefix: &str) -> Self {
//!         let s = self.as_str();
//!         let total = prefix.len() + s.len();
//!         if total <= 22 {
//!             let mut bytes = [0; 22];
//!             bytes[..prefix.len()].copy_from_slice(prefix.as_bytes());
//!             bytes[prefix.len()..total].copy_from_slice(s.as_bytes());
//!             WN::Inline(total as u8, bytes)
//!         } else {
//!             format!("{prefix}{s}").into()
//!         }
//!     }
//!     fn heap_bytes(&self) -> usize {
//!         match self {
//!             WN::Inline(..) => 0,
//!             WN::Shared(text) => text.len(),
//!         }
//!     }
//! }
//! impl From<String> for WN {
//!     fn from(text: String) -> Self {
//!         WN::from_str(text.as_str())
//!     }
//! }
//!
//! Paired measurement: the "old" side runs the logic as it was before
//! the optimization (copied from the production code named above); the
//! "new" side runs the optimized logic. Both run over the same workload
//! and their results are asserted identical. Prints median nanoseconds
//! per operation plus allocation calls and bytes (counting allocator).
//!
//! Run: cargo bench --bench wirename_preview_prefix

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
    fn prefixed(&self, prefix: &str) -> Self {
        let s = self.as_str();
        let total = prefix.len() + s.len();
        if total <= 22 {
            let mut bytes = [0; 22];
            bytes[..prefix.len()].copy_from_slice(prefix.as_bytes());
            bytes[prefix.len()..total].copy_from_slice(s.as_bytes());
            WN::Inline(total as u8, bytes)
        } else {
            format!("{prefix}{s}").into()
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

fn case_wirename_preview_prefix() {
    let names: Vec<WN> = (0..100_000).map(|i| WN::from_str(&i.to_string())).collect();
    let old_one = |names: &[WN]| {
        let mut acc = 0u64;
        for name in names {
            let w: WN = format!("preview_{}", name.as_str()).into();
            acc += w.heap_bytes() as u64 + w.as_str().len() as u64;
        }
        acc
    };
    let new_one = |names: &[WN]| {
        let mut acc = 0u64;
        for name in names {
            let w = name.prefixed("preview_");
            acc += w.heap_bytes() as u64 + w.as_str().len() as u64;
        }
        acc
    };
    assert_eq!(old_one(&names[..100]), new_one(&names[..100]));
    let iters = 20;
    let old = measure(iters, || old_one(black_box(&names)));
    let new = measure(iters, || new_one(black_box(&names)));
    report("wirename_preview_prefix", old, new);
}

fn main() {
    case_wirename_preview_prefix();
}
