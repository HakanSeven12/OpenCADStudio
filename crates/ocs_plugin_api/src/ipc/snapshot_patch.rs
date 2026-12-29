//! Keeping an out-of-process plugin's cached document snapshot current after
//! the plugin's own edits.
//!
//! The clients ([`client`](crate::ipc::client), [`v4`](crate::ipc::v4)) cache
//! one full document snapshot. Dropping it after every edit made the next read
//! re-transfer the whole drawing: on a drawing of tens of megabytes a command
//! that edits and re-reads entity by entity took minutes. Instead the clients
//! defer entity refreshes in [`SnapshotCache`] and re-read only the unique
//! changed entities (`GetEntitiesBatch`) on the next `document()` /
//! `read_record()` read. Whenever a patch cannot be exact the cache is dropped
//! and the next read fetches a fresh snapshot.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::sync::OnceLock;

use document::xdata::ExtendedDataRecord;
use document::{Document, EntityType, Handle};

/// Cap on deferred handles before falling back directly to a full snapshot.
const MAX_DEFERRED_PATCH_HANDLES: usize = 100_000;

struct DirtySnapshot {
    doc: Document,
    refreshed: Vec<Handle>,
    refreshed_set: HashSet<Handle>,
}

/// Cached document snapshot with lazy `GetEntitiesBatch` patching.
///
/// Uses a two-slot state machine (`ready: OnceCell<Document>` +
/// `dirty: RefCell<Option<DirtySnapshot>>`) so `HostApi::document(&self)` can
/// safely flush pending entity refreshes and return `&Document` without
/// `unsafe`: only `&mut self` methods can move `Document` out of `ready` into
/// `dirty` (when zero `&Document` borrows exist), and the first `&self` read
/// flushes `dirty` back into `ready`.
pub(crate) struct SnapshotCache {
    ready: OnceCell<Document>,
    dirty: RefCell<Option<DirtySnapshot>>,
    /// `ready` holds an empty stand-in for a drawing the host did not send
    /// (P2-7): every read asks the host again instead of keeping it.
    stand_in: Cell<bool>,
}

impl SnapshotCache {
    pub(crate) fn new() -> Self {
        Self {
            ready: OnceCell::new(),
            dirty: RefCell::new(None),
            stand_in: Cell::new(false),
        }
    }

    pub(crate) fn clear(&mut self) {
        self.ready = OnceCell::new();
        *self.dirty.get_mut() = None;
        self.stand_in.set(false);
    }

    /// Drop a stand-in: nothing of the drawing is in it to keep current.
    /// `true` when there was one.
    fn drop_stand_in(&mut self) -> bool {
        let dropped = self.stand_in.get();
        if dropped {
            self.clear();
        }
        dropped
    }

    pub(crate) fn is_populated(&self) -> bool {
        self.ready.get().is_some() || self.dirty.borrow().is_some()
    }

    /// True if `handle` is currently known to exist in the cached snapshot
    /// (including entities queued for lazy refresh).
    pub(crate) fn has_entity(&self, handle: Handle) -> bool {
        if let Some(doc) = self.ready.get() {
            return doc.get_entity(handle).is_some();
        }
        if let Some(dirty) = self.dirty.borrow().as_ref() {
            return dirty.doc.get_entity(handle).is_some()
                || dirty.refreshed_set.contains(&handle);
        }
        false
    }

    /// Queue `handles` to be refreshed via `GetEntitiesBatch` on the next
    /// snapshot read. No-op when the cache is empty.
    pub(crate) fn queue_refresh(&mut self, handles: &[Handle]) {
        if handles.is_empty() || self.drop_stand_in() {
            return;
        }
        if self.dirty.get_mut().is_none() {
            let Some(doc) = self.ready.take() else {
                return;
            };
            *self.dirty.get_mut() = Some(DirtySnapshot {
                doc,
                refreshed: Vec::new(),
                refreshed_set: HashSet::new(),
            });
        }
        let dirty = self.dirty.get_mut().as_mut().expect("dirty initialized");
        for &handle in handles {
            if dirty.refreshed_set.insert(handle) {
                dirty.refreshed.push(handle);
            }
        }
        if dirty.refreshed_set.len() > MAX_DEFERRED_PATCH_HANDLES {
            self.clear();
        }
    }

    /// Apply host-confirmed removals immediately in-place (0 IPC). If removing
    /// drains the pending refresh set completely, promotes the snapshot back
    /// to `ready`.
    pub(crate) fn apply_removed(&mut self, handles: &[Handle]) {
        if handles.is_empty() || self.drop_stand_in() {
            return;
        }
        if let Some(doc) = self.ready.get_mut() {
            for &handle in handles {
                remove_cached(doc, handle);
            }
            return;
        }
        if let Some(dirty) = self.dirty.get_mut().as_mut() {
            for &handle in handles {
                dirty.refreshed_set.remove(&handle);
                remove_cached(&mut dirty.doc, handle);
            }
            if dirty.refreshed_set.is_empty() {
                let doc = self.dirty.get_mut().take().expect("dirty present").doc;
                let _ = self.ready.set(doc);
            }
        }
    }

    /// Mirror a host-confirmed XDATA write/removal in the cached snapshot,
    /// dropping the cache when a new `APPID` was registered on the host.
    pub(crate) fn mirror_record(
        &mut self,
        handle: Handle,
        app_name: &str,
        record: Option<ExtendedDataRecord>,
    ) {
        if self.drop_stand_in() {
            return;
        }
        if let Some(doc) = self.ready.get_mut() {
            if !mirror_record(doc, handle, app_name, record) {
                self.clear();
            }
            return;
        }
        if let Some(dirty) = self.dirty.get_mut().as_mut() {
            if record.is_some() && dirty.doc.app_ids.get(app_name).is_none() {
                self.clear();
                return;
            }
            // If `handle` is queued for refresh, the upcoming `GetEntitiesBatch`
            // will fetch the host's post-write copy including this XDATA.
            if !dirty.refreshed_set.contains(&handle)
                && !mirror_record(&mut dirty.doc, handle, app_name, record)
            {
                self.clear();
            }
        }
    }

    /// Flush any deferred refreshes via `fetch_batch` and promote the patched
    /// snapshot into `ready`. If `fetch_batch` or `apply_refreshed` fails, the
    /// snapshot is dropped so the caller falls back to a full fetch.
    pub(crate) fn flush_dirty_with(
        &self,
        fetch_batch: impl FnOnce(&[Handle]) -> Option<Vec<Option<EntityType>>>,
    ) {
        let Some(mut dirty) = self.dirty.borrow_mut().take() else {
            return;
        };
        dirty.refreshed.retain(|h| dirty.refreshed_set.remove(h));
        if dirty.refreshed.is_empty() {
            let _ = self.ready.set(dirty.doc);
            return;
        }
        let Some(fresh) = fetch_batch(&dirty.refreshed) else {
            return;
        };
        if apply_refreshed(&mut dirty.doc, &dirty.refreshed, fresh, &[]) {
            let _ = self.ready.set(dirty.doc);
        }
    }

    /// The host's drawing, when it is cached. Never a stand-in.
    pub(crate) fn ready_get(&self) -> Option<&Document> {
        self.ready.get().filter(|_| !self.stand_in.get())
    }

    #[cfg(test)]
    pub(crate) fn set_ready(&self, doc: Document) -> Result<(), Document> {
        self.ready.set(doc)
    }

    /// The cached drawing, or what `fetch` answers. A failed fetch is not
    /// kept: this read gets an empty drawing and the next one asks again.
    pub(crate) fn read(&self, fetch: impl FnOnce() -> Result<Document, String>) -> &Document {
        static EMPTY: OnceLock<Document> = OnceLock::new();
        if let Some(doc) = self.ready_get() {
            return doc;
        }
        match fetch() {
            // A stand-in may be borrowed here, so only `store` replaces it.
            Ok(doc) => {
                if self.ready.set(doc).is_err() {
                    eprintln!(
                        "[plugin] the drawing arrived after a failed fetch; it replaces the \
                         empty one on the next document_mut() or edit"
                    );
                }
            }
            Err(e) => eprintln!("[plugin] {e}; the next document() call asks again"),
        }
        self.ready
            .get()
            .unwrap_or_else(|| EMPTY.get_or_init(Document::default))
    }

    /// The drawing to change, from `fetched` when the cache holds none. After
    /// a failed fetch it is an empty stand-in, replaced by the next one that
    /// succeeds.
    pub(crate) fn store(&mut self, fetched: Result<Document, String>) {
        match fetched {
            Ok(doc) => {
                if self.drop_stand_in() {
                    eprintln!(
                        "[plugin] the drawing arrived after a failed fetch; changes made to \
                         the empty one are dropped"
                    );
                }
                self.clear();
                let _ = self.ready.set(doc);
            }
            Err(e) => {
                eprintln!("[plugin] {e}; the next document() or document_mut() call asks again");
                self.ready.get_or_init(Document::default);
                self.stand_in.set(true);
            }
        }
    }

    /// The cached drawing to change, a stand-in included.
    pub(crate) fn ready_get_mut(&mut self) -> Option<&mut Document> {
        self.ready.get_mut()
    }
}

/// Whether an edit of `entity` can change other cached data than the entity
/// itself, so the snapshot must be refetched instead of patched. An attribute
/// is stored inside its block reference; the host replaces it there.
pub(crate) fn edit_needs_full_refresh(entity: &EntityType) -> bool {
    matches!(entity, EntityType::AttributeEntity(_))
}

/// Partition `(handle, needs_full_refresh)` batch entries and their per-item
/// host outcomes into either `None` (drop the cached snapshot) or
/// `Some(handles)` (incrementally patch only the succeeded handles).
pub(crate) fn plan_batch_patch(meta: &[(Handle, bool)], results: &[bool]) -> Option<Vec<Handle>> {
    if meta
        .iter()
        .zip(results.iter())
        .any(|(&(_, full), &ok)| ok && full)
    {
        return None;
    }
    Some(
        meta.iter()
            .zip(results.iter())
            .filter_map(|(&(h, _), &ok)| ok.then_some(h))
            .collect(),
    )
}

/// Patch `doc` with the host's copies of the `refreshed` handles (`fresh`, in
/// the same order; `None` = the host no longer has the entity) and drop the
/// `removed` handles. Returns `false` when the patch cannot be exact: a length
/// mismatch, an entity that cannot be inserted, or an entity on a layer or a
/// block reference to a block that the cached tables do not know (the host
/// created it). The caller then drops the cache.
pub(crate) fn apply_refreshed(
    doc: &mut Document,
    refreshed: &[Handle],
    fresh: Vec<Option<EntityType>>,
    removed: &[Handle],
) -> bool {
    if fresh.len() != refreshed.len() {
        return false;
    }
    if fresh.iter().flatten().any(|entity| {
        !doc.layers.contains(&entity.common().layer)
            || matches!(entity, EntityType::Insert(insert)
                if doc.block_records.get(&insert.block_name).is_none())
    }) {
        return false;
    }
    for handle in removed {
        remove_cached(doc, *handle);
    }
    for (handle, entity) in refreshed.iter().zip(fresh) {
        match entity {
            Some(entity) => {
                if let Some(slot) = doc.get_entity_mut(*handle) {
                    *slot = entity;
                } else if doc.add_entity(entity).is_err() {
                    return false;
                }
            }
            None => remove_cached(doc, *handle),
        }
    }
    true
}

/// Remove `handle` the way the host does: the document keeps a block record's
/// member list apart from the entity store, so the handle leaves that too.
fn remove_cached(doc: &mut Document, handle: Handle) {
    let owner = doc
        .get_entity(handle)
        .map(|entity| entity.common().owner_handle);
    doc.remove_entity(handle);
    if let Some(owner) = owner {
        if let Some(record) = doc.block_records.iter_mut().find(|r| r.handle == owner) {
            record.entity_handles.retain(|member| *member != handle);
        }
    }
}

/// Mirror a successful `WriteRecord` (`Some`) or `RemoveRecord` (`None`) in
/// the cached snapshot, the way the host applies it: the entity's record of
/// `app_name` is replaced or dropped, together with any verbatim DWG EED of
/// that application. Returns `false` when the write registered a new
/// application id on the host (the cached APPID table does not know it); the
/// caller then drops the cache.
pub(crate) fn mirror_record(
    doc: &mut Document,
    handle: Handle,
    app_name: &str,
    record: Option<ExtendedDataRecord>,
) -> bool {
    let app_handle = doc.app_ids.get(app_name).map(|app| app.handle.value());
    if record.is_some() && app_handle.is_none() {
        return false;
    }
    let Some(entity) = doc.get_entity_mut(handle) else {
        return true;
    };
    let xdata = &mut entity.common_mut().extended_data;
    let kept: Vec<ExtendedDataRecord> = xdata
        .records()
        .iter()
        .filter(|existing| existing.application_name != app_name)
        .cloned()
        .collect();
    xdata.clear();
    for existing in kept {
        xdata.add_record(existing);
    }
    if let Some(record) = record {
        xdata.add_record(record);
    }
    if let Some(app_handle) = app_handle {
        xdata.raw_dwg_eed.retain(|(app, _)| *app != app_handle);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Point;

    fn doc_with_point() -> (Document, Handle) {
        let mut doc = Document::new();
        let handle = doc
            .add_entity(EntityType::Point(Point::from_coords(0.0, 0.0, 0.0)))
            .unwrap();
        (doc, handle)
    }

    #[test]
    fn refreshed_entities_replace_and_removed_ones_leave() {
        let (mut doc, handle) = doc_with_point();
        let mut moved = doc.get_entity(handle).unwrap().clone();
        if let EntityType::Point(point) = &mut moved {
            point.location.y = 4.0;
        }
        assert!(apply_refreshed(&mut doc, &[handle], vec![Some(moved)], &[]));
        let EntityType::Point(point) = doc.get_entity(handle).unwrap() else {
            panic!("point");
        };
        assert_eq!(point.location.y, 4.0);
        assert!(apply_refreshed(&mut doc, &[], Vec::new(), &[handle]));
        assert!(doc.get_entity(handle).is_none());
    }

    #[test]
    fn an_entity_on_a_layer_the_cache_does_not_know_is_not_patched() {
        let (mut doc, handle) = doc_with_point();
        let mut moved = doc.get_entity(handle).unwrap().clone();
        moved.common_mut().layer = "CREATED_BY_THE_HOST".to_string();
        assert!(!apply_refreshed(
            &mut doc,
            &[handle],
            vec![Some(moved)],
            &[]
        ));
    }

    #[test]
    fn a_short_batch_answer_is_not_patched() {
        let (mut doc, handle) = doc_with_point();
        assert!(!apply_refreshed(&mut doc, &[handle], Vec::new(), &[]));
    }

    #[test]
    fn a_removed_entity_leaves_its_block_member_list() {
        let (mut doc, handle) = doc_with_point();
        let owner = doc.get_entity(handle).unwrap().common().owner_handle;
        let record = doc
            .block_records
            .iter_mut()
            .find(|record| record.handle == owner)
            .expect("the owner block record");
        if !record.entity_handles.contains(&handle) {
            record.entity_handles.push(handle);
        }
        assert!(apply_refreshed(&mut doc, &[], Vec::new(), &[handle]));
        assert!(
            !doc.block_records
                .iter()
                .any(|record| record.entity_handles.contains(&handle))
        );
    }

    #[test]
    fn a_reference_to_a_block_the_cache_does_not_know_is_not_patched() {
        let (mut doc, handle) = doc_with_point();
        let mut insert = EntityType::Insert(Box::new(document::entities::Insert::new(
            "CREATED_BY_THE_HOST",
            document::types::Vector3::ZERO,
        )));
        insert.common_mut().handle = handle;
        assert!(!apply_refreshed(
            &mut doc,
            &[handle],
            vec![Some(insert)],
            &[]
        ));
    }

    #[test]
    fn only_attribute_edits_need_a_full_refresh() {
        assert!(!edit_needs_full_refresh(&EntityType::Point(Point::new())));
    }

    #[test]
    fn snapshot_cache_coalesces_refreshes_and_promotes_on_cancel() {
        let (doc, h1) = doc_with_point();
        let h2 = Handle::new(h1.value() + 1);
        let mut cache = SnapshotCache::new();
        assert!(!cache.is_populated());

        // Queueing on an empty cache is a no-op.
        cache.queue_refresh(&[h1]);
        assert!(!cache.is_populated());

        let _ = cache.set_ready(doc);
        assert!(cache.is_populated());
        assert!(cache.has_entity(h1));
        assert!(!cache.has_entity(h2));

        // Queueing duplicates + a new handle moves into Dirty without fetching.
        cache.queue_refresh(&[h1, h2, h1]);
        assert!(cache.ready_get().is_none());
        assert!(cache.has_entity(h1));
        assert!(cache.has_entity(h2));

        // Removing h2 drops it from pending refreshes; removing h1 drains the
        // refresh set completely and promotes straight back to Ready with 0 fetches.
        cache.apply_removed(&[h2]);
        assert!(!cache.has_entity(h2));
        assert!(cache.ready_get().is_none());
        cache.apply_removed(&[h1]);
        assert!(!cache.has_entity(h1));
        assert!(cache.ready_get().is_some());
        assert!(cache.ready_get().unwrap().get_entity(h1).is_none());
    }

    #[test]
    fn snapshot_cache_flushes_unique_handles_once_and_drops_on_failure() {
        let (doc, h1) = doc_with_point();
        let mut moved = doc.get_entity(h1).unwrap().clone();
        if let EntityType::Point(p) = &mut moved {
            p.location.x = 7.0;
        }
        let mut cache = SnapshotCache::new();
        let _ = cache.set_ready(doc);
        cache.queue_refresh(&[h1, h1]);

        let mut fetch_calls = 0usize;
        let moved_clone = moved.clone();
        cache.flush_dirty_with(|handles| {
            fetch_calls += 1;
            assert_eq!(handles, &[h1]);
            Some(vec![Some(moved_clone)])
        });
        assert_eq!(fetch_calls, 1);
        let EntityType::Point(p) = cache.ready_get().unwrap().get_entity(h1).unwrap() else {
            panic!("point");
        };
        assert_eq!(p.location.x, 7.0);

        // Subsequent flush on Ready is a no-op.
        cache.flush_dirty_with(|_| {
            fetch_calls += 1;
            None
        });
        assert_eq!(fetch_calls, 1);

        // A failing batch fetch drops the snapshot so caller refetches full doc.
        cache.queue_refresh(&[h1]);
        cache.flush_dirty_with(|_| None);
        assert!(!cache.is_populated());
        assert!(cache.ready_get().is_none());
    }

    #[test]
    fn a_failed_fetch_is_asked_again_and_never_kept() {
        let (doc, handle) = doc_with_point();
        let mut cache = SnapshotCache::new();
        let failed = || Err("no answer".to_string());

        // Read: the empty drawing is not cached.
        assert!(cache.read(failed).get_entity(handle).is_none());
        assert!(!cache.is_populated());
        assert!(cache.read(|| Ok(doc.clone())).get_entity(handle).is_some());

        // Change: the stand-in is there to write to, but is not the drawing.
        cache.clear();
        cache.store(failed());
        assert!(cache.ready_get_mut().is_some());
        assert!(cache.ready_get().is_none());
        cache.store(Ok(doc.clone()));
        assert!(cache.ready_get().unwrap().get_entity(handle).is_some());

        // An edit the host took drops a stand-in instead of patching it.
        cache.clear();
        cache.store(failed());
        cache.queue_refresh(&[handle]);
        assert!(!cache.is_populated());
    }
}
