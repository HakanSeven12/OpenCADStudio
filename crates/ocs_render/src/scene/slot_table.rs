//! Side tables keyed by entity handle, stored by slot instead of by hash.
//!
//! A drawing hands out handles in rising order, so the entities of a large
//! drawing sit next to each other in handle space. A hash map pays for every
//! one of them a key, a control byte and the empty share of its table (8 to 16
//! bytes over the value, moving with where the table sits between two
//! resizes). Here the handle is the slot: 64 neighbouring handles share one
//! page, which holds a presence mask and the values of the handles that have
//! one, packed. A value costs its own size plus about a byte of the page, a
//! set member a fraction of a byte, and a handle with no value costs nothing
//! (#4429).
//!
//! The pages themselves are found by hash, so handles far apart (a drawing
//! whose handles were dealt out sparsely) cost one page each: more than a hash
//! map entry, but bounded, and no handle range is ever allocated in full.
//!
//! The slot is the handle and not the entity's place in the document, which
//! moves when another entity is removed.

use std::marker::PhantomData;

use document::types::Handle;
use rustc_hash::FxHashMap;

/// A key that names a slot: a handle, or the raw value of one.
pub trait SlotKey: Copy {
    fn slot(self) -> u64;
    fn from_slot(slot: u64) -> Self;
}

impl SlotKey for u64 {
    #[inline]
    fn slot(self) -> u64 {
        self
    }
    #[inline]
    fn from_slot(slot: u64) -> Self {
        slot
    }
}

impl SlotKey for Handle {
    #[inline]
    fn slot(self) -> u64 {
        self.value()
    }
    #[inline]
    fn from_slot(slot: u64) -> Self {
        Handle::new(slot)
    }
}

const PAGE_BITS: u32 = 6;
const PAGE_MASK: u64 = (1 << PAGE_BITS) - 1;

#[inline]
fn split(slot: u64) -> (u64, u64) {
    (slot >> PAGE_BITS, 1 << (slot & PAGE_MASK))
}

/// The values of up to 64 neighbouring slots, in slot order, with no room
/// kept for the slots that have none.
#[derive(Clone, PartialEq, Debug)]
struct Page<V> {
    mask: u64,
    values: Vec<V>,
}

impl<V> Page<V> {
    /// Where the value of the slot `bit` is, or would go.
    #[inline]
    fn rank(&self, bit: u64) -> usize {
        (self.mask & (bit - 1)).count_ones() as usize
    }
}

/// A map from handle to `V`, with the interface of the hash map it replaces.
/// Iteration order is unspecified, as it was.
pub struct SlotTable<K, V> {
    pages: FxHashMap<u64, Page<V>>,
    len: usize,
    key: PhantomData<fn(K) -> K>,
}

impl<K, V> Default for SlotTable<K, V> {
    fn default() -> Self {
        Self {
            pages: FxHashMap::default(),
            len: 0,
            key: PhantomData,
        }
    }
}

impl<K, V: Clone> Clone for SlotTable<K, V> {
    fn clone(&self) -> Self {
        Self {
            pages: self.pages.clone(),
            len: self.len,
            key: PhantomData,
        }
    }
}

impl<K, V: PartialEq> PartialEq for SlotTable<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.pages == other.pages
    }
}

impl<K: SlotKey + std::fmt::Debug, V: std::fmt::Debug> std::fmt::Debug for SlotTable<K, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl<K: SlotKey, V> SlotTable<K, V> {
    pub fn new() -> Self {
        Self::default()
    }

    /// A table with the pages of `count` neighbouring handles reserved.
    pub fn with_capacity(count: usize) -> Self {
        let mut table = Self::default();
        table.reserve(count);
        table
    }

    /// Reserves the pages `additional` neighbouring handles take.
    pub fn reserve(&mut self, additional: usize) {
        self.pages.reserve(additional.div_ceil(1 << PAGE_BITS));
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.pages.clear();
        self.len = 0;
    }

    /// About the bytes the table holds on the heap, for memory estimates:
    /// its pages and its values, without the room a page keeps to grow.
    pub fn heap_bytes(&self) -> usize {
        self.pages.capacity() * (size_of::<(u64, Page<V>)>() + 1) + self.len * size_of::<V>()
    }

    #[inline]
    pub fn get(&self, key: &K) -> Option<&V> {
        let (page, bit) = split(key.slot());
        let page = self.pages.get(&page)?;
        (page.mask & bit != 0).then(|| &page.values[page.rank(bit)])
    }

    #[inline]
    pub fn get_mut(&mut self, key: &K) -> Option<&mut V> {
        let (page, bit) = split(key.slot());
        let page = self.pages.get_mut(&page)?;
        if page.mask & bit == 0 {
            return None;
        }
        let at = page.rank(bit);
        Some(&mut page.values[at])
    }

    #[inline]
    pub fn contains_key(&self, key: &K) -> bool {
        let (page, bit) = split(key.slot());
        self.pages
            .get(&page)
            .is_some_and(|page| page.mask & bit != 0)
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let (page, bit) = split(key.slot());
        let page = self.pages.entry(page).or_insert_with(|| Page {
            mask: 0,
            values: Vec::new(),
        });
        let at = page.rank(bit);
        if page.mask & bit != 0 {
            return Some(std::mem::replace(&mut page.values[at], value));
        }
        page.mask |= bit;
        page.values.insert(at, value);
        self.len += 1;
        None
    }

    pub fn remove(&mut self, key: &K) -> Option<V> {
        let (index, bit) = split(key.slot());
        let page = self.pages.get_mut(&index)?;
        if page.mask & bit == 0 {
            return None;
        }
        let value = page.values.remove(page.rank(bit));
        page.mask &= !bit;
        if page.mask == 0 {
            self.pages.remove(&index);
        }
        self.len -= 1;
        Some(value)
    }

    /// Keeps the entries `keep` returns true for.
    pub fn retain(&mut self, mut keep: impl FnMut(&K, &mut V) -> bool) {
        let mut len = 0;
        self.pages.retain(|&index, page| {
            let mut left = page.mask;
            let mut mask = page.mask;
            page.values.retain_mut(|value| {
                let bit = left & left.wrapping_neg();
                left &= !bit;
                let slot = (index << PAGE_BITS) | u64::from(bit.trailing_zeros());
                let kept = keep(&K::from_slot(slot), value);
                if !kept {
                    mask &= !bit;
                }
                kept
            });
            page.mask = mask;
            len += page.values.len();
            mask != 0
        });
        self.len = len;
    }

    pub fn iter(&self) -> impl Iterator<Item = (K, &V)> + '_ {
        self.pages.iter().flat_map(|(&index, page)| {
            Bits(page.mask)
                .zip(&page.values)
                .map(move |(bit, value)| (K::from_slot((index << PAGE_BITS) | bit), value))
        })
    }

    pub fn keys(&self) -> impl Iterator<Item = K> + '_ {
        self.pages.iter().flat_map(|(&index, page)| {
            Bits(page.mask).map(move |bit| K::from_slot((index << PAGE_BITS) | bit))
        })
    }

    pub fn values(&self) -> impl Iterator<Item = &V> + '_ {
        self.pages.values().flat_map(|page| &page.values)
    }
}

impl<K: SlotKey, V> std::ops::Index<&K> for SlotTable<K, V> {
    type Output = V;

    fn index(&self, key: &K) -> &V {
        self.get(key).expect("no entry for the key")
    }
}

impl<K: SlotKey, V> Extend<(K, V)> for SlotTable<K, V> {
    fn extend<I: IntoIterator<Item = (K, V)>>(&mut self, entries: I) {
        for (key, value) in entries {
            self.insert(key, value);
        }
    }
}

impl<K: SlotKey, V> FromIterator<(K, V)> for SlotTable<K, V> {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(entries: I) -> Self {
        let mut table = Self::default();
        table.extend(entries);
        table
    }
}

/// A set of handles: a presence mask per page and nothing else.
pub struct SlotSet<K> {
    pages: FxHashMap<u64, u64>,
    len: usize,
    key: PhantomData<fn(K) -> K>,
}

impl<K> Default for SlotSet<K> {
    fn default() -> Self {
        Self {
            pages: FxHashMap::default(),
            len: 0,
            key: PhantomData,
        }
    }
}

impl<K> Clone for SlotSet<K> {
    fn clone(&self) -> Self {
        Self {
            pages: self.pages.clone(),
            len: self.len,
            key: PhantomData,
        }
    }
}

impl<K> PartialEq for SlotSet<K> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.pages == other.pages
    }
}

impl<K: SlotKey + std::fmt::Debug> std::fmt::Debug for SlotSet<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<K: SlotKey> SlotSet<K> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reserve(&mut self, additional: usize) {
        self.pages.reserve(additional.div_ceil(1 << PAGE_BITS));
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.pages.clear();
        self.len = 0;
    }

    #[inline]
    pub fn contains(&self, key: &K) -> bool {
        let (page, bit) = split(key.slot());
        self.pages.get(&page).is_some_and(|mask| mask & bit != 0)
    }

    /// Adds `key`; true when it was not in the set.
    pub fn insert(&mut self, key: K) -> bool {
        let (page, bit) = split(key.slot());
        let mask = self.pages.entry(page).or_insert(0);
        let added = *mask & bit == 0;
        *mask |= bit;
        self.len += usize::from(added);
        added
    }

    /// Takes `key` out; true when it was in the set.
    pub fn remove(&mut self, key: &K) -> bool {
        let (page, bit) = split(key.slot());
        let Some(mask) = self.pages.get_mut(&page) else {
            return false;
        };
        if *mask & bit == 0 {
            return false;
        }
        *mask &= !bit;
        if *mask == 0 {
            self.pages.remove(&page);
        }
        self.len -= 1;
        true
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        let mut len = 0;
        self.pages.retain(|&index, mask| {
            for bit in Bits(*mask) {
                if !keep(&K::from_slot((index << PAGE_BITS) | bit)) {
                    *mask &= !(1 << bit);
                }
            }
            len += mask.count_ones() as usize;
            *mask != 0
        });
        self.len = len;
    }

    pub fn iter(&self) -> impl Iterator<Item = K> + '_ {
        self.pages.iter().flat_map(|(&index, &mask)| {
            Bits(mask).map(move |bit| K::from_slot((index << PAGE_BITS) | bit))
        })
    }
}

impl<K: SlotKey> Extend<K> for SlotSet<K> {
    fn extend<I: IntoIterator<Item = K>>(&mut self, keys: I) {
        for key in keys {
            self.insert(key);
        }
    }
}

impl<K: SlotKey> FromIterator<K> for SlotSet<K> {
    fn from_iter<I: IntoIterator<Item = K>>(keys: I) -> Self {
        let mut set = Self::default();
        set.extend(keys);
        set
    }
}

/// Draw-order depth by entity handle: the clip-z bias and half the gap to the
/// entity's neighbours in its block's order.
pub type DrawDepthMap = SlotTable<u64, [f32; 2]>;

/// Each entity's run `(start, len)` of wires in a flat wire set.
pub type RunRanges = SlotTable<Handle, (u32, u32)>;

/// Each entity's memoized tessellation.
pub type MemoRuns = SlotTable<Handle, crate::scene::MemoRun>;

/// The block whose draw order holds an entity, for the entities of other
/// blocks than the one the draw-depth cache looks in first.
pub type DrawDepthOwners = SlotTable<u64, Handle>;

/// The key an entity is drawn in the order of, for the entities a sort table
/// files under another key than their handle.
pub type DrawDepthKeys = SlotTable<u64, u64>;

/// The set bits of a mask, lowest first, as bit numbers.
struct Bits(u64);

impl Iterator for Bits {
    type Item = u64;

    #[inline]
    fn next(&mut self) -> Option<u64> {
        if self.0 == 0 {
            return None;
        }
        let bit = self.0.trailing_zeros();
        self.0 &= self.0 - 1;
        Some(u64::from(bit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    /// A fixed pseudo-random walk: the tests compare against the standard
    /// collections over the same operations.
    fn next(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *state >> 33
    }

    /// Keys in a dense run, at page edges and far apart.
    fn key(state: &mut u64) -> u64 {
        match next(state) % 4 {
            0 => next(state) % 200,
            1 => 63 + next(state) % 3,
            2 => u64::MAX - next(state) % 70,
            _ => next(state) << 20,
        }
    }

    fn sorted<V: Clone>(table: &SlotTable<u64, V>) -> Vec<(u64, V)> {
        let mut entries: Vec<_> = table
            .iter()
            .map(|(key, value)| (key, value.clone()))
            .collect();
        entries.sort_by_key(|entry| entry.0);
        entries
    }

    #[test]
    fn table_follows_a_map_through_inserts_removes_and_retains() {
        let mut table = SlotTable::<u64, u64>::new();
        let mut map = BTreeMap::new();
        let mut state = 7;
        for step in 0..20_000 {
            let key = key(&mut state);
            match next(&mut state) % 8 {
                0..=3 | 6 => assert_eq!(table.insert(key, step), map.insert(key, step)),
                4 | 5 => assert_eq!(table.remove(&key), map.remove(&key)),
                _ => {
                    if step % 500 == 0 {
                        table.retain(|key, value| (*key ^ *value) % 3 != 0);
                        map.retain(|key, value| (key ^ *value) % 3 != 0);
                    }
                    if let Some(value) = table.get_mut(&key) {
                        *value += 2;
                    }
                    if let Some(value) = map.get_mut(&key) {
                        *value += 2;
                    }
                }
            }
            assert_eq!(table.get(&key), map.get(&key));
            assert_eq!(table.contains_key(&key), map.contains_key(&key));
            assert_eq!(table.len(), map.len());
        }
        assert_eq!(
            sorted(&table),
            map.iter().map(|(&k, &v)| (k, v)).collect::<Vec<_>>()
        );
        let mut keys: Vec<_> = table.keys().collect();
        keys.sort_unstable();
        assert!(keys.iter().eq(map.keys()));
        let mut values: Vec<_> = table.values().copied().collect();
        values.sort_unstable();
        let mut expected: Vec<_> = map.values().copied().collect();
        expected.sort_unstable();
        assert_eq!(values, expected);
        assert!(table == table.clone());
        table.clear();
        assert!(table.is_empty() && table.iter().next().is_none());
    }

    #[test]
    fn emptied_pages_are_given_back() {
        let mut table: SlotTable<u64, u8> = (0..1000).map(|key| (key, 1)).collect();
        assert_eq!(table.pages.len(), 16);
        table.retain(|&key, _| key >= 992);
        assert_eq!((table.len(), table.pages.len()), (8, 1));
        for key in 992..1000 {
            assert_eq!(table.remove(&key), Some(1));
        }
        assert!(table.pages.is_empty());
        assert_eq!(table, SlotTable::new());
    }

    #[test]
    fn handles_key_the_table_by_their_value() {
        let mut table = SlotTable::new();
        table.insert(Handle::new(0x1F), 'a');
        table.insert(Handle::new(0x40), 'b');
        assert_eq!(table[&Handle::new(0x40)], 'b');
        let mut keys: Vec<_> = table.keys().collect();
        keys.sort();
        assert_eq!(keys, [Handle::new(0x1F), Handle::new(0x40)]);
    }

    #[test]
    fn set_follows_a_set_through_inserts_removes_and_retains() {
        let mut set = SlotSet::<u64>::new();
        let mut model = BTreeSet::new();
        let mut state = 11;
        for step in 0..20_000 {
            let key = key(&mut state);
            match next(&mut state) % 8 {
                0..=3 | 6 => assert_eq!(set.insert(key), model.insert(key)),
                4 | 5 => assert_eq!(set.remove(&key), model.remove(&key)),
                _ => {
                    if step % 500 == 0 {
                        set.retain(|key| key % 3 != 0);
                        model.retain(|key| key % 3 != 0);
                    }
                }
            }
            assert_eq!(set.contains(&key), model.contains(&key));
            assert_eq!(set.len(), model.len());
        }
        let mut members: Vec<_> = set.iter().collect();
        members.sort_unstable();
        assert!(members.iter().eq(model.iter()));
        assert!(set == set.clone());
    }

    #[test]
    fn a_dense_run_costs_about_the_value_itself() {
        let table: SlotTable<u64, [f32; 2]> = (1..=640_000).map(|key| (key, [0.0; 2])).collect();
        let per_entry = table.heap_bytes() as f64 / table.len() as f64;
        assert!(per_entry < 10.0, "{per_entry} bytes per entry");
    }
}
