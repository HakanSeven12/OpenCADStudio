pub(super) mod memory;
mod layout_switch;
mod record_changes;
mod template_layers;

use super::{
    tab_document::{
        DeltaSnapshot, HistoryCheckpoint, HistoryLabel, HistorySnapshot, ObjectEntryDelta,
        ObjectVisibilitySnapshot, ParametricConstraintsEntryDelta, PendingHistorySnapshot,
        ReferenceDesignationDelta, ReferenceSessionState, StructureSnapshot, TableEntryDelta,
        TransactionState,
    },
    OpenCADStudio,
};
use crate::scene::ObjectIsolationState;
use document::{EntityType, Handle};
use rustc_hash::{FxHashMap, FxHashSet as HashSet};
use std::sync::Arc;

const DEFAULT_HISTORY_MAX_ENTRIES: usize = 256;
const DEFAULT_HISTORY_MAX_BYTES: usize = 512 * 1024 * 1024;
/// At most this many named checkpoints live on one tab; saving another
/// evicts the oldest and reports its name.
pub(super) const HISTORY_CHECKPOINT_LIMIT: usize = 32;

/// The label of the entry that UNDO Mark leaves for UNDO Back.
pub(super) const UNDO_MARK_LABEL: &str = "UNDO Mark";

fn history_limits() -> (usize, usize) {
    use std::sync::OnceLock;
    static LIMITS: OnceLock<(usize, usize)> = OnceLock::new();
    *LIMITS.get_or_init(|| {
        let entries = std::env::var("OCS_HISTORY_MAX_ENTRIES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_HISTORY_MAX_ENTRIES);
        let mib = std::env::var("OCS_HISTORY_MAX_MB")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(DEFAULT_HISTORY_MAX_BYTES / (1024 * 1024));
        (
            if entries == 0 { usize::MAX } else { entries },
            if mib == 0 {
                usize::MAX
            } else {
                mib.saturating_mul(1024 * 1024)
            },
        )
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn defer_history_drop(entries: Vec<HistorySnapshot>) {
    if entries.is_empty() {
        return;
    }
    use std::sync::{mpsc, OnceLock};
    // Bounded queue: the drop thread normally drains instantly, but under
    // churn (repeated large trims) an unbounded channel would accumulate
    // exactly the memory the trim is trying to free. When the backlog is
    // full, drop on the calling thread instead — a bounded jank, never
    // unbounded retention.
    static TX: OnceLock<mpsc::SyncSender<Vec<HistorySnapshot>>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Vec<HistorySnapshot>>(8);
        let _ = std::thread::Builder::new()
            .name("ocs-history-drop".to_string())
            .spawn(move || {
                while let Ok(entries) = rx.recv() {
                    drop(entries);
                }
            });
        tx
    });
    match tx.try_send(entries) {
        Ok(()) => {}
        Err(mpsc::TrySendError::Full(entries)) | Err(mpsc::TrySendError::Disconnected(entries)) => {
            drop(entries);
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn defer_history_drop(entries: Vec<HistorySnapshot>) {
    drop(entries);
}

/// Pre-command state captured by [`OpenCADStudio::begin_undo`] and handed back to
/// [`OpenCADStudio::commit_undo_delta`] to close a delta entry. Lives on the
/// stack across the (synchronous) command body — no per-tab field needed.
pub(super) struct PendingDelta {
    label: HistoryLabel,
    current_layout: String,
    selected_before: Vec<Handle>,
    dirty_before: bool,
    structure_before: Option<document::Document>,
    /// The command that ran when the edit began: its last edit belongs to
    /// its run, also when the handler ends the command before it commits.
    running: Option<&'static str>,
}

pub(super) struct PendingLayerDelta {
    label: HistoryLabel,
    current_layout: String,
    selected_before: Vec<Handle>,
    dirty_before: bool,
    before: Vec<(String, Option<document::tables::Layer>)>,
    structure_before: Option<document::Document>,
    joined: bool,
}

impl PendingLayerDelta {
    pub(super) fn capture_structure(&mut self, document: &mut document::Document) {
        self.structure_before
            .get_or_insert_with(|| document.snapshot_structure());
    }
}

pub(super) struct PendingTextStyleDelta {
    label: HistoryLabel,
    current_layout: String,
    selected_before: Vec<Handle>,
    dirty_before: bool,
    before: Vec<(String, Option<document::tables::TextStyle>)>,
    joined: bool,
}

pub(super) struct PendingDimStyleDelta {
    label: HistoryLabel,
    current_layout: String,
    selected_before: Vec<Handle>,
    dirty_before: bool,
    before: Vec<(String, Option<document::tables::DimStyle>)>,
    joined: bool,
}

pub(super) struct PendingObjectDelta {
    label: HistoryLabel,
    current_layout: String,
    selected_before: Vec<Handle>,
    dirty_before: bool,
    before: FxHashMap<Handle, document::objects::ObjectType>,
    joined: bool,
}

impl OpenCADStudio {
    pub(super) fn history_label_from_active_cmd(&self, i: usize, fallback: &'static str) -> String {
        self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|cmd| cmd.name().to_string())
            .unwrap_or_else(|| fallback.to_string())
    }

    fn clear_redo_history(&mut self, i: usize) {
        let discarded = self.tabs[i].history.take_redo();
        defer_history_drop(discarded);
    }

    fn trim_history(&mut self, i: usize) {
        if self.tabs[i].history.suspend_trim {
            return;
        }
        let (max_entries, max_bytes) = history_limits();
        let discarded = memory::trim(&mut self.tabs[i].history, max_entries, max_bytes);
        defer_history_drop(discarded);
    }

    /// The name of the command that runs on tab `i`.
    fn running_command_name(&self, i: usize) -> Option<&'static str> {
        self.tabs[i].active_cmd.as_ref().map(|command| command.name())
    }

    pub(super) fn push_undo_entry(&mut self, i: usize, snapshot: HistorySnapshot) {
        let running = self.running_command_name(i);
        self.push_undo_entry_of(i, snapshot, running);
    }

    /// [`Self::push_undo_entry`] for a change that the command `running` made.
    fn push_undo_entry_of(
        &mut self,
        i: usize,
        mut snapshot: HistorySnapshot,
        running: Option<&'static str>,
    ) {
        if let HistorySnapshot::Delta(delta) = &mut snapshot {
            if delta.view.is_none() {
                delta.view = Some(Box::new(self.tabs[i].scene.view_state.camera.borrow().clone()));
            }
            self.follow_text_edits(i, delta);
            self.follow_view_templates(i, delta);
        }
        // Only what a running command changes joins its run. A change made
        // after the command ended, before the message boundary closes the
        // run, is a step of its own.
        let run = self.tabs[i].history.run_for_entry(running);
        self.tabs[i].history.push_undo_in_run(snapshot, run);
        self.tabs[i].edit_revision = self.tabs[i].edit_revision.wrapping_add(1);
        if let Some(session) = &self.tabs[i].ifccad_session {
            session.invalidate_source_generation();
        }
        self.clear_redo_history(i);
        self.trim_history(i);
    }

    /// Every edit closes as a step of the history, whichever command, editor,
    /// plugin or request made it, so this is where the start of a justified text
    /// goes along with the edit (`entities::text_start`), in the same step.
    fn follow_text_edits(&mut self, i: usize, delta: &mut DeltaSnapshot) {
        let document = &mut self.tabs[i].scene.session.document;
        let edited = delta
            .entities
            .iter()
            .map(|(handle, before, _)| (*handle, before.as_deref()));
        let moved = crate::entities::text_start::follow_edits(document, edited);
        if !moved.entities.is_empty() {
            for (handle, _, after) in &mut delta.entities {
                if moved.entities.contains(handle) {
                    *after = document.get_entity_arc(*handle);
                }
            }
        }
        // A whole structure image already holds the objects as they were.
        let whole = delta.structure.as_ref().is_some_and(StructureSnapshot::is_full);
        if moved.scales.is_empty() || whole {
            return;
        }
        let scales = moved
            .scales
            .into_iter()
            .map(|(handle, before)| ObjectEntryDelta {
                handle,
                before: Some(before),
                after: document.objects.get(&handle).cloned(),
            })
            .collect();
        let scales = StructureSnapshot::Objects(scales);
        // Undo takes the parts back in this order: the last change first.
        delta.structure = Some(match delta.structure.take() {
            Some(earlier) => StructureSnapshot::Combined(vec![scales, earlier]),
            None => scales,
        });
    }

    pub(super) fn push_object_visibility_history(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        before: ObjectIsolationState,
        selected_before: Vec<Handle>,
    ) {
        // An enclosing scope (a transaction, plugin request or node graph)
        // snapshots visibility on its own; do not close it for a sub-step.
        if self.joins_transaction_scope(i) {
            return;
        }
        self.finish_pending_history_inner(i);
        let after = self.tabs[i].scene.session.visibility.object_isolation.clone();
        let selected_after: Vec<Handle> = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        if before == after && selected_before == selected_after {
            return;
        }
        self.push_undo_entry(
            i,
            HistorySnapshot::ObjectVisibility(ObjectVisibilitySnapshot {
                before,
                after,
                selected_before,
                selected_after,
                label: label.into(),
            }),
        );
    }

    pub(super) fn push_entity_group_history(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        before: Vec<(Handle, Arc<EntityType>)>,
        object_before: Vec<(Handle, document::objects::ObjectType)>,
        dirty_before: bool,
    ) {
        if self.joins_outer_undo_scope(i) {
            return;
        }
        self.finish_pending_history(i);
        let entities: Vec<_> = before
            .into_iter()
            .filter_map(|(handle, original)| {
                let after = self.tabs[i].scene.session.document.get_entity_arc(handle)?;
                Some((handle, Some(original), Some(after)))
            })
            .collect();
        let objects: Vec<_> = object_before
            .into_iter()
            .filter_map(|(handle, before)| {
                let after = self.tabs[i].scene.session.document.objects.get(&handle).cloned();
                (Some(before.clone()) != after).then_some(ObjectEntryDelta {
                    handle,
                    before: Some(before),
                    after,
                })
            })
            .collect();
        if entities.is_empty() && objects.is_empty() {
            return;
        }
        let selected: Vec<Handle> = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities,
            current_layout_before: self.tabs[i].scene.session.current_layout.clone(),
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: selected.clone(),
            selected_after: selected,
            dirty_before,
            dirty_after: true,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: (!objects.is_empty()).then_some(StructureSnapshot::Objects(objects)),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: label.into(),
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    pub(super) fn defer_live_entity_history_after(&mut self, i: usize, handle: Handle) {
        let Some(mut entry) = self.tabs[i].history.last_undo_mut() else {
            return;
        };
        let HistorySnapshot::Delta(delta) = &mut *entry else {
            return;
        };
        if let Some((_, _, after)) = delta
            .entities
            .iter_mut()
            .find(|(entry_handle, _, _)| *entry_handle == handle)
        {
            *after = None;
        }
    }

    /// Whether the most recent undo entry created `handle` (and no redo entries
    /// sit above it), so an asynchronous completion can fold into that same
    /// creation step.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn top_undo_created_entity(&self, i: usize, handle: Handle) -> bool {
        if !self.tabs[i].history.redo_stack.is_empty() {
            return false;
        }
        let Some(HistorySnapshot::Delta(delta)) = self.tabs[i].history.last_undo() else {
            return false;
        };
        delta.entities.iter().any(|(entry_handle, before, after)| {
            *entry_handle == handle && before.is_none() && after.is_some()
        })
    }

    pub(super) fn finish_live_entity_history(&mut self, i: usize, handle: Handle) {
        let Some(after) = self.tabs[i].scene.session.document.get_entity_arc(handle) else {
            return;
        };
        let selected_after = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        let current_layout_after = self.tabs[i].scene.session.current_layout.clone();
        let dirty_after = self.tabs[i].dirty;
        let Some(mut entry) = self.tabs[i].history.last_undo_mut() else {
            return;
        };
        let HistorySnapshot::Delta(delta) = &mut *entry else {
            return;
        };
        let Some((_, _, entry_after)) = delta
            .entities
            .iter_mut()
            .find(|(entry_handle, _, _)| *entry_handle == handle)
        else {
            return;
        };
        *entry_after = Some(after);
        delta.selected_after = selected_after;
        delta.current_layout_after = current_layout_after;
        delta.dirty_after = dirty_after;
    }

    pub(super) fn discard_last_undo_entry(&mut self, i: usize) {
        let held = self.tabs[i]
            .history
            .pending
            .as_ref()
            .is_some_and(|pending| pending.held);
        if self.joins_outer_undo_scope(i) || held {
            return;
        }
        if self.tabs[i].history.pending.take().is_some() {
            self.tabs[i].scene.session.document.end_entity_change_recording();
            return;
        }
        if let Some(discarded) = self.tabs[i].history.pop_undo() {
            defer_history_drop(vec![discarded]);
        }
    }

    fn align_added_entity_structure(
        before: &mut document::Document,
        after: &document::Document,
        added_handles: &[Handle],
    ) {
        if added_handles.is_empty() {
            return;
        }
        if before.next_handle() > after.next_handle() {
            // A whole-document replacement can move the allocator backwards.
            document::Document::align_added_entity_structure(before, after, added_handles);
            return;
        }

        super::block_editor::normalize_allocation(before, after.next_handle());
        before.header.handle_seed = after.header.handle_seed;
        let added: rustc_hash::FxHashSet<_> = added_handles.iter().copied().collect();
        let mut after_blocks = rustc_hash::FxHashMap::default();
        for record in after.block_records.iter() {
            after_blocks
                .entry(record.handle)
                .or_insert(&record.entity_handles);
        }
        // A paste usually changes membership in one space. Index the records
        // once so unrelated block definitions only cost a lookup.
        for record in before.block_records.iter_mut() {
            let Some(&after_members) = after_blocks.get(&record.handle) else {
                continue;
            };
            let before_members = &record.entity_handles;
            if before_members == after_members {
                continue;
            }
            // TEXT and MTEXT usually append one handle to a large space.
            // An unchanged prefix cancels out even after filtering both sides.
            let appended = after_members
                .strip_prefix(before_members.as_slice())
                .is_some_and(|tail| tail.iter().all(|handle| added.contains(handle)));
            if appended
                || before_members
                    .iter()
                    .filter(|handle| !added.contains(handle))
                    .eq(after_members.iter().filter(|handle| !added.contains(handle)))
            {
                record.entity_handles.clone_from(after_members);
            }
        }
    }

    pub(super) fn finish_pending_history(&mut self, i: usize) {
        if self.joins_outer_undo_scope(i) {
            return;
        }
        self.finish_pending_history_inner(i);
    }

    /// Whether the open pending history on tab `i` holds changes against
    /// the snapshot it took when it opened — the structure half of the
    /// step-landing comparison, readable without consuming the scope's
    /// entity before-images. A write request that joined the open group
    /// asks this beside its entity probe: its answer names the group's step
    /// when the group will land one.
    pub(super) fn pending_holds_changes(&mut self, i: usize) -> bool {
        let (mut expected, switched_layout) = {
            let pending = self.tabs[i].history.pending.as_ref();
            let Some(pending) = pending else {
                return false;
            };
            (pending.structure_before.clone(), pending.switched_layout)
        };
        let now = self.tabs[i].scene.session.document.snapshot_structure();
        if switched_layout {
            let current = &self.tabs[i].scene.session.current_layout;
            layout_switch::take_over(&mut expected, &now, current);
        }
        expected != now && !Self::only_took_handles(&expected, &now)
    }

    /// Whether `after` is `before` with nothing but handles taken: what was
    /// made with them is gone again. That is no change to undo.
    fn only_took_handles(before: &document::Document, after: &document::Document) -> bool {
        if before.next_handle() >= after.next_handle() {
            return false;
        }
        let mut before = before.clone();
        super::block_editor::normalize_allocation(&mut before, after.next_handle());
        before.header.handle_seed = after.header.handle_seed;
        before == *after
    }

    /// Whether a step in which a plugin went to another layout did nothing but
    /// that: going there is no edit, and neither is what was made and taken
    /// away again on the way (#5964).
    fn only_switched_layout(
        &self,
        i: usize,
        pending: &PendingHistorySnapshot,
        before_images: &[(Handle, Option<Arc<EntityType>>)],
        after: &document::Document,
    ) -> bool {
        let scene = &self.tabs[i].scene;
        let sheets = scene.sheet_viewport_handles();
        let entities_stay = before_images.iter().all(|(handle, before)| {
            match (before, scene.session.document.get_entity_arc(*handle)) {
                (None, None) => true,
                (Some(before), Some(after)) => {
                    Arc::ptr_eq(before, &after)
                        || sheets.contains(handle)
                            && layout_switch::same_but_for_view(before, &after)
                }
                _ => false,
            }
        });
        if !entities_stay {
            return false;
        }
        let mut before = pending.structure_before.clone();
        layout_switch::take_over(&mut before, after, &scene.session.current_layout);
        before == *after || Self::only_took_handles(&before, after)
    }

    /// What a step changed outside the entities. Extended data registers its
    /// application when that is new; a step that did only that keeps the new
    /// entries alone, since restoring the whole structure redraws everything.
    fn structure_delta(
        before: document::Document,
        after: &document::Document,
    ) -> Option<StructureSnapshot> {
        if before == *after || Self::only_took_handles(&before, after) {
            return None;
        }
        let registered: Vec<_> = after
            .app_ids
            .iter()
            .filter(|app| !before.app_ids.contains(&app.name))
            .cloned()
            .collect();
        if registered.is_empty() {
            return Some(StructureSnapshot::Full(before));
        }
        let mut with_registered = before.clone();
        for app in &registered {
            let _ = with_registered.app_ids.add(app.clone());
        }
        let handles: Vec<Handle> = registered.iter().map(|app| app.handle).collect();
        Self::align_added_entity_structure(&mut with_registered, after, &handles);
        if with_registered != *after {
            return Some(StructureSnapshot::Full(before));
        }
        Some(StructureSnapshot::Applications(
            registered
                .into_iter()
                .map(|app| TableEntryDelta {
                    name: app.name.clone(),
                    before: None,
                    after: Some(app),
                })
                .collect(),
        ))
    }

    fn finish_pending_history_inner(&mut self, i: usize) {
        let Some(mut pending) = self.tabs[i].history.pending.take() else {
            return;
        };
        // The step's edits may have resolved, reopened, added or removed a
        // review note.
        self.refresh_review_notes(i);
        self.tabs[i].scene.session.document.end_entity_change_recording();
        self.reconcile_block_edit_membership(i);
        let structure_after = self.tabs[i].scene.session.document.snapshot_structure();
        let mut before_images = pending.recorder.take_before_images();
        if !pending.added_by_replacement.is_empty() {
            let recorded: rustc_hash::FxHashSet<Handle> =
                before_images.iter().map(|(handle, _)| *handle).collect();
            before_images.extend(
                std::mem::take(&mut pending.added_by_replacement)
                    .into_iter()
                    .filter(|handle| !recorded.contains(handle))
                    .map(|handle| (handle, None)),
            );
        }
        let added_handles: Vec<Handle> = before_images
            .iter()
            .filter_map(|(handle, before)| {
                (before.is_none() && self.tabs[i].scene.session.document.get_entity(*handle).is_some())
                    .then_some(*handle)
            })
            .collect();
        // Entities the step made and took away again leave the document as it
        // was but for the edit mark: such a step keeps the redo chain (#5964).
        let made_and_removed = before_images.iter().any(|(handle, before)| {
            before.is_none() && self.tabs[i].scene.session.document.get_entity(*handle).is_none()
        });
        let block_members = self.tabs[i]
            .active_block_edit_session()
            .and_then(|session| {
                pending
                    .structure_before
                    .block_records
                    .get(&session.block_name)
                    .map(|record| (session.block_name.clone(), record.entity_handles.clone()))
            });
        Self::align_added_entity_structure(
            &mut pending.structure_before,
            &structure_after,
            &added_handles,
        );
        if let Some((name, members)) = block_members {
            if let Some(record) = pending.structure_before.block_records.get_mut(&name) {
                record.entity_handles = members;
            }
        }
        let only_switched = pending.switched_layout
            && self.only_switched_layout(i, &pending, &before_images, &structure_after);
        let structure =
            Self::structure_delta(pending.structure_before, &structure_after).map(|structure| {
                match structure {
                    StructureSnapshot::Full(document) if pending.plugin_owned => {
                        StructureSnapshot::Plugin {
                            document,
                            written: pending.written_records,
                        }
                    }
                    structure => structure,
                }
            });
        let entities: Vec<_> = before_images
            .into_iter()
            .map(|(handle, before)| {
                let after = self.tabs[i].scene.session.document.get_entity_arc(handle);
                (handle, before, after)
            })
            .filter(|(_, before, after)| match (before, after) {
                (Some(before), Some(after)) => !Arc::ptr_eq(before, after),
                (None, None) => false,
                _ => true,
            })
            .collect();
        let selected_after: Vec<Handle> = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        let dirty_after = self.tabs[i].dirty;
        let active_layer_after = self.tabs[i].active_layer.clone();
        // The designation set is scene state mutated through the plugin API:
        // a scope that (un)marked entities carries the first-touch before
        // values here; the after value is whatever the set holds now, and
        // only untouched-value entries drop out (an idempotent re-mark never
        // got recorded in the first place).
        let reference_designations: Vec<_> = pending
            .reference_designations_before
            .into_iter()
            .filter_map(|(handle, before)| {
                let after = self.tabs[i].scene.session.visibility.reference_only.is_marked(handle);
                (before != after).then_some(ReferenceDesignationDelta {
                    handle,
                    before,
                    after,
                })
            })
            .collect();
        let reference_session_after = self.reference_session_state(i);
        // A rename changes the names in the reference report even if the
        // handles, unloaded set and file timestamps all stayed the same.
        let reference_session = (pending.reference_session_before != reference_session_after
            || pending.label.as_str() == "XREF-RENAME")
            .then_some((pending.reference_session_before, reference_session_after));
        let visibility_after = self.tabs[i].scene.session.visibility.visibility_states.clone();
        let visibility_states = (pending.visibility_states_before != visibility_after)
            .then_some((pending.visibility_states_before, visibility_after));
        let sets_after = &self.tabs[i].scene.session.parametric_constraints;
        let mut parametric_constraints: Vec<ParametricConstraintsEntryDelta> = Vec::new();
        for scope in pending
            .parametric_constraints_before
            .iter()
            .chain(sets_after)
            .map(|set| set.scope)
        {
            if parametric_constraints
                .iter()
                .any(|entry| entry.scope == scope)
            {
                continue;
            }
            let find =
                |sets: &[crate::scene::parametric_constraints::ParametricConstraintSet]| {
                    sets.iter()
                        .find(|set| set.scope == scope)
                        .cloned()
                        .unwrap_or_else(|| {
                            crate::scene::parametric_constraints::ParametricConstraintSet::new(
                                scope,
                            )
                        })
                };
            let before = find(&pending.parametric_constraints_before);
            let after = find(sets_after);
            // A set can change without its constraint list changing: dropping
            // the entry of a dimension that was erased on its own is exactly
            // that, and undo has to put it back.
            if before.constraints != after.constraints || before.dimensions != after.dimensions {
                parametric_constraints.push(ParametricConstraintsEntryDelta {
                    scope,
                    before,
                    after,
                });
            }
        }
        let graph = pending
            .graph_before
            .take()
            .map(|before| Box::new((before, self.tabs[i].graph.undo_state())));
        let named_parameters_after = self.tabs[i].scene.named_parameters();
        let named_parameters =
            (&pending.named_parameters_before != named_parameters_after).then(|| {
                (
                    pending.named_parameters_before,
                    named_parameters_after.clone(),
                )
            });
        // The group went to another layout, and nothing else is left of it. The
        // selection is let go by the switch itself.
        let (structure, entities) = match only_switched {
            true => (None, Vec::new()),
            false => (structure, entities),
        };
        if !pending.keep_empty
            && graph.is_none()
            && named_parameters.is_none()
            && visibility_states.is_none()
            && entities.is_empty()
            && reference_designations.is_empty()
            && reference_session.is_none()
            && parametric_constraints.is_empty()
            && structure.is_none()
            && (pending.selected_before == selected_after
                || (only_switched && selected_after.is_empty()))
            && (pending.dirty_before == dirty_after || made_and_removed || only_switched)
            && pending.active_layer == active_layer_after
        {
            return;
        }
        let delta = DeltaSnapshot {
            visibility_states,
            entities,
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after,
            dirty_before: pending.dirty_before,
            dirty_after,
            view: None,
            active_layer: (pending.active_layer != active_layer_after)
                .then_some((pending.active_layer, active_layer_after)),
            layiso_state: None,
            structure,
            parametric_constraints,
            reference_designations,
            reference_session,
            graph,
            named_parameters,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    /// Finish the pending history step, dropping it when it changed nothing
    /// even if it was opened as a mark ([`Self::push_undo_mark`]).
    pub(super) fn drop_unchanged_pending_history(&mut self, i: usize) {
        let held = self.tabs[i]
            .history
            .pending
            .as_ref()
            .is_some_and(|pending| pending.held);
        if self.joins_outer_undo_scope(i) || held {
            return;
        }
        if let Some(pending) = self.tabs[i].history.pending.as_mut() {
            pending.keep_empty = false;
        }
        self.finish_pending_history(i);
    }

    /// Takes back what a failed command recorded: its open undo record is
    /// completed, each record above `depth` on the active tab is undone
    /// with no notice, and the redo entries that this makes are dropped, so
    /// REDO cannot bring the failed command back. Returns the number of
    /// records taken back.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn roll_back_to_undo_depth(&mut self, depth: usize) -> usize {
        let i = self.active_tab;
        self.finish_all_pending_history();
        let steps = self.tabs[i].history.undo_stack.len().saturating_sub(depth);
        if steps == 0 {
            return 0;
        }
        self.undo_entries_reported(steps, false);
        let redo = self.tabs[i].history.take_redo();
        defer_history_drop(redo);
        steps
    }

    pub(super) fn finish_all_pending_history(&mut self) {
        #[cfg(all(test, not(target_arch = "wasm32")))]
        super::update::panic_guard::test_panic_point(
            super::update::panic_guard::TestPanicAt::BeforeMessageEnd,
        );
        // A graph evaluation drives nested updates (an object node writes
        // through the Properties path); its step closes after it, as one.
        if self.graph_undo_open {
            return;
        }
        for i in 0..self.tabs.len() {
            // A plugin's scope spans the commands its running request drives;
            // the message boundary after the request closes it.
            let grouping = self.tabs[i]
                .active_cmd
                .as_ref()
                .is_some_and(|command| command.groups_undo());
            let held = self.tabs[i]
                .history
                .pending
                .as_ref()
                .is_some_and(|pending| pending.held);
            if !self.joins_plugin_scope(i) && !grouping && !held && !self.grip_settle_writes(i) {
                self.finish_pending_history(i);
            }
            // What one command changes is one undo step: its run closes at
            // the first boundary with no command running.
            if self.tabs[i].active_cmd.is_none() {
                self.tabs[i].history.end_command_run();
            }
        }
    }

    /// A plugin is settling a drag of its grip on tab `i` and has its undo
    /// step open: its writes come in over several messages, and the end of
    /// the settle closes the step.
    fn grip_settle_writes(&self, i: usize) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let settling = self.is_plugin_grip_settling() && self.tabs[i].active_plugin_grip.is_some();
        #[cfg(target_arch = "wasm32")]
        let settling = false;
        settling && self.tabs[i].history.pending.as_ref().is_some_and(|pending| pending.plugin_owned)
    }

    /// A plugin request is running — or a plugin's interactive command is
    /// committing while a plugin undo group is held — and tab `i` has the
    /// plugin's open scope: edits join it instead of closing it.
    fn joins_plugin_scope(&self, i: usize) -> bool {
        self.tabs[i].history.pending.as_ref().is_some_and(|pending| {
            pending.plugin_owned
                && (self.plugins.plugin_request_active
                    || (pending.held
                        && self.tabs[i]
                            .active_cmd
                            .as_ref()
                            .is_some_and(|cmd| cmd.plugin_command().is_some_and(|c| c.is_plugin_command()))))
        })
    }

    /// An enclosing multi-operation undo scope (node graph evaluation or a
    /// plugin-driven command inside an open plugin undo scope) is active:
    /// inner commands join it instead of closing, replacing, or discarding it.
    fn joins_outer_undo_scope(&self, i: usize) -> bool {
        self.graph_undo_open || self.joins_plugin_scope(i) || self.joins_transaction_scope(i)
    }

    /// An automation transaction holds this tab's pending scope: every edit
    /// belongs to that one snapshot until it commits or rolls back.
    pub(super) fn joins_transaction_scope(&self, i: usize) -> bool {
        self.tabs.get(i).is_some_and(|tab| {
            tab.history.transaction.is_some()
                && tab
                    .history
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.transaction_owned)
        })
    }

    /// The tab currently holding an automation transaction, if any. Only one
    /// transaction may be open across all documents.
    pub(super) fn open_transaction_tab(&self) -> Option<(usize, TransactionState)> {
        self.tabs.iter().enumerate().find_map(|(i, tab)| {
            tab.history
                .transaction
                .as_ref()
                .map(|tx| (i, tx.clone()))
        })
    }

    /// Open a transaction on tab `i`: hold the pending history scope so every
    /// edit joins it and no message boundary closes it. Callers validate that
    /// no other transaction or outer scope is open.
    pub(super) fn begin_transaction(
        &mut self,
        i: usize,
        id: String,
        label: String,
        client: String,
    ) -> Result<(), String> {
        if self.graph_undo_open || self.joins_plugin_scope(i) {
            return Err("Another undo scope is already open".to_string());
        }
        self.finish_pending_history(i);
        self.push_undo_snapshot(i, label.clone());
        let Some(pending) = self.tabs[i].history.pending.as_mut() else {
            return Err("Could not open a transaction history scope".to_string());
        };
        pending.held = true;
        pending.transaction_owned = true;
        let document_id = self.tabs[i].id;
        let undo_depth = self.tabs[i].history.undo_stack.len();
        self.tabs[i].history.transaction = Some(TransactionState {
            id,
            label,
            client,
            document_id,
            undo_depth,
            started: iced::time::Instant::now(),
        });
        Ok(())
    }

    /// Commit the open transaction on tab `i` as one undo step. Returns the
    /// label of the transaction and how many undo entries it added (0 when it
    /// changed nothing).
    pub(super) fn commit_transaction(&mut self, i: usize) -> Option<(String, usize)> {
        let tx = self.tabs[i].history.transaction.take()?;
        let before = self.tabs[i].history.undo_stack.len();
        if let Some(pending) = self.tabs[i].history.pending.as_mut() {
            pending.held = false;
            pending.transaction_owned = false;
        }
        self.finish_pending_history_inner(i);
        let after = self.tabs[i].history.undo_stack.len();
        Some((tx.label, after.saturating_sub(before)))
    }

    /// Roll the open transaction on tab `i` back to the state it began from.
    /// The uncommitted changes are completed into one temporary entry, undone,
    /// and that entry is dropped while redo entries that predated the
    /// transaction are preserved. Returns the number of entries taken back.
    pub(super) fn rollback_transaction(&mut self, i: usize) -> Option<usize> {
        let tx = self.tabs[i].history.transaction.take()?;
        let previous_suspend = std::mem::replace(&mut self.tabs[i].history.suspend_trim, true);
        let redo = self.tabs[i].history.detach_redo();
        if let Some(pending) = self.tabs[i].history.pending.as_mut() {
            pending.held = false;
            pending.transaction_owned = false;
        }
        self.finish_pending_history_inner(i);
        let created = self.tabs[i]
            .history
            .undo_stack
            .len()
            .saturating_sub(tx.undo_depth);
        if created > 0 {
            let previous_tab = self.active_tab;
            if previous_tab != i {
                self.active_tab = i;
            }
            self.undo_entries_reported(created, false);
            self.active_tab = previous_tab;
            let generated = self.tabs[i].history.take_redo();
            defer_history_drop(generated);
        }
        self.tabs[i].history.suspend_trim = previous_suspend;
        self.tabs[i].history.restore_redo(redo);
        Some(created)
    }

    /// The state identity of the current undo position on tab `i`.
    fn current_history_serial(&self, i: usize) -> u64 {
        let history = &self.tabs[i].history;
        let depth = history.undo_stack.len();
        if depth == 0 {
            history.base_serial
        } else {
            history.undo_stack.serial_at(depth - 1).unwrap_or(0)
        }
    }

    /// Save a named checkpoint at the current undo position. Returns the name
    /// of the oldest checkpoint evicted by the per-tab cap, if any.
    pub(super) fn save_history_checkpoint(&mut self, i: usize, name: String) -> Option<String> {
        self.finish_pending_history(i);
        let serial = self.current_history_serial(i);
        let undo_depth = self.tabs[i].history.undo_stack.len();
        let revision = self.tabs[i].edit_revision;
        let checkpoints = &mut self.tabs[i].history.checkpoints;
        checkpoints.retain(|checkpoint| checkpoint.name != name);
        checkpoints.push(HistoryCheckpoint {
            name,
            undo_depth,
            serial,
            revision,
        });
        if checkpoints.len() > HISTORY_CHECKPOINT_LIMIT {
            return Some(checkpoints.remove(0).name);
        }
        None
    }

    /// Restore the named checkpoint on tab `i`. Returns the direction and
    /// number of history entries replayed, or an error code when the mark is
    /// absent or no longer reachable on the current stream.
    pub(super) fn restore_history_checkpoint(
        &mut self,
        i: usize,
        name: &str,
    ) -> Result<(&'static str, usize), &'static str> {
        let checkpoint = self.tabs[i]
            .history
            .checkpoints
            .iter()
            .find(|checkpoint| checkpoint.name == name)
            .cloned()
            .ok_or("checkpoint_not_found")?;
        self.finish_pending_history(i);
        let current_depth = self.tabs[i].history.undo_stack.len();
        if checkpoint.undo_depth > current_depth {
            let need = checkpoint.undo_depth - current_depth;
            let redo_len = self.tabs[i].history.redo_stack.len();
            if need > redo_len {
                return Err("stale_checkpoint");
            }
            let serial = self.tabs[i]
                .history
                .redo_stack
                .serial_at(redo_len - need)
                .unwrap_or(0);
            if serial != checkpoint.serial {
                return Err("stale_checkpoint");
            }
            self.redo_entries_reported(need, false);
            Ok(("redo", need))
        } else if checkpoint.undo_depth < current_depth {
            let need = current_depth - checkpoint.undo_depth;
            let serial = if checkpoint.undo_depth == 0 {
                self.tabs[i].history.base_serial
            } else {
                self.tabs[i]
                    .history
                    .undo_stack
                    .serial_at(checkpoint.undo_depth - 1)
                    .unwrap_or(0)
            };
            if serial != checkpoint.serial {
                return Err("stale_checkpoint");
            }
            let previous_tab = self.active_tab;
            if previous_tab != i {
                self.active_tab = i;
            }
            self.undo_entries_reported(need, false);
            self.active_tab = previous_tab;
            Ok(("undo", need))
        } else {
            if self.current_history_serial(i) != checkpoint.serial {
                return Err("stale_checkpoint");
            }
            Ok(("none", 0))
        }
    }

    /// Remove the named checkpoint from tab `i`. Returns whether it existed.
    pub(super) fn discard_history_checkpoint(&mut self, i: usize, name: &str) -> bool {
        let checkpoints = &mut self.tabs[i].history.checkpoints;
        let before = checkpoints.len();
        checkpoints.retain(|checkpoint| checkpoint.name != name);
        checkpoints.len() != before
    }

    fn reference_session_state(&self, i: usize) -> ReferenceSessionState {
        ReferenceSessionState {
            xref_unloaded: self.tabs[i].xref_unloaded.clone(),
            xref_stat_cache: self.tabs[i].xref_stat_cache.clone(),
        }
    }

    pub(super) fn push_undo_snapshot(&mut self, i: usize, label: impl Into<HistoryLabel>) {
        if self.joins_outer_undo_scope(i) {
            return;
        }
        self.finish_pending_history(i);
        let label = label.into();
        let current_layout = self.tabs[i].scene.session.current_layout.clone();
        let selected_before = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        let dirty_before = self.tabs[i].dirty;
        let structure_before = self.tabs[i].scene.session.document.snapshot_structure();
        let recorder = self.tabs[i].scene.session.document.begin_entity_change_recording();
        self.tabs[i].history.pending = Some(PendingHistorySnapshot {
            visibility_states_before: self.tabs[i].scene.session.visibility.visibility_states.clone(),
            label,
            current_layout,
            active_layer: self.tabs[i].active_layer.clone(),
            selected_before,
            dirty_before,
            structure_before,
            recorder,
            reference_designations_before: Vec::new(),
            reference_session_before: self.reference_session_state(i),
            parametric_constraints_before: self.tabs[i].scene.session.parametric_constraints.clone(),
            named_parameters_before: self.tabs[i].scene.named_parameters().clone(),
            plugin_owned: false,
            transaction_owned: false,
            keep_empty: false,
            held: false,
            lent: None,
            graph_before: None,
            added_by_replacement: Vec::new(),
            written_records: Default::default(),
            switched_layout: false,
        });
    }

    /// Entities that came into drawing `i` with a document put in place
    /// inside the open step (a DGN import into a new drawing, built off the
    /// UI thread). The step's recorder sees only edits made through the
    /// document, so they are named here; the step records them as added,
    /// and undo removes them.
    pub(super) fn note_entities_added(&mut self, i: usize, handles: Vec<Handle>) {
        if let Some(pending) = self.tabs[i].history.pending.as_mut() {
            pending.added_by_replacement.extend(handles);
        }
    }

    /// Record the pre-mutation value of a reference-only designation (API v9)
    /// into the open plugin pending scope — first touch wins. No-op when no
    /// scope is open: like the XRecord methods, a designation change must open
    /// its own scope before mutating, so by the time this runs a scope either
    /// covers it or the caller owns one.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn record_reference_designation_before_pending(
        &mut self,
        i: usize,
        handle: Handle,
        before: bool,
    ) {
        if let Some(pending) = self.tabs[i].history.pending.as_mut() {
            if !pending
                .reference_designations_before
                .iter()
                .any(|(recorded, _)| *recorded == handle)
            {
                pending.reference_designations_before.push((handle, before));
            }
        }
    }

    /// [`Self::push_undo_snapshot`] for a command that is an undo step even
    /// when it changes nothing (UNDO and U then name it and undo nothing).
    pub(super) fn push_undo_mark(&mut self, i: usize, label: impl Into<HistoryLabel>) {
        if self.joins_outer_undo_scope(i) {
            return;
        }
        self.push_undo_snapshot(i, label);
        if let Some(pending) = self.tabs[i].history.pending.as_mut() {
            pending.keep_empty = true;
        }
    }

    /// Begin undo capture for an entity edit that will touch `touched` entities.
    /// Starts a cheap Scene delta recording and returns the pre-command state to
    /// pass to [`OpenCADStudio::commit_undo_delta`] after the mutation. A command
    /// that may touch layers/objects/block records also retains a structure-only
    /// document image; the O(N) entity store is excluded.
    pub(super) fn begin_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        _touched: usize,
        delta_safe: bool,
    ) -> Option<PendingDelta> {
        // While a plugin request drives a command inside the plugin's open
        // `push_undo` scope, JOIN that scope instead of closing it: a re-bond
        // composed of writes + constraints + replays is ONE plugin-labeled
        // step. The returned delta never commits: no scene recording was
        // begun, so `commit_undo_delta` no-ops.
        // A node graph step is one undo step: what its operations run joins it.
        if self.graph_undo_open {
            return None;
        }
        // Inside an automation transaction the outer pending snapshot
        // already records every document edit; inner commands must not open a
        // delta recording of their own or land separate undo entries.
        if self.joins_transaction_scope(i) {
            let label = label.into();
            return Some(PendingDelta {
                label,
                current_layout: self.tabs[i].scene.session.current_layout.clone(),
                selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
                dirty_before: self.tabs[i].dirty,
                structure_before: None,
                running: self.running_command_name(i),
            });
        }
        if self.joins_plugin_scope(i) {
            let label = label.into();
            let structure_before = (!delta_safe || self.tabs[i].active_block_edit.is_some())
                .then(|| self.tabs[i].scene.session.document.snapshot_structure());
            return Some(PendingDelta {
                label,
                current_layout: self.tabs[i].scene.session.current_layout.clone(),
                selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
                dirty_before: self.tabs[i].dirty,
                structure_before,
                running: self.running_command_name(i),
            });
        }
        self.finish_pending_history(i);
        let label = label.into();
        let structure_before = (!delta_safe || self.tabs[i].active_block_edit.is_some())
            .then(|| self.tabs[i].scene.session.document.snapshot_structure());
        self.tabs[i].scene.begin_undo_recording();
        if let Some(recording) = self.tabs[i].scene.session.undo_recording.as_mut() {
            recording.structure_kept = structure_before.is_some();
        }
        Some(PendingDelta {
            label,
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            structure_before,
            running: self.running_command_name(i),
        })
    }

    pub(super) fn begin_layer_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        names: &[String],
    ) -> PendingLayerDelta {
        let joined = self.joins_outer_undo_scope(i);
        if !joined {
            self.finish_pending_history(i);
        }
        PendingLayerDelta {
            label: label.into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            before: names
                .iter()
                .map(|name| {
                    (
                        name.clone(),
                        self.tabs[i].scene.session.document.layers.get(name).cloned(),
                    )
                })
                .collect(),
            structure_before: None,
            joined,
        }
    }

    /// LAYERP: put the layers' properties back as they were before the last
    /// layer-property change. One ordinary undo step itself.
    pub(super) fn layer_previous(&mut self, i: usize) {
        let Some(before) = self.tabs[i].layer_previous.pop() else {
            self.command_line
                .push_info(crate::t!("No previous layer state.").as_ref());
            return;
        };
        // Matched by handle: a layer renamed since, or a new one that took the
        // old name, must not get another record's handle. Name and handle
        // stay as they are now; only the properties go back.
        let names: Vec<String> = before
            .iter()
            .filter_map(|old| {
                self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .find(|layer| layer.handle == old.handle)
                    .map(|layer| layer.name.clone())
            })
            .collect();
        if names.is_empty() {
            self.command_line
                .push_info(crate::t!("No previous layer state.").as_ref());
            return;
        }
        let undo = self.begin_layer_undo(i, "LAYERP", &names);
        for mut old in before {
            if let Some(current) = self.tabs[i]
                .scene
                .session.document
                .layers
                .iter_mut()
                .find(|layer| layer.handle == old.handle)
            {
                old.name = std::mem::take(&mut current.name);
                *current = old;
            }
        }
        self.tabs[i].scene.invalidate_layer_visibility(&names);
        self.tabs[i].scene.invalidate_layer_dependencies(&names);
        self.tabs[i].dirty = true;
        self.layer_manager.restoring_layer_previous = true;
        self.commit_layer_undo(i, undo);
        self.layer_manager.restoring_layer_previous = false;
        self.refresh_layer_panel();
        self.sync_ribbon_layers();
        self.command_line
            .push_output(crate::tf!("LAYERP: {} layer(s) restored.", names.len()).as_ref());
    }

    pub(super) fn commit_layer_undo(&mut self, i: usize, pending: PendingLayerDelta) {
        let entries: Vec<_> = pending
            .before
            .into_iter()
            .filter_map(|(name, before)| {
                let after = self.tabs[i].scene.session.document.layers.get(&name).cloned();
                (before != after).then_some(TableEntryDelta {
                    name,
                    before,
                    after,
                })
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        // LAYERP keeps the layers' properties from before this change; its
        // own restore doesn't add a step to go back to.
        if !self.layer_manager.restoring_layer_previous {
            let before: Vec<document::tables::Layer> = entries
                .iter()
                .filter(|entry| entry.after.is_some())
                .filter_map(|entry| entry.before.clone())
                .collect();
            if !before.is_empty() {
                let history = &mut self.tabs[i].layer_previous;
                history.push(before);
                if history.len() > LAYER_PREVIOUS_LIMIT {
                    history.remove(0);
                }
            }
        }
        // A visibility change can only remove items from this selection.
        // Refresh before returning even when we joined an outer undo step.
        if i == self.active_tab
            && self.tabs[i].scene.session.selection_set.selected.len()
                < pending.selected_before.len()
        {
            self.refresh_grips_after_layer_hide();
        }
        if pending.joined {
            return;
        }
        let selected_after = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities: Vec::new(),
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after,
            dirty_before: pending.dirty_before,
            dirty_after: self.tabs[i].dirty,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(match pending.structure_before {
                Some(before) => StructureSnapshot::Full(before),
                None => StructureSnapshot::Layers(entries),
            }),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    pub(super) fn begin_text_style_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        names: &[String],
    ) -> PendingTextStyleDelta {
        let joined = self.joins_outer_undo_scope(i);
        if !joined {
            self.finish_pending_history(i);
        }
        PendingTextStyleDelta {
            label: label.into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            before: names
                .iter()
                .map(|name| {
                    (
                        name.clone(),
                        self.tabs[i].scene.session.document.text_styles.get(name).cloned(),
                    )
                })
                .collect(),
            joined,
        }
    }

    pub(super) fn commit_text_style_undo(&mut self, i: usize, pending: PendingTextStyleDelta) {
        if pending.joined {
            return;
        }
        let entries: Vec<_> = pending
            .before
            .into_iter()
            .filter_map(|(name, before)| {
                let after = self.tabs[i].scene.session.document.text_styles.get(&name).cloned();
                (before != after).then_some(TableEntryDelta {
                    name,
                    before,
                    after,
                })
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities: Vec::new(),
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: pending.dirty_before,
            dirty_after: self.tabs[i].dirty,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(StructureSnapshot::TextStyles(entries)),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    pub(super) fn begin_dim_style_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        names: &[String],
    ) -> PendingDimStyleDelta {
        let joined = self.joins_outer_undo_scope(i);
        if !joined {
            self.finish_pending_history(i);
        }
        PendingDimStyleDelta {
            label: label.into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            before: names
                .iter()
                .map(|name| {
                    (
                        name.clone(),
                        self.tabs[i].scene.session.document.dim_styles.get(name).cloned(),
                    )
                })
                .collect(),
            joined,
        }
    }

    pub(super) fn commit_dim_style_undo(&mut self, i: usize, pending: PendingDimStyleDelta) {
        if pending.joined {
            return;
        }
        let entries: Vec<_> = pending
            .before
            .into_iter()
            .filter_map(|(name, before)| {
                let after = self.tabs[i].scene.session.document.dim_styles.get(&name).cloned();
                (before != after).then_some(TableEntryDelta {
                    name,
                    before,
                    after,
                })
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities: Vec::new(),
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: pending.dirty_before,
            dirty_after: self.tabs[i].dirty,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(StructureSnapshot::DimStyles(entries)),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    fn group_object_state(&self, i: usize) -> FxHashMap<Handle, document::objects::ObjectType> {
        use document::objects::ObjectType;
        let document = &self.tabs[i].scene.session.document;
        let dictionary = document.header.acad_group_dict_handle;
        document
            .objects
            .iter()
            .filter(|(handle, object)| {
                **handle == dictionary || matches!(object, ObjectType::Group(_))
            })
            .map(|(handle, object)| (*handle, object.clone()))
            .collect()
    }

    pub(super) fn begin_group_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
    ) -> PendingObjectDelta {
        let joined = self.joins_outer_undo_scope(i);
        if !joined {
            self.finish_pending_history(i);
            self.tabs[i].scene.begin_undo_recording();
        }
        PendingObjectDelta {
            label: label.into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            before: if joined {
                FxHashMap::default()
            } else {
                self.group_object_state(i)
            },
            joined,
        }
    }

    pub(super) fn commit_group_undo(&mut self, i: usize, pending: PendingObjectDelta) {
        if pending.joined {
            return;
        }
        let entities: Vec<_> = self.tabs[i]
            .scene
            .session.take_undo_recording()
            .map(|rec| rec.into_recorded_images().0)
            .unwrap_or_default()
            .into_iter()
            .map(|(handle, before)| {
                let after = self.tabs[i].scene.session.document.get_entity_arc(handle);
                (handle, before, after)
            })
            .collect();
        let after = self.group_object_state(i);
        let mut handles: HashSet<Handle> = pending.before.keys().copied().collect();
        handles.extend(after.keys().copied());
        let entries: Vec<_> = handles
            .into_iter()
            .filter_map(|handle| {
                let before = pending.before.get(&handle).cloned();
                let after = after.get(&handle).cloned();
                (before != after).then_some(ObjectEntryDelta {
                    handle,
                    before,
                    after,
                })
            })
            .collect();
        if entries.is_empty() && entities.is_empty() {
            return;
        }
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities,
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: pending.dirty_before,
            dirty_after: self.tabs[i].dirty,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(StructureSnapshot::Objects(entries)),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    pub(super) fn commit_style_undo(
        &mut self,
        i: usize,
        before: super::style_ops::StyleStateSnapshot,
        after: super::style_ops::StyleStateSnapshot,
        mut entities: Vec<(Handle, Option<Arc<EntityType>>, Option<Arc<EntityType>>)>,
        mut dirty_before: bool,
        merge_at: Option<usize>,
    ) {
        if self.joins_outer_undo_scope(i) {
            return;
        }
        if before == after && entities.is_empty() {
            return;
        }
        self.finish_pending_history(i);
        let mut before = before;
        // A window that is one undo step (the text style manager) folds a
        // further Apply into the step its first one made, as long as nothing
        // else was done in between.
        if merge_at == Some(self.tabs[i].history.undo_stack.len()) {
            let merges = matches!(
                self.tabs[i].history.undo_stack.last(),
                Some(HistorySnapshot::Delta(delta))
                    if matches!(delta.structure, Some(StructureSnapshot::Styles { .. }))
            );
            if merges {
                if let Some(HistorySnapshot::Delta(previous)) = self.tabs[i].history.pop_undo() {
                    let previous = *previous;
                    dirty_before = previous.dirty_before;
                    if let Some(StructureSnapshot::Styles { before: first, .. }) =
                        previous.structure
                    {
                        before = first;
                    }
                    // Each entity goes back to how the first step found it.
                    for (handle, earlier, _) in previous.entities {
                        match entities.iter_mut().find(|(h, ..)| *h == handle) {
                            Some(entry) => entry.1 = earlier,
                            None => {
                                let now = self.tabs[i].scene.session.document.get_entity_arc(handle);
                                entities.push((handle, earlier, now));
                            }
                        }
                    }
                }
            }
        }
        let (text_names, dim_names, object_handles) = after.changed_keys(&before);
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities,
            current_layout_before: self.tabs[i].scene.session.current_layout.clone(),
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            selected_after: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before,
            dirty_after: true,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(StructureSnapshot::Styles {
                before,
                after,
                text_names,
                dim_names,
                object_handles,
            }),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: "STYLE".into(),
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    /// Dimension copies clone a fresh anonymous `*D` block record, table copies
    /// a fresh `*T` picture block and their cell fields. Copies
    /// with extension dictionaries deep-clone object trees. All need a
    /// structure snapshot so undo can remove those new records.
    pub(super) fn delta_copy_safe(&self, i: usize, handles: &[Handle]) -> bool {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        !scene.handles_copied_with(handles)
            .into_iter()
            .any(|handle| match doc.get_entity(handle) {
                Some(EntityType::Dimension(_) | EntityType::Table(_)) => true,
                Some(entity) => {
                    entity.common().xdictionary_handle.is_some()
                        || matches!(entity, EntityType::Insert(insert) if
                            insert.attributes.iter().any(|attribute| attribute.common.xdictionary_handle.is_some())
                            || insert.common.reactors.iter().any(|reactor| matches!(
                                doc.objects.get(reactor), Some(document::objects::ObjectType::Associative(_))
                            )))
                }
                None => false,
            })
    }

    /// Erase records any affected Group/object dictionary entries alongside the
    /// entity before-images, so it never needs a whole-structure snapshot.
    pub(super) fn delta_erase_safe(&self, _i: usize, _handles: &[Handle]) -> bool {
        true
    }

    /// Add is delta-safe when its layer and XData application IDs already exist
    /// and it creates no block records (a new table draws into a new `*T`
    /// block).
    pub(super) fn delta_add_safe(&self, i: usize, entity: &EntityType) -> bool {
        if matches!(
            entity,
            EntityType::Block(_) | EntityType::BlockEnd(_) | EntityType::Table(_)
        ) || matches!(
            entity,
            EntityType::Extended(extended) if matches!(
                extended.data,
                document::entities::ExtendedEntityData::SectionObject(_)
            )
        ) {
            return false;
        }
        let layer = entity.common().layer.clone();
        let doc = &self.tabs[i].scene.session.document;
        let layer_exists = layer.trim().is_empty() || doc.layers.contains(&layer);
        let app_ids_exist = entity
            .common()
            .extended_data
            .records()
            .iter()
            .all(|record| {
                record.application_name.trim().is_empty()
                    || doc.app_ids.contains(&record.application_name)
            });
        layer_exists && app_ids_exist
    }

    /// Closes a delta recording that its command did not close, because the
    /// handler panicked between `begin_undo` and `commit_undo_delta`. The
    /// changes that it recorded become one undo record, which the panic
    /// guard then takes back.
    ///
    /// A recording that is empty is dropped. So is one that touched state
    /// which an entity delta cannot restore (a new layer, a block): its
    /// structure snapshot went with the stack of the failed handler.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn close_abandoned_undo_recording(&mut self, i: usize) {
        if !self.tabs[i].scene.session.open_undo_recording_is_a_plain_delta() {
            let _ = self.tabs[i].scene.session.take_undo_recording();
            return;
        }
        let pending = PendingDelta {
            label: "failed command".into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            structure_before: None,
            running: self.running_command_name(i),
        };
        self.commit_undo_delta(i, pending);
    }

    /// Close the delta transaction opened by [`OpenCADStudio::begin_undo`]:
    /// harvests the recorded before-images, pairs each with the entity's current
    /// (after) state, and pushes a symmetric [`DeltaSnapshot`] onto the undo
    /// stack. Called after the command's mutations (and after `dirty`/selection
    /// reach their final values).
    pub(super) fn commit_undo_delta(&mut self, i: usize, pending: PendingDelta) {
        let Some(rec) = self.tabs[i].scene.session.take_undo_recording() else {
            return;
        };
        self.reconcile_block_edit_membership(i);
        // The predicate should have kept the command entity-only; if a primitive
        // still poisoned the recording we've already mutated and the pre-command
        // full state is gone, so the entity delta is the best we can do (its
        // entity part stays correct; a leaked layer/group/block just won't
        // revert). Loud in debug, a warning in release — never a silent wrong.
        debug_assert!(
            !rec.is_poisoned() || pending.structure_before.is_some(),
            "delta command '{}' mutated unrecorded non-entity state",
            pending.label
        );
        if rec.is_empty() && pending.structure_before.is_none() {
            // Nothing actually changed (e.g. every target was on a locked
            // layer). Leave the undo/redo stacks untouched.
            return;
        }
        if rec.is_poisoned() && pending.structure_before.is_none() {
            eprintln!(
                "[undo] delta '{}' touched non-entity state; undo may be incomplete",
                pending.label
            );
        }
        let (
            entity_before,
            object_before,
            parametric_constraints_before,
            named_parameters_before,
            reference_designations_before,
        ) = rec.into_recorded_images();
        let entities: Vec<(Handle, Option<Arc<EntityType>>, Option<Arc<EntityType>>)> =
            entity_before
                .into_iter()
                .map(|(h, before)| {
                    let after = self.tabs[i].scene.session.document.get_entity_arc(h);
                    (h, before, after)
                })
                .collect();
        let objects: Vec<ObjectEntryDelta> = object_before
            .into_iter()
            .filter_map(|(handle, before)| {
                let after = self.tabs[i].scene.session.document.objects.get(&handle).cloned();
                (before != after).then_some(ObjectEntryDelta {
                    handle,
                    before,
                    after,
                })
            })
            .collect();
        let parametric_constraints: Vec<ParametricConstraintsEntryDelta> =
            parametric_constraints_before
                .into_iter()
                .filter_map(|(scope, before)| {
                    let after = self.tabs[i]
                        .scene
                        .parametric_constraint_set(scope)
                        .cloned()
                        .unwrap_or_else(|| {
                            crate::scene::parametric_constraints::ParametricConstraintSet::new(
                                scope,
                            )
                        });
                    // A set can change without its constraint list changing:
                    // dropping the entry of a dimension erased on its own is
                    // exactly that, and undo has to put it back.
                    (before.constraints != after.constraints
                        || before.dimensions != after.dimensions)
                        .then_some(ParametricConstraintsEntryDelta {
                            scope,
                            before,
                            after,
                        })
                })
                .collect();
        let named_parameters = named_parameters_before.and_then(|before| {
            let after = self.tabs[i].scene.named_parameters().clone();
            (before != after).then_some((before, after))
        });
        // Designations recorded by `remove_entities`'s delta path (the
        // first-touch before values) close symmetric with the set's current
        // state as the after image.
        let reference_designations: Vec<ReferenceDesignationDelta> = reference_designations_before
            .into_iter()
            .filter_map(|(handle, before)| {
                let after = self.tabs[i].scene.session.visibility.reference_only.is_marked(handle);
                (before != after).then_some(ReferenceDesignationDelta {
                    handle,
                    before,
                    after,
                })
            })
            .collect();
        let selected_after = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        let dirty_after = self.tabs[i].dirty;
        let mut structure = pending.structure_before.map(StructureSnapshot::Full);
        if let Some(before_structure) = structure.as_mut() {
            if let StructureSnapshot::Full(before_structure) = before_structure {
                let block_members = self.tabs[i]
                    .active_block_edit_session()
                    .and_then(|session| {
                        before_structure
                            .block_records
                            .get(&session.block_name)
                            .map(|record| {
                                (session.block_name.clone(), record.entity_handles.clone())
                            })
                    });
                let after_structure = self.tabs[i].scene.session.document.snapshot_structure();
                let added_handles: Vec<Handle> = entities
                    .iter()
                    .filter_map(|(handle, before, after)| {
                        (before.is_none() && after.is_some()).then_some(*handle)
                    })
                    .collect();
                Self::align_added_entity_structure(
                    before_structure,
                    &after_structure,
                    &added_handles,
                );
                if let Some((name, members)) = block_members {
                    if let Some(record) = before_structure.block_records.get_mut(&name) {
                        record.entity_handles = members;
                    }
                }
                if *before_structure == after_structure {
                    structure = None;
                }
            }
        }
        if structure.is_none() && !objects.is_empty() {
            structure = Some(StructureSnapshot::Objects(objects));
        }
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities,
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after,
            dirty_before: pending.dirty_before,
            dirty_after,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure,
            parametric_constraints,
            reference_designations,
            reference_session: None,
            graph: None,
            named_parameters,
            label: pending.label,
        };
        let running = pending.running.or_else(|| self.running_command_name(i));
        self.push_undo_entry_of(i, HistorySnapshot::Delta(Box::new(delta)), running);
    }

    fn apply_structure_state(&mut self, i: usize, structure: &mut StructureSnapshot, undo: bool) {
        let of_plugin = matches!(structure, StructureSnapshot::Plugin { .. });
        match structure {
            StructureSnapshot::Combined(parts) => {
                if undo {
                    for part in parts {
                        self.apply_structure_state(i, part, undo);
                    }
                } else {
                    for part in parts.iter_mut().rev() {
                        self.apply_structure_state(i, part, undo);
                    }
                }
            }
            StructureSnapshot::Full(stored)
            | StructureSnapshot::Plugin {
                document: stored, ..
            } => {
                let tab = &mut self.tabs[i];
                let document = &mut tab.scene.session.document;
                let next = document.next_handle().max(document.header.handle_seed);
                *stored =
                    document.swap_structure(std::mem::replace(stored, document::Document::new()));
                // The IFCCAD session keeps mappings for saved handles across
                // undo. New objects must never pick up those mappings. Nor may
                // what a plugin draws in answer to an undo take the handle of
                // an entity that redo brings back.
                if of_plugin
                    || tab
                        .ifccad_session
                        .as_ref()
                        .is_some_and(ocs_save::IfccadSession::has_native_context)
                {
                    let next = next
                        .max(document.next_handle())
                        .max(document.header.handle_seed);
                    super::block_editor::normalize_allocation(document, next);
                }
                tab.scene.invalidate_dependency_index();
                tab.scene.refresh_object_data_cache();
                tab.scene.bump_layout_epoch();
                tab.scene.bump_scale_epoch();
                tab.scene.bump_ucs_epoch();
            }
            StructureSnapshot::Layers(entries) => {
                let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
                let visibility_only = entries.iter().all(|entry| {
                    let (Some(before), Some(after)) = (&entry.before, &entry.after) else {
                        return false;
                    };
                    let mut normalized = before.clone();
                    normalized.flags.off = after.flags.off;
                    normalized.flags.frozen = after.flags.frozen;
                    &normalized == after
                });
                for entry in entries {
                    let value = if undo {
                        entry.before.clone()
                    } else {
                        entry.after.clone()
                    };
                    if let Some(layer) = value {
                        self.tabs[i].scene.session.document.layers.add_or_replace(layer);
                    } else {
                        self.tabs[i].scene.session.document.layers.remove(&entry.name);
                    }
                }
                let scene = &mut self.tabs[i].scene;
                if visibility_only {
                    scene.invalidate_layer_visibility(&names);
                } else {
                    scene.invalidate_layer_dependencies(&names);
                }
            }
            StructureSnapshot::Applications(entries) => {
                let app_ids = &mut self.tabs[i].scene.session.document.app_ids;
                for entry in entries {
                    if let Some(app) = if undo { &entry.before } else { &entry.after } {
                        app_ids.add_or_replace(app.clone());
                    } else {
                        app_ids.remove(&entry.name);
                    }
                }
            }
            StructureSnapshot::TextStyles(entries) => {
                let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
                for entry in entries {
                    let value = if undo {
                        entry.before.clone()
                    } else {
                        entry.after.clone()
                    };
                    if let Some(style) = value {
                        self.tabs[i]
                            .scene
                            .session.document
                            .text_styles
                            .add_or_replace(style);
                    } else {
                        self.tabs[i].scene.session.document.text_styles.remove(&entry.name);
                    }
                }
                for name in names {
                    self.tabs[i].scene.invalidate_text_style_dependencies(&name);
                }
            }
            StructureSnapshot::DimStyles(entries) => {
                let names: Vec<String> = entries.iter().map(|entry| entry.name.clone()).collect();
                for entry in entries {
                    let value = if undo {
                        entry.before.clone()
                    } else {
                        entry.after.clone()
                    };
                    let document = &mut self.tabs[i].scene.session.document;
                    if let Some(style) = value {
                        let was = document.dim_styles.get(&entry.name).map(|s| s.dimdli);
                        document.dim_styles.add_or_replace(style);
                        if let Some(was) = was {
                            crate::scene::creation_style::follow_style_dimdli(
                                document,
                                &entry.name,
                                was,
                            );
                        }
                    } else {
                        document.dim_styles.remove(&entry.name);
                    }
                }
                for name in names {
                    self.tabs[i].scene.invalidate_dim_style_dependencies(&name);
                }
            }
            StructureSnapshot::Objects(entries) => {
                let mut layout_touched = false;
                let mut scale_touched = false;
                let mut geo_data_touched = false;
                for entry in entries {
                    let value = if undo {
                        entry.before.clone()
                    } else {
                        entry.after.clone()
                    };
                    // Either direction can add/remove a layout: undoing
                    // an insert removes it (`before` is `None`), redoing
                    // re-inserts it — so both sides must be inspected.
                    layout_touched |=
                        matches!(entry.before, Some(document::objects::ObjectType::Layout(_)))
                            || matches!(
                                entry.after,
                                Some(document::objects::ObjectType::Layout(_))
                            );
                    scale_touched |=
                        matches!(entry.before, Some(document::objects::ObjectType::Scale(_)))
                            || matches!(entry.after, Some(document::objects::ObjectType::Scale(_)));
                    geo_data_touched |=
                        matches!(
                            entry.before,
                            Some(document::objects::ObjectType::GeoData(_))
                        ) || matches!(entry.after, Some(document::objects::ObjectType::GeoData(_)));
                    if let Some(object) = value {
                        self.tabs[i]
                            .scene
                            .session.document
                            .objects
                            .insert(entry.handle, object);
                    } else {
                        self.tabs[i].scene.session.document.objects.remove(&entry.handle);
                    }
                }
                // Object images can add or drop a DIMASSOC association without
                // moving geometry (an undone dimension erase, a redone one).
                self.tabs[i].scene.invalidate_dependency_index();
                if layout_touched {
                    self.tabs[i].scene.bump_layout_epoch();
                }
                if scale_touched {
                    self.tabs[i].scene.bump_scale_epoch();
                }
                if geo_data_touched {
                    self.tabs[i].scene.refresh_object_data_cache();
                    self.tabs[i].scene.bump_geometry();
                }
            }
            StructureSnapshot::Styles {
                before,
                after,
                text_names,
                dim_names,
                object_handles,
            } => {
                let snapshot = if undo { before } else { after };
                self.restore_style_state(i, snapshot);
                self.tabs[i]
                    .scene
                    .invalidate_text_style_dependencies_many(text_names);
                self.tabs[i]
                    .scene
                    .invalidate_dim_style_dependencies_many(dim_names);
                self.tabs[i]
                    .scene
                    .invalidate_object_style_dependencies(object_handles);
            }
        }
    }

    /// Exchange a plugin step's structure with the live one when they differ
    /// only in the plugin's own records, and return those with the object each
    /// belongs to. `None` leaves both as they were.
    fn swap_plugin_records(
        &mut self,
        i: usize,
        structure: &mut StructureSnapshot,
        entities: &record_changes::EntityImages,
        undo: bool,
    ) -> Option<Vec<(Handle, Handle)>> {
        let StructureSnapshot::Plugin {
            document: stored,
            written,
        } = structure
        else {
            return None;
        };
        let tab = &mut self.tabs[i];
        if tab
            .ifccad_session
            .as_ref()
            .is_some_and(ocs_save::IfccadSession::has_native_context)
        {
            return None;
        }
        let restored = |(_, before, after): &(_, Option<Arc<_>>, Option<Arc<_>>)| {
            if undo { before } else { after }.clone()
        };
        if !entities
            .iter()
            .filter_map(restored)
            .all(|entity| tab.scene.block_caches_hold(&entity))
        {
            return None;
        }
        let document = &mut tab.scene.session.document;
        let next = document.next_handle().max(document.header.handle_seed);
        let mut live = document.swap_structure(document::Document::new());
        let records =
            record_changes::record_changes(&mut live, stored, written, entities, |handle| {
                document.get_entity(handle).is_some()
            });
        if records.is_some() {
            std::mem::swap(&mut live, stored);
        }
        document.swap_structure(live);
        if records.is_some() {
            // What the plugin draws next must not take the handle of an entity
            // that redo brings back.
            let next = next
                .max(document.next_handle())
                .max(document.header.handle_seed);
            super::block_editor::normalize_allocation(document, next);
        }
        let with_owner = |record: Handle| (record, written[&record]);
        Some(records?.into_iter().map(with_owner).collect())
    }

    /// Apply one side of a delta entry in place: `undo` restores each entity's
    /// before-image, `!undo` (redo) its after-image. `None` on the chosen side
    /// means the entity is absent there (erase it). Reports the exact touched
    /// handles through `bump_entities` so the incremental caches patch per-handle
    /// — no full re-tessellation, no `populate_*` document walk.
    fn apply_delta_state(
        &mut self,
        i: usize,
        d: &mut DeltaSnapshot,
        undo: bool,
        touched_visibility_blocks: &mut Vec<Handle>,
        had_full: &mut bool,
    ) -> Vec<(Handle, crate::scene::ChangeKind)> {
        if let Some(graph) = &d.graph {
            self.tabs[i]
                .graph
                .restore(if undo { &graph.0 } else { &graph.1 });
        }
        // Install the chosen side of every entity image. Derived-cache, geometry
        // and UI invalidation are deferred until every requested undo/redo step
        // has been applied.
        let mut record_owners = Vec::new();
        if let Some(structure) = d.structure.as_mut() {
            if let Some(records) = self.swap_plugin_records(i, structure, &d.entities, undo) {
                for (record, owner) in records {
                    if owner.is_null() {
                        self.tabs[i].history_records.push(record);
                    } else {
                        record_owners.push(owner);
                    }
                }
            } else {
                *had_full |= structure.is_full();
                self.apply_structure_state(i, structure, undo);
            }
        }
        let mut changes = {
            let (scene, read) = self.tabs[i].scene_and_reads_record();
            scene.apply_entity_delta_reading(&d.entities, undo, &read)
        };
        let document = &self.tabs[i].scene.session.document;
        record_owners.retain(|owner| document.get_entity(*owner).is_some());
        let owners = record_owners.into_iter();
        changes.extend(owners.map(|owner| (owner, crate::scene::ChangeKind::Record)));
        if let Some((before, after)) = &d.reference_session {
            let state = if undo { before } else { after };
            self.tabs[i].xref_unloaded = state.xref_unloaded.clone();
            self.tabs[i].xref_stat_cache = state.xref_stat_cache.clone();
        }
        let scene = &mut self.tabs[i].scene;
        // Designations: restore the chosen side's value on the scene-owned set
        // (the entity images above already applied, so a restored entity is
        // present before its designation is). Each actual flip joins the
        // returned per-handle change list so the deferred cache reseed and
        // geometry bump re-stamp that entity's wires.
        for entry in &d.reference_designations {
            let value = if undo { entry.before } else { entry.after };
            if scene.session.set_reference_only_membership(entry.handle, value) {
                changes.push((entry.handle, crate::scene::ChangeKind::Modified));
            }
        }
        if !d.parametric_constraints.is_empty() {
            scene.bump_constraints_epoch();
        }
        for entry in &d.parametric_constraints {
            if let crate::scene::parametric_constraints::ParametricScope::Block(owner) = entry.scope
            {
                if !scene
                    .session.document
                    .block_records
                    .iter()
                    .any(|record| record.handle == owner)
                {
                    scene
                        .session.parametric_constraints
                        .retain(|set| set.scope != entry.scope);
                    continue;
                }
            }
            let value = if undo { &entry.before } else { &entry.after };
            *scene.parametric_constraint_set_mut(entry.scope) = value.clone();
        }
        if let Some((before, after)) = &d.visibility_states {
            for &k in before.keys().chain(after.keys()) {
                if before.get(&k) != after.get(&k) {
                    touched_visibility_blocks.push(k);
                }
            }
            scene.session.visibility.visibility_states = if undo { before } else { after }.clone();
        }
        if let Some((before, after)) = &d.named_parameters {
            scene.session.named_parameters = if undo { before } else { after }.clone();
        }
        let (sel, dirty) = if undo {
            (&d.selected_before, d.dirty_before)
        } else {
            (&d.selected_after, d.dirty_after)
        };
        let restored: HashSet<Handle> = sel
            .iter()
            .copied()
            .filter(|h| scene.session.document.get_entity(*h).is_some())
            .collect();
        scene.replace_selection(restored);
        if scene
            .highlights.hover_highlight
            .is_some_and(|handle| scene.session.document.get_entity(handle).is_none())
        {
            scene.set_hover_highlight(None);
        }
        // Entity deltas currently preserve the layout; direct assignment avoids
        // clearing layout render caches between steps and keeps future widened
        // deltas batchable.
        scene.session.current_layout = if undo {
            d.current_layout_before.clone()
        } else {
            d.current_layout_after.clone()
        };
        if let Some((before, after)) = &d.active_layer {
            self.tabs[i].active_layer = if undo { before } else { after }.clone();
        }
        if let Some((before, after)) = &d.layiso_state {
            self.tabs[i].layiso_state = if undo { before } else { after }.clone();
        }
        self.tabs[i].dirty = dirty;
        changes
    }

    fn apply_object_visibility_state(
        &mut self,
        i: usize,
        snapshot: &ObjectVisibilitySnapshot,
        undo: bool,
    ) {
        let (state, selected) = if undo {
            (&snapshot.before, &snapshot.selected_before)
        } else {
            (&snapshot.after, &snapshot.selected_after)
        };
        let scene = &mut self.tabs[i].scene;
        scene.restore_object_isolation(state);
        scene.replace_selection(
            selected
                .iter()
                .copied()
                .filter(|handle| scene.session.document.get_entity(*handle).is_some())
                .collect(),
        );
    }

    fn refresh_reference_session_history(&mut self, i: usize) {
        self.tabs[i].scene.populate_images_from_document();
        self.tabs[i].scene.reseed_underlays();
        let hidden_images: Vec<Handle> = self.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::RasterImage(image)
                    if image
                        .definition_handle
                        .is_some_and(|key| self.tabs[i].xref_unloaded.is_unloaded(key.value())) =>
                {
                    Some(entity.common().handle)
                }
                EntityType::Underlay(underlay)
                    if self.tabs[i]
                        .xref_unloaded
                        .is_unloaded(underlay.definition_handle.value()) =>
                {
                    Some(entity.common().handle)
                }
                _ => None,
            })
            .collect();
        for handle in hidden_images {
            self.tabs[i].scene.models.images.remove(&handle);
        }
        self.refresh_xref_report(i);
    }

    /// Perform the one expensive cache/UI synchronization required after a
    /// batch of history steps. Intermediate states are never rendered, so
    /// rebuilding them only multiplies latency.
    fn finish_history_apply(
        &mut self,
        i: usize,
        had_full: bool,
        layer_panel_changed: bool,
        native_graph_changed: bool,
        reference_session_changed: bool,
        changes: &[(Handle, crate::scene::ChangeKind)],
        touched_visibility_blocks: &[Handle],
    ) {
        self.tabs[i].edit_revision = self.tabs[i].edit_revision.wrapping_add(1);
        if let Some(session) = &self.tabs[i].ifccad_session {
            session.invalidate_source_generation();
        }
        // The step's entity delta is the only account of what it changed when
        // it restores a whole document snapshot; a whole-state bump leaves the
        // geometry journal unable to diff it (see `control_settle_inner`).
        let net_changes = net_entity_changes(changes);
        let records_changed = !self.tabs[i].history_records.is_empty();
        {
            let scene = &mut self.tabs[i].scene;
            if had_full {
                // One document walk per derived category and one geometry bump
                // for the final state. Unlike the old path, decoded images stay
                // cached instead of being immediately cleared.
                scene.rebuild_derived_caches();
                // A whole-document state restore cannot be described
                // incrementally, and this branch journals no per-handle
                // changes: mark the journal explicitly so every journal
                // consumer — the plugin delta publisher (API v27) included —
                // falls back to a full rebuild instead of presenting a
                // partial set as complete.
                scene.bump_history_epoch();
                // A zoom in a viewport is no step of its own, so the titles and
                // the scale bars can be back with the scale from before it.
                // The other branch refreshes them with the changes.
                scene.refresh_all_view_marks();
            } else {
                let (records, drawn): (Vec<_>, Vec<_>) = net_changes
                    .iter()
                    .copied()
                    .partition(|(_, kind)| matches!(kind, crate::scene::ChangeKind::Record));
                if !drawn.is_empty() || !touched_visibility_blocks.is_empty() {
                    for &(handle, _) in &drawn {
                        scene.reseed_derived_caches(handle);
                    }
                    scene.bump_entities_with_block_deps(
                        &drawn,
                        touched_visibility_blocks,
                        &[],
                        false,
                    );
                }
                scene.note_record_changes(records.into_iter().map(|(handle, _)| handle));
            }
            if records_changed {
                scene.note_other_record_changes();
            }
            let epoch = scene.epochs.document_epoch();
            scene.session.native_edits.note_history(epoch);
            // Geometry or visibility replay does not change the constraint
            // model. Rebuilding its graph would replace imported networks.
            if native_graph_changed {
                scene.sync_native_parametric_graph();
            }
            // A corridor whose stored sections were kept is back with what
            // they were built from, or was told of when the edit was made.
            scene.civil_follow.notices.clear();
            scene.view_marks.notices.clear();
            scene.clear_preview_wire();
        }
        if reference_session_changed {
            self.refresh_reference_session_history(i);
        }
        if had_full {
            self.control.note_history_changes(net_changes);
        }
        // UCS state is cached separately from its persisted header/viewport
        // fields. History may just have restored those fields, so adopt them
        // before drawing the icon/grid or accepting the next coordinate.
        self.tabs[i].refresh_active_ucs();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].active_grip = None;
        if layer_panel_changed {
            let doc_layers = self.tabs[i].scene.session.document.layers.clone();
            let vp_info = self.tabs[i].scene.viewport_list();
            self.tabs[i]
                .layers
                .sync_with_viewports(&doc_layers, vp_info);
            self.sync_ribbon_layers();
        }
        // Layer groups live in the drawing's objects, outside the table.
        let groups = self.layer_group_names(i);
        self.tabs[i].layers.set_groups(groups);
        self.refresh_properties();
    }

    /// The run of the command that runs on tab `i` now: UNDO takes its
    /// entries back one at a time.
    pub(super) fn open_command_run(&self, i: usize) -> Option<u64> {
        let history = &self.tabs[i].history;
        history
            .undo_group
            .or(history.command_run.filter(|_| self.tabs[i].active_cmd.is_some()))
    }

    /// [`Self::open_command_run`]. With no command running, the run has
    /// ended, also before the message boundary closes it: a command that
    /// starts with no dispatch after this UNDO or REDO does not join it.
    fn settle_command_run(&mut self, i: usize) -> Option<u64> {
        if self.tabs[i].active_cmd.is_none() {
            self.tabs[i].history.end_command_run();
        }
        let history = &self.tabs[i].history;
        history.undo_group.or(history.command_run)
    }

    /// Whether a plugin adds to a step of the host on the active tab
    /// ([`PendingHistorySnapshot::lent`]). An undo now would take that step
    /// away from under both, so it is refused, with a word on why.
    fn undo_refused(&mut self) -> bool {
        let pending = self.tabs[self.active_tab].history.pending.as_ref();
        let refused = pending.is_some_and(|pending| pending.lent.is_some());
        if refused {
            self.command_line.push_error(
                crate::t!("Undo is not available while a plugin sets up the sheets.").as_ref(),
            );
        }
        refused
    }

    pub(super) fn undo_active_tab(&mut self) {
        self.undo_steps(1);
    }

    pub(super) fn redo_active_tab(&mut self) {
        self.redo_steps(1);
    }

    pub(super) fn undo_steps(&mut self, steps: usize) {
        self.undo_steps_reported(steps, true);
    }

    /// [`Self::undo_steps`]; `report` false takes the steps back without
    /// the command-line notice. A step is all the entries of one finished
    /// command run ([`memory::HistoryStack::entries_in_steps`]).
    pub(super) fn undo_steps_reported(&mut self, steps: usize, report: bool) {
        if self.undo_refused() {
            return;
        }
        let i = self.active_tab;
        self.finish_pending_history_inner(i);
        let open_run = self.settle_command_run(i);
        let entries = self.tabs[i]
            .history
            .undo_stack
            .entries_in_steps(steps, open_run);
        self.undo_entries_reported(entries, report);
    }

    /// UNDO Begin: what follows, until UNDO End, is one undo step.
    pub(super) fn begin_undo_group(&mut self, i: usize) {
        self.finish_pending_history(i);
        self.tabs[i].history.begin_undo_group();
    }

    /// UNDO End. False when no group is open.
    pub(super) fn end_undo_group(&mut self, i: usize) -> bool {
        self.finish_pending_history(i);
        self.tabs[i].history.end_undo_group()
    }

    /// UNDO Back: takes back everything down to the last UNDO Mark, and the
    /// mark. False, and nothing undone, when there is no mark.
    pub(super) fn undo_to_mark(&mut self) -> bool {
        if self.undo_refused() {
            return true;
        }
        let i = self.active_tab;
        self.finish_pending_history_inner(i);
        let stack = &self.tabs[i].history.undo_stack;
        let Some(above) = stack
            .iter()
            .rev()
            .position(|entry| entry.label() == UNDO_MARK_LABEL)
        else {
            return false;
        };
        self.undo_entries_reported(above + 1, true);
        true
    }

    /// Takes back the top `steps` entries of the undo stack, whatever
    /// command runs they belong to (a dialog withdrawing its own live
    /// changes, a failed command's rollback).
    pub(super) fn undo_entries_reported(&mut self, steps: usize, report: bool) {
        if self.undo_refused() {
            return;
        }
        let i = self.active_tab;
        self.finish_pending_history_inner(i);
        let available = self.tabs[i].history.undo_stack.len();
        let steps = steps.min(available);
        if steps == 0 {
            self.command_line
                .push_info(crate::t!("Nothing to undo.").as_ref());
            return;
        }

        let mut last_label = String::new();
        let mut had_full = false;
        let mut layer_panel_changed = false;
        let mut native_graph_changed = false;
        let mut reference_session_changed = false;
        let mut changes = Vec::new();
        let mut touched_visibility_blocks = Vec::new();
        let mut step_view = None;
        let shown_layout = self.tabs[i].scene.session.current_layout.clone();
        for _ in 0..steps {
            let Some(mut replay) = self.tabs[i].history.take_replay(true) else {
                break;
            };
            last_label = replay.snapshot.display_label().into_owned();
            let step_label = replay.snapshot.label().to_owned();
            match &mut replay.snapshot {
                HistorySnapshot::Delta(d) => {
                    native_graph_changed |=
                        !d.parametric_constraints.is_empty() || d.named_parameters.is_some();
                    reference_session_changed |= d.reference_session.is_some();
                    // Symmetric: undo applies the before side, then the same
                    // delta rides to the redo stack (it still holds the after
                    // side) — no current-state capture needed.
                    layer_panel_changed |= d.structure.as_ref().is_some_and(|structure| {
                        matches!(structure, StructureSnapshot::Layers(_)) || structure.is_full()
                    }) || d.active_layer.is_some()
                        || d.entities.iter().any(|(_, before, after)| {
                            before
                                .as_deref()
                                .is_some_and(|entity| matches!(entity, EntityType::Viewport(_)))
                                || after
                                    .as_deref()
                                    .is_some_and(|entity| matches!(entity, EntityType::Viewport(_)))
                        });
                    changes.extend(self.apply_delta_state(
                        i,
                        d,
                        true,
                        &mut touched_visibility_blocks,
                        &mut had_full,
                    ));
                    step_view = d
                        .view
                        .clone()
                        .map(|view| (view, d.current_layout_after.clone()));
                }
                HistorySnapshot::ObjectVisibility(v) => {
                    self.apply_object_visibility_state(i, v, true);
                }
            }
            self.tabs[i].history.finish_replay(replay, true);
            self.refedit_after_history_step(i, &step_label, true);
        }
        self.finish_history_apply(
            i,
            had_full,
            layer_panel_changed,
            native_graph_changed,
            reference_session_changed,
            &changes,
            &touched_visibility_blocks,
        );
        self.show_history_layout(i, &shown_layout);
        self.restore_history_view(i, step_view);
        // Undo can restore group objects wholesale; the rollover snapshot and
        // every other group-derived cache must drop their stale epoch.
        self.tabs[i].scene.bump_groups_epoch();
        self.tabs[i].scene.bump_named_selections_epoch();
        self.refresh_review_notes(i);
        self.traverse_after_history();
        if report {
            self.command_line
                .push_output(crate::tf!("Undo: {last_label}").as_ref());
        }
    }

    /// A step that made or left a layout puts another space on screen: show it
    /// from its own view, as a layout switch does. The camera still looks at
    /// the space that was on screen, a sheet's few hundred millimetres at the
    /// origin, far from a drawing in map coordinates.
    fn show_history_layout(&mut self, i: usize, shown: &str) {
        if self.tabs[i].scene.session.current_layout == shown {
            return;
        }
        let tab = &mut self.tabs[i];
        tab.scene.session.active_viewport = None;
        // The drawing says which space is open, and its header has the limits
        // of that sheet. A step that kept the structure took both back.
        let session = &tab.scene.session;
        let told = crate::io::saved_active_layout(&session.document);
        if told.as_deref().unwrap_or("Model") != session.current_layout {
            tab.scene.load_current_layout_state();
            tab.scene.sync_active_space_to_document();
        }
        tab.scene.restore_saved_camera_view_only();
        tab.last_synced_camera_gen = tab.scene.epochs.camera_generation;
        tab.refresh_active_ucs();
        self.adopt_view_display(i);
    }

    /// The view a history step was made in, back on screen when that step
    /// is undone or redone in the same space.
    fn restore_history_view(
        &mut self,
        i: usize,
        view: Option<(Box<crate::scene::view::camera::Camera>, String)>,
    ) {
        let Some((view, layout)) = view else {
            return;
        };
        let scene = &mut self.tabs[i].scene;
        if scene.session.current_layout != layout || scene.session.active_viewport.is_some() {
            return;
        }
        {
            // Where it looked from; the current drawing's bounds stay.
            let mut camera = scene.view_state.camera.borrow_mut();
            camera.target = view.target;
            camera.rotation = view.rotation;
            camera.distance = view.distance;
            camera.fov_y = view.fov_y;
            camera.lens = view.lens;
            camera.projection = view.projection;
            camera.yaw = view.yaw;
            camera.pitch = view.pitch;
        }
        scene.epochs.camera_generation += 1;
    }

    pub(super) fn redo_steps(&mut self, steps: usize) {
        if self.undo_refused() {
            return;
        }
        let i = self.active_tab;
        self.finish_pending_history_inner(i);
        let open_run = self.settle_command_run(i);
        let steps = self.tabs[i]
            .history
            .redo_stack
            .entries_in_steps(steps, open_run);
        if steps == 0 {
            self.command_line
                .push_info(crate::t!("Nothing to redo.").as_ref());
            return;
        }
        self.redo_entries_reported(steps, true);
    }

    /// Redo the top `steps` entries of the redo stack, whatever command runs
    /// they belong to. `report` adds the command-line notice.
    fn redo_entries_reported(&mut self, steps: usize, report: bool) {
        let i = self.active_tab;
        self.finish_pending_history_inner(i);
        let available = self.tabs[i].history.redo_stack.len();
        let steps = steps.min(available);
        if steps == 0 {
            if report {
                self.command_line
                    .push_info(crate::t!("Nothing to redo.").as_ref());
            }
            return;
        }

        let mut last_label = String::new();
        let mut had_full = false;
        let mut layer_panel_changed = false;
        let mut native_graph_changed = false;
        let mut reference_session_changed = false;
        let mut changes = Vec::new();
        let mut touched_visibility_blocks = Vec::new();
        let mut step_view = None;
        let shown_layout = self.tabs[i].scene.session.current_layout.clone();
        for _ in 0..steps {
            let Some(mut replay) = self.tabs[i].history.take_replay(false) else {
                break;
            };
            last_label = replay.snapshot.display_label().into_owned();
            let step_label = replay.snapshot.label().to_owned();
            match &mut replay.snapshot {
                HistorySnapshot::Delta(d) => {
                    native_graph_changed |=
                        !d.parametric_constraints.is_empty() || d.named_parameters.is_some();
                    reference_session_changed |= d.reference_session.is_some();
                    layer_panel_changed |= d.structure.as_ref().is_some_and(|structure| {
                        matches!(structure, StructureSnapshot::Layers(_)) || structure.is_full()
                    }) || d.active_layer.is_some()
                        || d.entities.iter().any(|(_, before, after)| {
                            before
                                .as_deref()
                                .is_some_and(|entity| matches!(entity, EntityType::Viewport(_)))
                                || after
                                    .as_deref()
                                    .is_some_and(|entity| matches!(entity, EntityType::Viewport(_)))
                        });
                    changes.extend(self.apply_delta_state(
                        i,
                        d,
                        false,
                        &mut touched_visibility_blocks,
                        &mut had_full,
                    ));
                    step_view = d
                        .view
                        .clone()
                        .map(|view| (view, d.current_layout_after.clone()));
                }
                HistorySnapshot::ObjectVisibility(v) => {
                    self.apply_object_visibility_state(i, v, false);
                }
            }
            self.tabs[i].history.finish_replay(replay, false);
            self.refedit_after_history_step(i, &step_label, false);
        }
        self.finish_history_apply(
            i,
            had_full,
            layer_panel_changed,
            native_graph_changed,
            reference_session_changed,
            &changes,
            &touched_visibility_blocks,
        );
        self.show_history_layout(i, &shown_layout);
        self.restore_history_view(i, step_view);
        self.tabs[i].scene.bump_groups_epoch();
        self.refresh_review_notes(i);
        self.traverse_after_history();
        self.tabs[i].scene.bump_named_selections_epoch();
        if report {
            self.command_line
                .push_output(crate::tf!("Redo: {last_label}").as_ref());
        }
    }
}

/// Collapse a step's entity changes to one kind per handle: an add followed
/// by a remove never existed, a remove dominates a prior modify, and a
/// re-add of a removed handle reads as a modify.
pub(in crate::app) fn net_entity_changes(
    changes: &[(Handle, crate::scene::ChangeKind)],
) -> Vec<(Handle, crate::scene::ChangeKind)> {
    use crate::scene::ChangeKind::{Added, Modified, Record, Removed};
    let mut net: FxHashMap<Handle, crate::scene::ChangeKind> = FxHashMap::default();
    for &(handle, kind) in changes {
        match (net.get(&handle).copied(), kind) {
            (None, kind) => {
                net.insert(handle, kind);
            }
            (Some(Added), Removed) => {
                net.remove(&handle);
            }
            (Some(Added), _) => {}
            (Some(Removed), Added) => {
                net.insert(handle, Modified);
            }
            (Some(Modified | Record), Removed) => {
                net.insert(handle, Removed);
            }
            (Some(Record), kind) => {
                net.insert(handle, kind);
            }
            (Some(Removed), _) | (Some(Modified), _) => {}
        }
    }
    net.into_iter().collect()
}

pub(super) fn history_dropdown_labels(
    stack: &memory::HistoryStack,
    open_run: Option<u64>,
) -> Vec<String> {
    stack.step_labels(open_run)
}

/// How many layer-property changes LAYERP can go back through.
const LAYER_PREVIOUS_LIMIT: usize = 50;

#[cfg(test)]
mod command_run_tests;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod plugin_step_tests;

#[cfg(test)]
mod solid_copy_tests;

#[cfg(test)]
mod layout_view_tests;

#[cfg(test)]
mod block_history_tests {
    use super::*;
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    #[test]
    fn history_aligns_only_added_members_and_preserves_a_reorder() {
        let app = OpenCADStudio::new_for_test();
        let mut original = app.tabs[app.active_tab].scene.session.document.clone();
        let model = "*Model_Space";
        let [a, b, c, d] = [101, 102, 103, 104].map(Handle::new);
        original.block_records.get_mut(model).unwrap().entity_handles = vec![a, b];
        for (members, expected) in [
            (vec![a, b, c, d], vec![a, b, c, d]),
            (vec![a, c, b], vec![a, c, b]),
            (vec![b, a, c], vec![a, b]),
            (vec![a, b, c, a], vec![a, b]),
        ] {
            let mut before = original.clone();
            let mut after = original.clone();
            after.block_records.get_mut(model).unwrap().entity_handles = members;
            OpenCADStudio::align_added_entity_structure(&mut before, &after, &[c, d]);
            assert_eq!(before.block_records.get(model).unwrap().entity_handles, expected);
        }
    }

    #[test]
    fn block_definition_undo_redo_is_incremental() {
        let mut app = super::OpenCADStudio::new_for_test();
        let i = app.active_tab;
        let bg_line = app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(100.0, 0.0, 0.0),
                Vector3::new(110.0, 0.0, 0.0),
            )));
        app.tabs[i].scene.define_block_raw(
            "KeepDef",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(4.0, 0.0, 0.0),
            ))],
        );
        let mut ins_keep = Insert::new("KeepDef", Vector3::new(30.0, 0.0, 0.0));
        ins_keep.common.handle = Handle::NULL;
        let keep_insert = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(ins_keep)));

        app.tabs[i].scene.define_block_raw(
            "EditDef",
            Vector3::ZERO,
            vec![EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(2.0, 0.0, 0.0),
            ))],
        );
        let edit_line = app.tabs[i]
            .scene
            .session.document
            .block_records
            .get("EditDef")
            .unwrap()
            .entity_handles[0];
        let mut ins_edit = Insert::new("EditDef", Vector3::new(10.0, 0.0, 0.0));
        ins_edit.common.handle = Handle::NULL;
        let edit_insert = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(ins_edit)));

        let _ = app.tabs[i].scene.entity_wires();
        let cache_before = app.tabs[i].scene.active_block_cache_arc();
        let keep_defn_before = cache_before.defn_ptr("KeepDef").unwrap();

        app.push_undo_snapshot(i, HistoryLabel::Message("Edit block line"));
        if let Some(EntityType::Line(line)) = app.tabs[i].scene.session.document.get_entity_mut(edit_line) {
            line.end.x = 8.0;
        }
        app.tabs[i].scene.bump_entities_with_block_deps(
            &[(edit_line, crate::scene::ChangeKind::Modified)],
            &[],
            &[],
            false,
        );
        app.finish_pending_history(i);

        let _ = app.tabs[i].scene.entity_wires();
        let epoch_before_undo = app.tabs[i].scene.epochs.geometry_epoch;

        app.undo_active_tab();
        let undo_delta = app.tabs[i]
            .scene
            .replay_since(epoch_before_undo)
            .expect("undoing a block-definition edit must emit an incremental delta");
        let undo_handles: HashSet<Handle> = undo_delta.into_iter().map(|(h, _)| h).collect();
        assert!(undo_handles.contains(&edit_line));
        assert!(undo_handles.contains(&edit_insert));
        assert!(!undo_handles.contains(&bg_line));
        assert!(!undo_handles.contains(&keep_insert));
        assert!(app.tabs[i].scene.has_resident_tess_memo(bg_line));
        assert!(app.tabs[i].scene.has_resident_tess_memo(keep_insert));
        let _ = app.tabs[i].scene.entity_wires();
        let cache_after_undo = app.tabs[i].scene.active_block_cache_arc();
        assert_eq!(
            keep_defn_before,
            cache_after_undo.defn_ptr("KeepDef").unwrap()
        );

        let epoch_before_redo = app.tabs[i].scene.epochs.geometry_epoch;
        app.redo_active_tab();
        let redo_delta = app.tabs[i]
            .scene
            .replay_since(epoch_before_redo)
            .expect("redoing a block-definition edit must emit an incremental delta");
        let redo_handles: HashSet<Handle> = redo_delta.into_iter().map(|(h, _)| h).collect();
        assert!(redo_handles.contains(&edit_line));
        assert!(redo_handles.contains(&edit_insert));
        assert!(!redo_handles.contains(&bg_line));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn reference_session_only_change_is_retained_and_replayed_on_a_dirty_tab() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let key = 0x42;
        let before_time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(10);
        let after_time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(20);
        app.tabs[i].dirty = true;
        app.tabs[i].xref_stat_cache.insert(key, before_time);
        let undo_len = app.tabs[i].history.undo_stack.len();

        // This is the image-unload shape: no entity/structure/selection/dirty
        // change, only per-tab reference session state.
        app.push_undo_snapshot(i, "XREF-UNLOAD");
        app.tabs[i].xref_unloaded.add(key);
        app.finish_pending_history(i);

        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_len + 1);
        let Some(HistorySnapshot::Delta(delta)) = app.tabs[i].history.undo_stack.last() else {
            panic!("reference session change must produce a delta");
        };
        assert!(delta.reference_session.is_some());

        app.undo_active_tab();
        assert!(!app.tabs[i].xref_unloaded.is_unloaded(key));
        assert_eq!(app.tabs[i].xref_stat_cache.get(&key), Some(before_time));
        assert!(app.tabs[i].dirty);

        app.redo_active_tab();
        assert!(app.tabs[i].xref_unloaded.is_unloaded(key));
        assert_eq!(app.tabs[i].xref_stat_cache.get(&key), Some(before_time));
        assert!(app.tabs[i].dirty);

        app.push_undo_snapshot(i, "XREF-RELOAD");
        app.tabs[i].xref_unloaded.remove(&key);
        app.tabs[i].xref_stat_cache.insert(key, after_time);
        app.finish_pending_history(i);
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_len + 2);

        app.undo_active_tab();
        assert!(app.tabs[i].xref_unloaded.is_unloaded(key));
        assert_eq!(app.tabs[i].xref_stat_cache.get(&key), Some(before_time));
        assert!(app.tabs[i].dirty);

        app.redo_active_tab();
        assert!(!app.tabs[i].xref_unloaded.is_unloaded(key));
        assert_eq!(app.tabs[i].xref_stat_cache.get(&key), Some(after_time));
        assert!(app.tabs[i].dirty);
    }
}
