//! The GPU patch of a wire set: which vertices and instances an edit replaced.

use super::*;

#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct WireGpuPatch {
    pub preserve_hidden: bool,
    pub changes: Arc<Vec<(Handle, ChangeKind)>>,
    pub runs: Arc<HashMap<Handle, Arc<Vec<WireModel>>>>,
    pub index_edits: Arc<Vec<WireIndexEdit>>,
    pub new_handles_are_suffix: bool,
    /// Whether Face3D / generic fill buffers can differ after this patch.
    pub face_pass_changed: bool,
    /// Whether block-text GPU buffers can differ after this patch.
    pub text_pass_changed: bool,
    /// `index_edits` do not address the set drawn (a viewport's set with
    /// its frozen layers left out): rebuild the handle index instead.
    pub rebuild_handle_index: bool,
}

impl WireGpuPatch {
    /// This patch for a set cut from the one it was made for (a drawing's
    /// lines without its 3D faces): the same changes, but the index edits
    /// address the source set, so the drawn set's handle index is rebuilt.
    pub fn for_derived_set(self: Arc<Self>) -> Arc<Self> {
        if self.rebuild_handle_index {
            return self;
        }
        Arc::new(WireGpuPatch {
            preserve_hidden: self.preserve_hidden,
            changes: Arc::clone(&self.changes),
            runs: Arc::clone(&self.runs),
            index_edits: Arc::new(Vec::new()),
            new_handles_are_suffix: self.new_handles_are_suffix,
            face_pass_changed: self.face_pass_changed,
            text_pass_changed: self.text_pass_changed,
            rebuild_handle_index: true,
        })
    }

    /// This patch for the shared base cut of its walked complex linetypes
    /// ([`WireModel::follows_scale`]): each view draws those from its overlay,
    /// so a changed reference must not bring them back into the base.
    pub fn for_base_without_walks(self: Arc<Self>) -> Arc<Self> {
        let derived = self.for_derived_set();
        if !derived.runs.values().any(|run| run.iter().any(WireModel::follows_scale)) {
            return derived;
        }
        let runs = derived
            .runs
            .iter()
            .map(|(handle, run)| {
                let run = if run.iter().any(WireModel::follows_scale) {
                    Arc::new(run.iter().filter(|wire| !wire.follows_scale()).cloned().collect())
                } else {
                    Arc::clone(run)
                };
                (*handle, run)
            })
            .collect();
        Arc::new(WireGpuPatch {
            preserve_hidden: derived.preserve_hidden,
            changes: Arc::clone(&derived.changes),
            runs: Arc::new(runs),
            index_edits: Arc::clone(&derived.index_edits),
            new_handles_are_suffix: derived.new_handles_are_suffix,
            face_pass_changed: derived.face_pass_changed,
            text_pass_changed: derived.text_pass_changed,
            rebuild_handle_index: true,
        })
    }
}

/// Combine consecutive resident edits when they happen before the renderer
/// prepares a frame. A single point acceptance can add a line and then update
/// it again while inferred constraints are applied; exposing only the final
/// patch would leave the GPU arena one version behind and force a full rebuild.
pub(super) fn compose_wire_gpu_patches(first: &WireGpuPatch, second: WireGpuPatch) -> WireGpuPatch {
    use std::collections::HashMap as StdHashMap;

    let mut change_slots = StdHashMap::with_capacity(first.changes.len() + second.changes.len());
    let mut changes = Vec::with_capacity(first.changes.len() + second.changes.len());
    for &(handle, kind) in first.changes.iter() {
        change_slots.insert(handle, changes.len());
        changes.push((handle, kind));
    }
    for &(handle, next_kind) in second.changes.iter() {
        if let Some(&slot) = change_slots.get(&handle) {
            let prior_kind = changes[slot].1;
            changes[slot].1 = match (prior_kind, next_kind) {
                // The renderer's base set never contained this handle, so an
                // add followed by a remove has no net geometry change.
                (ChangeKind::Added, ChangeKind::Removed) => ChangeKind::Removed,
                (ChangeKind::Added, _) => ChangeKind::Added,
                (ChangeKind::Removed, ChangeKind::Removed) => ChangeKind::Removed,
                (ChangeKind::Removed, _) => ChangeKind::Modified,
                (ChangeKind::Modified, ChangeKind::Removed) => ChangeKind::Removed,
                (ChangeKind::Modified, _) => ChangeKind::Modified,
                (ChangeKind::Record, next) => next,
            };
        } else {
            change_slots.insert(handle, changes.len());
            changes.push((handle, next_kind));
        }
    }

    let mut runs = (*first.runs).clone();
    for &(handle, kind) in second.changes.iter() {
        if matches!(kind, ChangeKind::Removed) {
            runs.remove(&handle);
        } else if let Some(run) = second.runs.get(&handle) {
            runs.insert(handle, Arc::clone(run));
        } else {
            runs.remove(&handle);
        }
    }

    let mut index_slots =
        StdHashMap::with_capacity(first.index_edits.len() + second.index_edits.len());
    let mut index_edits = Vec::with_capacity(first.index_edits.len() + second.index_edits.len());
    for &edit in first.index_edits.iter() {
        index_slots.insert(edit.handle, index_edits.len());
        index_edits.push(edit);
    }
    for &edit in second.index_edits.iter() {
        if let Some(&slot) = index_slots.get(&edit.handle) {
            index_edits[slot].new_len = edit.new_len;
            index_edits[slot].visible = edit.visible;
        } else {
            index_slots.insert(edit.handle, index_edits.len());
            index_edits.push(edit);
        }
    }

    WireGpuPatch {
        preserve_hidden: first.preserve_hidden && second.preserve_hidden,
        changes: Arc::new(changes),
        runs: Arc::new(runs),
        index_edits: Arc::new(index_edits),
        new_handles_are_suffix: first.new_handles_are_suffix && second.new_handles_are_suffix,
        face_pass_changed: first.face_pass_changed || second.face_pass_changed,
        text_pass_changed: first.text_pass_changed || second.text_pass_changed,
        rebuild_handle_index: first.rebuild_handle_index || second.rebuild_handle_index,
    }
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct WireIndexEdit {
    pub handle: Handle,
    pub start: usize,
    pub old_len: usize,
    pub new_len: usize,
    /// Whether the handle should exist in the selection/text slot index after
    /// the physical edit. Tombstoning keeps `old_len == new_len` but removes it
    /// from the index; restoring the vacant range adds it back without a shift.
    pub visible: bool,
}
