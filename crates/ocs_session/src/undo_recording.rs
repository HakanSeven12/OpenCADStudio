//! What `Session` answers and changes that moved from the scene's
//! `invalidation.rs`: it reads and writes only the session.

use crate::*;


impl Session {
    /// Whether a delta-undo recording is currently open.
    pub fn is_recording_undo(&self) -> bool {
        self.undo_recording.is_some()
    }

    /// Whether the open recording (if any) can be undone as an entity delta:
    /// it recorded a change, and the command touched no state that such a
    /// delta cannot restore.
    pub fn open_undo_recording_is_a_plain_delta(&self) -> bool {
        self.undo_recording
            .as_ref()
            .is_some_and(|recording| !recording.is_empty() && !recording.is_poisoned())
    }

    /// Finish and return the open recording (if any) for the app to build a
    /// history delta from.
    pub fn take_undo_recording(&mut self) -> Option<UndoRecording> {
        self.undo_recording.take()
    }

    /// Record one document.objects entry before its first mutation. This keeps
    /// Group erase and RasterImage add on targeted history rather than forcing
    /// a clone of all document structure.
    /// Record the pre-mutation image of `handle` (first touch wins); `None`
    /// for a freshly added entity. No-op when not recording.
    pub fn record_undo_before(&mut self, handle: Handle, before: Option<Arc<EntityType>>) {
        if let Some(rec) = self.undo_recording.as_mut() {
            if !rec.before.contains_key(&handle) {
                rec.order.push(handle);
                rec.before.insert(handle, before);
            }
        }
    }

    pub fn record_undo_object_before(&mut self, handle: Handle, before: Option<ObjectType>) {
        if let Some(rec) = self.undo_recording.as_mut() {
            if !rec.object_before.contains_key(&handle) {
                rec.object_order.push(handle);
                rec.object_before.insert(handle, before);
            }
        }
    }

    /// Records the drawing-wide parameter table before its first mutation in
    /// the current undo transaction.
    pub fn record_undo_named_parameters_before(&mut self) {
        let before = self.named_parameters.clone();
        if let Some(recording) = self.undo_recording.as_mut() {
            recording.named_parameters_before.get_or_insert(before);
        }
    }

    /// Flag the open recording as touching non-entity state (a new layer, a
    /// group edit, a `*D` block record) that a pure-entity delta cannot
    /// restore. The app's per-command predicate keeps this from firing.
    pub fn poison_undo_recording(&mut self) {
        if let Some(rec) = self.undo_recording.as_mut() {
            rec.poisoned = true;
        }
    }

    /// Whether a modified table had its cells or layout rewritten, not only
    /// moved, turned or scaled: its rows or columns differ from the image the
    /// open undo recording keeps; without such an image, the edit dropped
    /// the table's saved picture. A table read from a file and only moved stays
    /// as the file has it.
    pub fn table_cells_rewritten(&self, handle: Handle) -> bool {
        let Some(EntityType::Table(table)) = self.document.get_entity(handle) else {
            return false;
        };
        match self.undo_recording.as_ref() {
            Some(recording) => match recording.before.get(&handle) {
                Some(Some(before)) => match before.as_ref() {
                    EntityType::Table(before) => {
                        before.rows != table.rows || before.columns != table.columns
                    }
                    _ => true,
                },
                Some(None) => false,
                // Changed before the recording opened (a grip drag commits
                // that way): the dropped picture tells, as without one.
                None => table.block_record_handle.is_none(),
            },
            None => table.block_record_handle.is_none(),
        }
    }

    /// True when any changed handle belongs to an ordinary block definition
    /// rather than model/paper space. History replay needs this distinction:
    /// restoring a block-local entity must invalidate the assembled definition
    /// and every INSERT that consumes it, not only that entity's direct wire.
    ///
    pub fn layout_block_handles(&self) -> HashSet<Handle> {
        self.document
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Layout(layout) if !layout.block_record.is_null() => {
                    Some(layout.block_record)
                }
                _ => None,
            })
            .collect()
    }

    /// Mark the selection / hover-highlight set dirty without invalidating the
    /// (selection-independent) wire tessellation. Only the GPU xray overlay is
    /// rebuilt — no re-tessellation. Use this for pure select / deselect /
    /// hover changes; use [`bump_geometry`] when the geometry itself changed.
    pub fn bump_selection(&mut self) {
        self.selection_set.selection_generation = self.selection_set.selection_generation.wrapping_add(1);
    }
}

impl Session {
    pub fn bump_selection_set(&mut self) {
        self.selection_set.selection_fingerprint_dirty = true;
        self.selection_set.membership_generation =
            self.selection_set.membership_generation.wrapping_add(1);
        self.bump_selection();
    }
}
