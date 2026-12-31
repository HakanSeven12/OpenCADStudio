//! The plugin-side page cache (API v47, stage S03d): what a plugin keeps
//! of its bounded reads between the host's document deltas, and how it
//! decides what still holds.
//!
//! A cache over another process's resident data is only as honest as its
//! invalidation. The discipline here is the snapshot cache's: an entry is
//! served only while it still binds, and everything else is an ordinary
//! read. The counter an entry binds to is **the revision each read
//! answers with** (`rev` on every object-data answer, the drawing's
//! per-tab edit counter) — never the delta notification's `version`,
//! which is a different counter with a different lifetime.
//!
//! How a plugin uses it:
//!
//! 1. **Remember every applied read.** After a read answers, store the
//!    request exactly as it was sent ([`StoredRead`]), the answer, the
//!    revision it names, the cursor it carried, and the kind-catalog
//!    fingerprint it was made under. The cache holds only what a read may
//!    carry: a request outside the read caps is refused here.
//! 2. **Serve only while it binds.** Before a read, ask [`PageCache::lookup`]:
//!    the answer comes back only when the entry's revision and catalog
//!    fingerprint still match. Anything else is an ordinary read — never a
//!    silent hit. For a paged selector the plugin may re-validate by
//!    replaying the stored cursor ([`PageCache::cursor_of`]) as a real
//!    read: the host answers it while that snapshot still exists and
//!    refuses it with a `Conflict` when it does not, and a `Conflict`
//!    makes it an ordinary read from the start, never a hit.
//! 3. **Drop on the delta.** When the host's document delta
//!    (`DocumentChangedDelta`) names handles, hand the lists to
//!    [`PageCache::note_delta`]. The lists drop entries only: a deleted
//!    object's entries are gone, and a membership change (added or
//!    deleted) drops the kind listings, whose rows may have shifted.
//! 4. **Probe a changed object with one bounded read.** The delta names a
//!    modified object but not its fields — the host sends no field-level
//!    hints. The changed fields are found on this side:
//!    [`PageCache::changed_cached_objects`] names the changed objects this
//!    cache holds (a changed object that is not cached is not named, so it
//!    costs no read); for each, [`PageCache::probe_of`] gives the stored
//!    request — which names only the cached paths, so repeating it is one
//!    bounded read within the read caps. The fresh answer goes to
//!    [`PageCache::changed_fields`], which compares the values at the
//!    cached paths and reports the ones that differ. Nothing differs →
//!    the entry re-stamps at the fresh revision (remember again); fields
//!    differ → the plugin refreshes what it serves from the fresh answer.
//! 5. **A refused probe invalidates.** If the repeated read is refused —
//!    a `Conflict`, the revision moved under the probe — call
//!    [`PageCache::invalidate`]: the entry is dropped instead of any
//!    fields being reported. Missing or stale knowledge invalidates
//!    rather than guesses.
//!
//! The comparison is generic: JSON-pointer field paths and handles only,
//! no names of particular kinds. Every entry's caps are the read's own
//! (paths 1..=64, at most 64 KiB of request text), checked when the entry
//! is remembered, so a probe can never carry more than a read may.

use crate::ops::{MAX_GET_PATHS, MAX_OP_JSON_BYTES};
use serde_json::Value;

/// The request one cached answer came from, exactly as it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRead {
    /// The op id, for example `entity.get@1`.
    pub op_id: String,
    /// The item's arguments, as the JSON text the request carried.
    pub args_json: String,
}

impl StoredRead {
    /// A stored read of one op with its argument text.
    pub fn new(op_id: &str, args_json: &str) -> Self {
        Self {
            op_id: op_id.to_owned(),
            args_json: args_json.to_owned(),
        }
    }
}

/// One cached read: the request, the answer, the revision and the catalog
/// fingerprint it binds to, and the cursor it carried.
#[derive(Debug, Clone)]
struct Entry {
    read: StoredRead,
    /// The object the request names, when it names one (the handle a get
    /// item carries). A kind listing names none.
    handle: Option<u64>,
    /// The field paths the request reads (a get item's projection).
    paths: Vec<String>,
    /// The answer as it was applied.
    answer: Value,
    /// The revision the read answered with — the counter this entry binds
    /// to (never the delta notification's version).
    revision: u64,
    /// The cursor the answer carried, when rows remained.
    cursor: Option<String>,
    /// The kind-catalog fingerprint the read was made under.
    catalog_fingerprint: String,
}

/// The cache of one plugin's bounded reads on one document. See the
/// [module docs](self) for the discipline.
#[derive(Debug, Default)]
pub struct PageCache {
    entries: Vec<Entry>,
}

impl PageCache {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Remember one applied read, replacing what an earlier entry held for
    /// the same request. `Err` refuses a request outside the read caps —
    /// the cache holds only what a read may carry, so a probe that repeats
    /// a stored request can never carry more than a read may. A
    /// projection read names its field paths (at most
    /// [`MAX_GET_PATHS`]); a paged or listing read names none and is kept
    /// for its cursor's replay. Only the projection reads of one object
    /// are probed and field-compared ([`Self::probe_of`]).
    #[allow(clippy::too_many_arguments)] // reason: public plugin interface
    pub fn remember(
        &mut self,
        read: StoredRead,
        handle: Option<u64>,
        paths: Vec<String>,
        answer: Value,
        revision: u64,
        cursor: Option<String>,
        catalog_fingerprint: &str,
    ) -> Result<(), String> {
        if paths.len() > MAX_GET_PATHS {
            return Err(format!(
                "a read names at most {MAX_GET_PATHS} paths, not {}",
                paths.len()
            ));
        }
        if read.args_json.len() > MAX_OP_JSON_BYTES {
            return Err(format!(
                "the request is {} bytes, more than the {MAX_OP_JSON_BYTES} one read carries",
                read.args_json.len()
            ));
        }
        let entry = Entry {
            read,
            handle,
            paths,
            answer,
            revision,
            cursor,
            catalog_fingerprint: catalog_fingerprint.to_owned(),
        };
        self.entries.retain(|kept| kept.read != entry.read);
        self.entries.push(entry);
        Ok(())
    }

    /// The stored answer for this exact request, while the entry still
    /// binds: the revision and the catalog fingerprint must match what the
    /// read answers with now. A moved revision or a changed catalog is an
    /// ordinary read — never a silent hit; the plugin may re-validate a
    /// paged selector by replaying the stored cursor as a real read, and a
    /// `Conflict` on that replay is an ordinary read too.
    pub fn lookup(
        &self,
        op_id: &str,
        args_json: &str,
        revision: u64,
        catalog_fingerprint: &str,
    ) -> Option<&Value> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.read.op_id == op_id && entry.read.args_json == args_json)?;
        (entry.revision == revision && entry.catalog_fingerprint == catalog_fingerprint)
            .then_some(&entry.answer)
    }

    /// The cursor an entry travels with: what a replay of a paged selector
    /// carries. `None` when the request is not cached or carried no
    /// cursor.
    pub fn cursor_of(&self, op_id: &str, args_json: &str) -> Option<&str> {
        let entry = self
            .entries
            .iter()
            .find(|entry| entry.read.op_id == op_id && entry.read.args_json == args_json)?;
        entry.cursor.as_deref()
    }

    /// Drop the entries the delta's handle lists invalidate. The lists
    /// drop entries only: a deleted object's entries are dropped, and any
    /// membership change drops the kind listings (their rows may have
    /// shifted). A modified object keeps its entry for the plugin to
    /// probe. Entries stay bound to the revision their reads answered
    /// with — the delta's version is a different counter and is not used.
    pub fn note_delta(&mut self, added: &[u64], modified: &[u64], deleted: &[u64]) {
        let _ = modified;
        let membership_changed = !added.is_empty() || !deleted.is_empty();
        self.entries.retain(|entry| {
            if let Some(handle) = entry.handle {
                !deleted.contains(&handle)
            } else {
                !membership_changed
            }
        });
    }

    /// The changed objects this cache holds entries for: the ones a probe
    /// can compare. A changed object that is not cached is not named —
    /// nothing is read for it.
    pub fn changed_cached_objects(&self, modified: &[u64]) -> Vec<u64> {
        modified
            .iter()
            .copied()
            .filter(|handle| self.probe_of(*handle).is_some())
            .collect()
    }

    /// The stored request of a changed cached object: what the plugin
    /// repeats as one bounded read. It names only the cached paths, so the
    /// probe stays within the read caps. `None` when the object is not
    /// cached — the probe then costs no read.
    pub fn probe_of(&self, handle: u64) -> Option<&StoredRead> {
        self.entries
            .iter()
            .find(|entry| entry.handle == Some(handle) && !entry.paths.is_empty())
            .map(|entry| &entry.read)
    }

    /// The revision the cached answer of an object came from: what a
    /// fresh answer is compared at. The revision of reads is the counter
    /// to bind to.
    pub fn revision_of(&self, handle: u64) -> Option<u64> {
        self.entries
            .iter()
            .find(|entry| entry.handle == Some(handle))
            .map(|entry| entry.revision)
    }

    /// Which of the cached fields of a changed object differ, from the
    /// fresh answer of the repeated stored request: the values at the
    /// cached paths are compared with the cached ones, path by path. An
    /// empty answer when the object is not cached or nothing differs —
    /// the fields are found on this side, from the values alone, with no
    /// kind knowledge: JSON-pointer paths and handles only.
    pub fn changed_fields(&self, handle: u64, fresh: &Value) -> Vec<String> {
        let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.handle == Some(handle) && !entry.paths.is_empty())
        else {
            return Vec::new();
        };
        entry
            .paths
            .iter()
            .filter(|path| {
                // The values map keys are the whole path strings, the way
                // the reads answer them (not JSON-pointer tokens).
                let cached = entry.answer["values"].get(*path);
                let now = fresh["values"].get(*path);
                !json_values_equal(cached.unwrap_or(&Value::Null), now.unwrap_or(&Value::Null))
            })
            .cloned()
            .collect()
    }

    /// Drop one object's entries: what a refused probe asks for — a
    /// `Conflict` (the revision moved) invalidates the entry instead of
    /// any fields being reported.
    pub fn invalidate(&mut self, handle: u64) {
        self.entries.retain(|entry| entry.handle != Some(handle));
    }

    /// Whether the cache holds no entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Equality the field comparison decides with, applied recursively:
/// numbers by value (a whole `1.0` and a `1` are the same value the host
/// answers both ways), texts and booleans exactly, arrays and objects
/// element-wise, different types never equal, a missing value and `null`
/// the same (the reads answer `null` for a field with no value).
fn json_values_equal(cached: &Value, fresh: &Value) -> bool {
    match (cached, fresh) {
        (Value::Number(cached), Value::Number(fresh)) => cached.as_f64() == fresh.as_f64(),
        (Value::Array(cached), Value::Array(fresh)) => {
            cached.len() == fresh.len()
                && cached
                    .iter()
                    .zip(fresh)
                    .all(|(cached, fresh)| json_values_equal(cached, fresh))
        }
        (Value::Object(cached), Value::Object(fresh)) => {
            cached.len() == fresh.len()
                && cached.iter().all(|(key, value)| {
                    fresh
                        .get(key)
                        .is_some_and(|fresh| json_values_equal(value, fresh))
                })
        }
        _ => cached == fresh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::OP_GET;
    use serde_json::json;

    /// The fingerprint the tests stamp their entries with.
    const FINGERPRINT: &str = "fnv1a64-test";

    /// A get of two fields of one object, answered.
    fn remember_get(cache: &mut PageCache, handle: u64, revision: u64, values: Value) -> String {
        let args = format!(
            r#"{{"handle":"{handle:X}","paths":["/civil/position","/civil/description"]}}"#
        );
        let answer = json!({ "rev": revision, "values": values });
        cache
            .remember(
                StoredRead::new(OP_GET, &args),
                Some(handle),
                vec![
                    "/civil/position".to_owned(),
                    "/civil/description".to_owned(),
                ],
                answer,
                revision,
                None,
                FINGERPRINT,
            )
            .expect("the read fits the caps");
        args
    }

    /// A hit only while the revision and the catalog fingerprint still
    /// match; a moved revision and a changed catalog are ordinary reads,
    /// never silent hits.
    #[test]
    fn a_hit_is_served_only_while_the_entry_still_binds() {
        let mut cache = PageCache::new();
        let args = remember_get(
            &mut cache,
            0x2A,
            5,
            json!({ "/civil/position": [1.0, 2.0, 3.0], "/civil/description": "Cover" }),
        );
        assert_eq!(
            cache.lookup(OP_GET, &args, 5, FINGERPRINT),
            Some(&json!({
                "rev": 5,
                "values": { "/civil/position": [1.0, 2.0, 3.0], "/civil/description": "Cover" }
            }))
        );
        assert_eq!(cache.cursor_of(OP_GET, &args), None);
        // The revision moved: an ordinary read, never a stale hit.
        assert_eq!(cache.lookup(OP_GET, &args, 6, FINGERPRINT), None);
        // The catalog changed: an ordinary read too.
        assert_eq!(cache.lookup(OP_GET, &args, 5, "fnv1a64-other"), None);
        // Another request is no hit.
        assert_eq!(
            cache.lookup(
                OP_GET,
                r#"{"handle":"2B","paths":["/civil/name"]}"#,
                5,
                FINGERPRINT
            ),
            None
        );
        assert!(cache.lookup(OP_GET, &args, 5, FINGERPRINT).is_some());
    }

    /// A paged entry carries its cursor for the replay, and a remember of
    /// the same request replaces the entry (the refresh after a replay).
    #[test]
    fn a_page_entry_carries_its_cursor_and_a_remember_replaces_the_entry() {
        let mut cache = PageCache::new();
        let args = r#"{"handle":"2A","grant_id":"OCSGR1-1","collection":"/civil/elements","range":{"limit":2}}"#;
        cache
            .remember(
                StoredRead::new(OP_GET, args),
                Some(0x2A),
                Vec::new(),
                json!({ "rev": 5, "rows": [1, 2], "cursor": "OCSR1-01-aa" }),
                5,
                Some("OCSR1-01-aa".to_owned()),
                FINGERPRINT,
            )
            .expect("within the caps");
        assert_eq!(cache.cursor_of(OP_GET, args), Some("OCSR1-01-aa"));
        // The replay: the plugin re-reads with the cursor and remembers
        // what came back; the entry is replaced, not doubled.
        let fresh = json!({ "rev": 6, "rows": [3, 4] });
        cache
            .remember(
                StoredRead::new(OP_GET, args),
                Some(0x2A),
                Vec::new(),
                fresh.clone(),
                6,
                None,
                FINGERPRINT,
            )
            .expect("within the caps");
        assert_eq!(
            cache.cursor_of(OP_GET, args),
            None,
            "the last page names no cursor"
        );
        assert_eq!(cache.lookup(OP_GET, args, 6, FINGERPRINT), Some(&fresh));
        assert_eq!(cache.lookup(OP_GET, args, 5, FINGERPRINT), None);
    }

    /// The read caps bound what is remembered: a request over the item
    /// text cap and a projection outside 1..=64 paths are refused, so a
    /// probe that repeats a stored request can never carry more than a
    /// read may.
    #[test]
    fn the_read_caps_bound_what_the_cache_holds() {
        let mut cache = PageCache::new();
        let oversized = StoredRead::new(
            OP_GET,
            &format!("{{\"pad\":\"{}\"}}", "x".repeat(MAX_OP_JSON_BYTES)),
        );
        assert!(cache
            .remember(
                oversized,
                Some(1),
                vec!["/civil/name".to_owned()],
                json!({}),
                1,
                None,
                FINGERPRINT
            )
            .is_err());
        let many_paths: Vec<String> = (0..=MAX_GET_PATHS).map(|n| format!("/f{n}")).collect();
        assert!(cache
            .remember(
                StoredRead::new(OP_GET, "{}"),
                Some(1),
                many_paths,
                json!({}),
                1,
                None,
                FINGERPRINT
            )
            .is_err());
        // A paged selector names no paths: kept for its cursor's replay.
        assert!(cache
            .remember(
                StoredRead::new(
                    OP_GET,
                    r#"{"handle":"2A","collection":"/c","range":{"limit":2}}"#
                ),
                Some(0x2A),
                Vec::new(),
                json!({ "rev": 1, "rows": [1] }),
                1,
                None,
                FINGERPRINT
            )
            .is_ok());
        // The projection reads are what a probe repeats; the page entry is
        // not probed.
        assert!(cache.probe_of(0x2A).is_none());
        let _ = cache.lookup(OP_GET, "{}", 1, FINGERPRINT);
    }

    /// The delta's handle lists drop entries only: a deleted object's
    /// entries are gone, a membership change drops the kind listings, a
    /// modified object's entry stays for the probe — and an entry is bound
    /// to its read's revision, never to the delta's version.
    #[test]
    fn the_delta_lists_drop_entries_and_keep_the_modified_for_the_probe() {
        let mut cache = PageCache::new();
        let first = remember_get(
            &mut cache,
            0x2A,
            5,
            json!({ "/civil/position": [1.0, 2.0, 3.0], "/civil/description": "A" }),
        );
        let second = remember_get(
            &mut cache,
            0x2B,
            5,
            json!({ "/civil/position": [4.0, 5.0, 6.0], "/civil/description": "B" }),
        );
        // A kind listing: an entry that names no object.
        cache
            .remember(
                StoredRead::new(OP_GET, r#"{"handle":"2C","paths":["/civil/name"]}"#),
                None,
                vec!["/civil/name".to_owned()],
                json!({ "rev": 5, "values": { "/civil/name": "CL" } }),
                5,
                None,
                FINGERPRINT,
            )
            .expect("within the caps");
        // A modified object keeps its entry: the plugin probes it.
        cache.note_delta(&[], &[0x2A], &[]);
        assert!(cache.lookup(OP_GET, &first, 5, FINGERPRINT).is_some());
        // A deleted object's entries are gone; a membership change also
        // drops the listing that names no object.
        cache.note_delta(&[], &[0x2A], &[0x2B]);
        assert_eq!(cache.lookup(OP_GET, &second, 5, FINGERPRINT), None);
        assert_eq!(
            cache.lookup(
                OP_GET,
                r#"{"handle":"2C","paths":["/civil/name"]}"#,
                5,
                FINGERPRINT
            ),
            None,
            "the listing's membership may have shifted"
        );
        assert!(cache.lookup(OP_GET, &first, 5, FINGERPRINT).is_some());
        // The delta's version is not an entry's counter: nothing here
        // binds an entry to it, and no argument of the cache takes one.
    }

    /// The changed fields of a changed object are found from the values of
    /// one repeated bounded read: a changed field is reported, an
    /// unchanged object reports none, and a changed object that is not
    /// cached costs no read.
    #[test]
    fn the_changed_fields_come_from_one_repeated_read_of_the_stored_request() {
        let mut cache = PageCache::new();
        let args = remember_get(
            &mut cache,
            0x2A,
            5,
            json!({ "/civil/position": [1.0, 2.0, 3.0], "/civil/description": "Cover" }),
        );
        // The delta names the object changed; the cache holds it.
        assert_eq!(cache.changed_cached_objects(&[0x2A, 0x2B]), vec![0x2A]);
        // The stored request names only the cached paths: repeating it is
        // one bounded read within the read caps.
        let probe = cache.probe_of(0x2A).expect("a stored request");
        assert_eq!(*probe, StoredRead::new(OP_GET, &args));
        assert_eq!(cache.revision_of(0x2A), Some(5));
        // The fresh answer of the repeated read at revision 6: the
        // position moved, the description did not.
        let fresh = json!({
            "rev": 6,
            "values": { "/civil/position": [9.0, 2.0, 3.0], "/civil/description": "Cover" }
        });
        assert_eq!(cache.changed_fields(0x2A, &fresh), vec!["/civil/position"]);
        // Nothing differs: no changed field, the same values.
        let same = json!({
            "rev": 6,
            "values": { "/civil/position": [1.0, 2.0, 3.0], "/civil/description": "Cover" }
        });
        assert!(cache.changed_fields(0x2A, &same).is_empty());
        // Numbers compare by value (1 against 1.0), a missing field is
        // `null` the same way the reads answer it, and different types
        // differ.
        let numeric = json!({ "values": { "/civil/position": [1, 2.0, 3.0], "/civil/description": "Cover" } });
        assert!(cache.changed_fields(0x2A, &numeric).is_empty());
        let missing =
            json!({ "values": { "/civil/position": [1.0, 2.0, 3.0], "/civil/description": null } });
        assert_eq!(
            cache.changed_fields(0x2A, &missing),
            vec!["/civil/description"],
            "a value against no value differs"
        );
        // A changed object that is not cached costs no read: it is not
        // named, and it has no stored request to repeat.
        assert!(cache.changed_cached_objects(&[0x2B]).is_empty());
        assert!(cache.probe_of(0x2B).is_none());
        let reported: Vec<String> = cache.changed_fields(0x2B, &fresh);
        assert!(reported.is_empty());
    }

    /// P16, on this side of the boundary: a cache refreshed through the
    /// delta's handle lists and the revision equals a full re-read of the
    /// same selectors at the same revision.
    #[test]
    fn a_cache_refreshed_through_the_delta_equals_a_full_re_read_at_the_revision() {
        // The fake drawing: two objects with a position and a description
        // each, and the revision their reads answer with.
        let dataset = |_handle: u64, position: Value, description: &str| {
            json!({
                "values": {
                    "/civil/position": position,
                    "/civil/description": description,
                }
            })
        };
        let read = |handle: u64, at: u64| {
            // What a full read answers at `at`: the drawing's state there.
            match (handle, at) {
                (1, 5) => dataset(1, json!([1.0, 0.0, 0.0]), "Before"),
                (2, 5) => dataset(2, json!([2.0, 0.0, 0.0]), "Station"),
                (1, 6) => dataset(1, json!([1.5, 0.0, 0.0]), "Before"),
                (2, 6) => dataset(2, json!([2.0, 0.0, 0.0]), "Station"),
                _ => panic!("no state at revision {at}"),
            }
        };
        let paths = vec![
            "/civil/position".to_owned(),
            "/civil/description".to_owned(),
        ];
        let args_of = |handle: u64| {
            format!(r#"{{"handle":"{handle:X}","paths":["/civil/position","/civil/description"]}}"#)
        };
        let mut cache = PageCache::new();
        for handle in [1u64, 2] {
            cache
                .remember(
                    StoredRead::new(OP_GET, &args_of(handle)),
                    Some(handle),
                    paths.clone(),
                    read(handle, 5),
                    5,
                    None,
                    FINGERPRINT,
                )
                .expect("within the caps");
        }
        // The drawing moves to revision 6; the delta names object 1.
        cache.note_delta(&[], &[1], &[]);
        // Refresh every cached object the delta named: one repeated read
        // of the stored request each, the fields that differ, and the
        // entry re-stamped at the fresh revision.
        for handle in cache.changed_cached_objects(&[1]) {
            let probe = cache.probe_of(handle).expect("a stored request").clone();
            let fresh = read(handle, 6);
            if cache.changed_fields(handle, &fresh).is_empty() {
                // Nothing differs: the entry re-stamps.
                cache
                    .remember(
                        probe,
                        Some(handle),
                        paths.clone(),
                        fresh,
                        6,
                        None,
                        FINGERPRINT,
                    )
                    .expect("within the caps");
            } else {
                // Fields differ: the fresh answer replaces the cached one.
                cache
                    .remember(
                        probe,
                        Some(handle),
                        paths.clone(),
                        fresh,
                        6,
                        None,
                        FINGERPRINT,
                    )
                    .expect("within the caps");
            }
        }
        // The object the delta did not name is past its revision: an
        // ordinary read, then the entry re-stamps.
        let _ = cache.lookup(OP_GET, &args_of(2), 6, FINGERPRINT);
        cache
            .remember(
                StoredRead::new(OP_GET, &args_of(2)),
                Some(2),
                paths.clone(),
                read(2, 6),
                6,
                None,
                FINGERPRINT,
            )
            .expect("within the caps");
        // Now the cache serves every selector at revision 6, and what it
        // serves equals a full re-read at revision 6.
        for handle in [1u64, 2] {
            let served = cache
                .lookup(OP_GET, &args_of(handle), 6, FINGERPRINT)
                .expect("the refreshed entry binds");
            assert_eq!(*served, read(handle, 6), "object {handle} at revision 6");
        }
    }

    /// A probe the host refuses — a `Conflict`, the revision moved —
    /// invalidates the entry instead of any fields being reported.
    #[test]
    fn a_refused_probe_invalidates_the_entry_instead_of_reporting_fields() {
        let mut cache = PageCache::new();
        let args = remember_get(
            &mut cache,
            0x2A,
            5,
            json!({ "/civil/position": [1.0, 2.0, 3.0], "/civil/description": "Cover" }),
        );
        cache.note_delta(&[], &[0x2A], &[]);
        assert!(cache.probe_of(0x2A).is_some());
        // The repeated read is refused: the revision moved under it. The
        // plugin invalidates; no field is reported from a refused read.
        cache.invalidate(0x2A);
        assert!(cache.probe_of(0x2A).is_none(), "nothing left to probe");
        assert!(cache
            .changed_fields(0x2A, &json!({ "values": {} }))
            .is_empty());
        assert_eq!(cache.lookup(OP_GET, &args, 5, FINGERPRINT), None);
        assert_eq!(cache.revision_of(0x2A), None);
        assert!(cache.is_empty());
    }
}
