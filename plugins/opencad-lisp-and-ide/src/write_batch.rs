//! Write-coalescing buffer for non-interactive managed LISP evaluations.
//!
//! Buffers pending `entmod` updates and `entdel` removals on disjoint handle
//! sets so tight loops commit in single API v45 IPC frames
//! (`HostApi::update_entities` and `HostApi::remove_entities`) instead of one
//! round-trip per entity.

use std::collections::{HashMap, HashSet};

use ocs_plugin_api::host::{EntityType, Handle};

pub(crate) const HOST_BATCH_FLUSH_LIMIT: usize = 4096;

pub(crate) enum BatchLookup<'a> {
    NotBuffered,
    Deleted,
    Updated(&'a EntityType),
}

#[derive(Default)]
pub(crate) struct HostWriteBatch {
    updates: Vec<Option<EntityType>>,
    updates_index: HashMap<Handle, usize>,
    deletes: Vec<Handle>,
    deletes_set: HashSet<Handle>,
    /// Layers already confirmed present on the host during the current turn,
    /// avoiding repeated `HostApi::document()` reads inside `entmakex` loops
    /// on non-"0" layers (which would flush `V4PluginHostApi`'s lazy cache).
    known_layers: HashSet<String>,
}

impl HostWriteBatch {
    pub(crate) fn clear(&mut self) {
        self.updates.clear();
        self.updates_index.clear();
        self.deletes.clear();
        self.deletes_set.clear();
        self.known_layers.clear();
    }

    pub(crate) fn is_known_layer(&self, layer: &str) -> bool {
        self.known_layers.contains(layer)
    }

    pub(crate) fn mark_known_layer(&mut self, layer: String) {
        self.known_layers.insert(layer);
    }

    pub(crate) fn clear_known_layers(&mut self) {
        self.known_layers.clear();
    }

    pub(crate) fn has_pending_writes(&self) -> bool {
        !self.updates_index.is_empty() || !self.deletes_set.is_empty()
    }

    pub(crate) fn lookup(&self, handle: Handle) -> BatchLookup<'_> {
        if self.deletes_set.contains(&handle) {
            return BatchLookup::Deleted;
        }
        match self
            .updates_index
            .get(&handle)
            .and_then(|&idx| self.updates.get(idx).and_then(Option::as_ref))
        {
            Some(ent) => BatchLookup::Updated(ent),
            None => BatchLookup::NotBuffered,
        }
    }

    /// If `handle` is already tracked (deleted or pending update), mutate it
    /// in place via `edit` and return `true`.
    pub(crate) fn edit_if_buffered(
        &mut self,
        handle: Handle,
        edit: impl FnOnce(&mut EntityType),
    ) -> bool {
        if self.deletes_set.contains(&handle) {
            return true;
        }
        if let Some(&idx) = self.updates_index.get(&handle) {
            if let Some(Some(ent)) = self.updates.get_mut(idx) {
                edit(ent);
            }
            return true;
        }
        false
    }

    /// Queue an entity replacement; returns `true` when the chunk limit is reached.
    pub(crate) fn queue_update(&mut self, handle: Handle, entity: EntityType) -> bool {
        if let Some(&idx) = self.updates_index.get(&handle) {
            self.updates[idx] = Some(entity);
            return self.updates.len() >= HOST_BATCH_FLUSH_LIMIT;
        }
        let idx = self.updates.len();
        self.updates.push(Some(entity));
        self.updates_index.insert(handle, idx);
        self.updates.len() >= HOST_BATCH_FLUSH_LIMIT
    }

    /// Queue an entity deletion (dropping any pending update for the same handle);
    /// returns `true` when the chunk limit is reached.
    pub(crate) fn queue_delete(&mut self, handle: Handle) -> bool {
        if let Some(idx) = self.updates_index.remove(&handle) {
            self.updates[idx] = None;
        }
        if self.deletes_set.insert(handle) {
            self.deletes.push(handle);
        }
        self.deletes.len() >= HOST_BATCH_FLUSH_LIMIT
    }

    /// Drain all pending updates and deletions to commit to the host.
    pub(crate) fn take_for_flush(&mut self) -> (Vec<EntityType>, Vec<Handle>) {
        let updates = std::mem::take(&mut self.updates)
            .into_iter()
            .flatten()
            .collect();
        self.updates_index.clear();
        let deletes = std::mem::take(&mut self.deletes);
        self.deletes_set.clear();
        (updates, deletes)
    }
}
