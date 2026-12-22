//! LRU cache of decoded blocks, shared by all calls on one [`crate::Ecw`].

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// Decoded coefficients of every stream of a block (stream order of the
/// file); an empty stream means "all zero" (only in lenient, per-call use).
pub(crate) type BlockData = Arc<Vec<Vec<i16>>>;

/// Key: (level, block index).
type Key = (usize, usize);

/// Cache statistics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CacheStats {
    /// Lookups served by the cache.
    pub hits: u64,
    /// Lookups that had to decode the block.
    pub misses: u64,
    /// Blocks currently held.
    pub entries: usize,
    /// Bytes currently held (decoded coefficients).
    pub bytes: u64,
    /// Budget in bytes (`Limits::cache_bytes`).
    pub budget: u64,
    /// Bytes read from the source since opening (header, index and blocks).
    pub bytes_read: u64,
}

#[derive(Debug, Default)]
struct Inner {
    map: HashMap<Key, (BlockData, u64)>,
    order: BTreeMap<u64, Key>,
    tick: u64,
    bytes: u64,
    budget: u64,
    hits: u64,
    misses: u64,
}

/// Size of a cached block, in bytes.
pub(crate) fn block_bytes(b: &[Vec<i16>]) -> u64 {
    b.iter().map(|s| 2 * s.len() as u64 + 24).sum::<u64>() + 64
}

#[derive(Debug, Default)]
pub(crate) struct BlockCache {
    inner: Mutex<Inner>,
}

impl BlockCache {
    pub fn new(budget: u64) -> Self {
        BlockCache {
            inner: Mutex::new(Inner {
                budget,
                ..Inner::default()
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // The cache only holds immutable decoded blocks; a poisoned lock
        // still has a consistent map.
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn get(&self, key: Key) -> Option<BlockData> {
        let mut g = self.lock();
        if g.budget == 0 {
            g.misses += 1;
            return None;
        }
        g.tick += 1;
        let t = g.tick;
        let Inner { map, order, .. } = &mut *g;
        match map.get_mut(&key) {
            Some((v, old)) => {
                order.remove(old);
                order.insert(t, key);
                *old = t;
                let v = Arc::clone(v);
                g.hits += 1;
                Some(v)
            }
            None => {
                g.misses += 1;
                None
            }
        }
    }

    pub fn insert(&self, key: Key, v: BlockData) {
        let mut g = self.lock();
        let sz = block_bytes(&v);
        if sz > g.budget || g.map.contains_key(&key) {
            return;
        }
        g.tick += 1;
        let t = g.tick;
        g.map.insert(key, (v, t));
        g.order.insert(t, key);
        g.bytes += sz;
        Self::trim(&mut g);
    }

    fn trim(g: &mut Inner) {
        while g.bytes > g.budget {
            let Some((_, k)) = g.order.pop_first() else {
                break;
            };
            if let Some((v, _)) = g.map.remove(&k) {
                g.bytes = g.bytes.saturating_sub(block_bytes(&v));
            }
        }
    }

    pub fn set_budget(&self, budget: u64) {
        let mut g = self.lock();
        g.budget = budget;
        Self::trim(&mut g);
    }

    pub fn clear(&self) {
        let mut g = self.lock();
        g.map.clear();
        g.order.clear();
        g.bytes = 0;
    }

    pub fn stats(&self) -> CacheStats {
        let g = self.lock();
        CacheStats {
            hits: g.hits,
            misses: g.misses,
            entries: g.map.len(),
            bytes: g.bytes,
            budget: g.budget,
            bytes_read: 0,
        }
    }

    pub fn reset_counters(&self) {
        let mut g = self.lock();
        g.hits = 0;
        g.misses = 0;
    }
}
