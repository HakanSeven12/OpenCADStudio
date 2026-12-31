use super::tab_document::{
    DeltaSnapshot, HistorySnapshot, HistoryState, ParametricConstraintsEntryDelta,
    StructureSnapshot,
};
use super::{Message, ModalKind, OpenCADStudio};
use document::{Document, EntityType};
use iced::Task;
use rustc_hash::{FxHashMap, FxHashSet};

/// A single save checkpoint. Entity payloads remain shared through the
/// document's Arc storage; only modified entities detach during editing.
pub(super) struct BlockEditCheckpoint {
    document: Document,
    structure: Document,
    constraints: Vec<crate::scene::parametric_constraints::ParametricConstraintSet>,
    parameters: crate::scene::named_parameters::ParameterTable,
    dirty: bool,
    active_layer: String,
    hatches: FxHashMap<document::Handle, crate::scene::HatchModel>,
    images: FxHashMap<document::Handle, crate::scene::ImageModel>,
    meshes: FxHashMap<document::Handle, crate::scene::MeshLodSet>,
    block_meshes: FxHashMap<document::Handle, crate::scene::MeshLodSet>,
    solid_models: FxHashMap<document::Handle, ocs_solid::model::Brep>,
}

pub(super) struct BlockEditHistory {
    pub main: HistoryState,
    pub id: u64,
    checkpoint: BlockEditCheckpoint,
    return_isolation: crate::scene::ObjectIsolationState,
    /// The parent block's session history while a nested block is edited,
    /// put back when the nested editor closes.
    outer: Option<Box<BlockEditHistory>>,
}

#[derive(Clone, Debug)]
pub(super) enum BlockEditContinuation {
    Close,
    Switch(String),
    Create(String),
    Layout(String),
    Tab(u64),
    Quit,
}

fn same_constraints(
    before: &crate::scene::parametric_constraints::ParametricConstraintSet,
    after: &crate::scene::parametric_constraints::ParametricConstraintSet,
) -> bool {
    before.constraints == after.constraints
        && before.local_parameters == after.local_parameters
        && before.retained_standard_groups == after.retained_standard_groups
        && before.dimensions == after.dimensions
}

/// Number of block references in the drawing that resolve to `definition`,
/// including references whose anonymous representation record points at it.
/// References nested inside another definition are not drawing instances and
/// are left out.
pub(super) fn block_reference_count(
    scene: &crate::scene::Scene,
    definition: document::Handle,
) -> usize {
    let document = &scene.session.document;
    // Model- and paper-space records also list their contents; only records
    // without a layout are definitions whose children are not drawn directly.
    let inside_definition: FxHashSet<document::Handle> = document
        .block_records
        .iter()
        .filter(|record| record.layout.is_null())
        .flat_map(|record| record.entity_handles.iter().copied())
        .collect();
    document
        .entities()
        .filter(|entity| matches!(entity, EntityType::Insert(_)))
        .filter(|entity| !inside_definition.contains(&entity.common().handle))
        .filter(|entity| {
            document.dynamic_definition_for_insert(entity.common().handle) == Some(definition)
        })
        .count()
}

pub(super) fn normalize_allocation(document: &mut Document, next: u64) {
    if document.next_handle() < next {
        document.header.handle_seed = next - 1;
        document.allocate_handle();
    }
    document.header.handle_seed = next;
}

/// Point the constraints of a definition at the entities of its copy.
fn remap_copied_constraints(
    set: &mut crate::scene::parametric_constraints::ParametricConstraintSet,
    handles: &rustc_hash::FxHashMap<document::Handle, document::Handle>,
) -> Result<(), &'static str> {
    for group in &mut set.retained_standard_groups {
        let Some(new) = handles.get(group) else {
            return Err("A retained block constraint group is missing.");
        };
        *group = *new;
    }
    if let crate::scene::parametric_constraints::ParametricScope::Block(old) = &mut set.scope {
        if let Some(new) = handles.get(old) {
            *old = *new;
        }
    }
    for constraint in &mut set.constraints {
        if let Some(origin) = &mut constraint.native_origin {
            let Some(new) = handles.get(&origin.group) else {
                return Err("A retained block constraint group is missing.");
            };
            origin.group = *new;
        }
        for reference in constraint.refs.iter_mut().chain(constraint.rigid_points.iter_mut().map(|(r, _)| r)) {
            let Some(new) = handles.get(&reference.entity) else {
                return Err("A block constraint refers to geometry outside the definition.");
            };
            reference.entity = *new;
        }
    }
    for handle in set.dimensions.values_mut() {
        let Some(new) = handles.get(handle) else {
            return Err("A block constraint dimension is missing.");
        };
        *handle = *new;
    }
    set.dof = None;
    set.conflicts.clear();
    Ok(())
}

impl OpenCADStudio {
    pub(super) fn reconcile_block_edit_membership(&mut self, i: usize) {
        let Some(session) = self.tabs[i].active_block_edit_session() else {
            return;
        };
        let name = session.block_name.clone();
        let document = &mut self.tabs[i].scene.session.document;
        let Some(record) = document.block_records.get(&name) else {
            return;
        };
        let members: Vec<_> = record
            .entity_handles
            .iter()
            .copied()
            .filter(|handle| document.get_entity(*handle).is_some())
            .collect();
        if members != record.entity_handles {
            if let Some(record) = document.block_records.get_mut(&name) {
                record.entity_handles = members;
            }
        }
    }

    fn block_edit_checkpoint(&mut self, i: usize) -> BlockEditCheckpoint {
        let tab = &mut self.tabs[i];
        let structure = tab.scene.session.document.snapshot_structure();
        BlockEditCheckpoint {
            document: tab.scene.session.document.clone(),
            structure,
            constraints: tab.scene.session.parametric_constraints.clone(),
            parameters: tab.scene.session.named_parameters.clone(),
            dirty: tab.dirty,
            active_layer: tab.active_layer.clone(),
            hatches: tab.scene.models.hatches.clone(),
            images: tab.scene.models.images.clone(),
            meshes: tab.scene.models.meshes.clone(),
            block_meshes: tab.scene.models.block_meshes.clone(),
            solid_models: tab.scene.models.solid_models.clone(),
        }
    }

    pub(super) fn begin_block_edit_history(&mut self, i: usize) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
        self.finish_pending_history(i);
        let checkpoint = self.block_edit_checkpoint(i);
        let main = std::mem::take(&mut self.tabs[i].history);
        let return_isolation = self.tabs[i].scene.session.visibility.object_isolation.clone();
        let outer = self.tabs[i].block_edit_history.take();
        self.tabs[i].block_edit_history = Some(Box::new(BlockEditHistory {
            main,
            id: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
            checkpoint,
            return_isolation,
            outer,
        }));
    }

    fn block_edit_delta(&mut self, i: usize, for_save: bool) -> Option<DeltaSnapshot> {
        self.reconcile_block_edit_membership(i);
        self.finish_pending_history(i);
        let current_structure = self.tabs[i].scene.session.document.snapshot_structure();
        let tab = &self.tabs[i];
        let history = tab.block_edit_history.as_ref()?;
        let checkpoint = &history.checkpoint;
        let session = tab.active_block_edit_session()?;
        let (before_doc, before_structure_base) = if for_save {
            if let Some(ref pre_doc) = session.unpersisted_pre_document {
                let mut pre_clone = pre_doc.clone();
                let pre_struct = pre_clone.snapshot_structure();
                (pre_doc, pre_struct)
            } else {
                (&checkpoint.document, checkpoint.structure.clone())
            }
        } else {
            (&checkpoint.document, checkpoint.structure.clone())
        };
        let candidate_handles =
            edited_handles(before_doc, &tab.scene.session.document, session, for_save);

        let mut entities: Vec<_> = candidate_handles
            .into_iter()
            .filter_map(|h| {
                let a = before_doc.get_entity_arc(h);
                let b = tab.scene.session.document.get_entity_arc(h);
                match (&a, &b) {
                    (Some(a_arc), Some(b_arc)) if std::sync::Arc::ptr_eq(a_arc, b_arc) => None,
                    (Some(a_arc), Some(b_arc)) if a_arc == b_arc => None,
                    (None, None) => None,
                    _ => Some((h, a, b)),
                }
            })
            .collect();
        entities.sort_by_key(|(handle, _, _)| handle.value());
        let mut before_structure = before_structure_base;
        let mut after_structure = current_structure;
        // The editor temporarily uses Model rendering. Drawing history must
        // retain the layout to which the editor returns.
        let model = session.return_layout == "Model";
        before_structure.header.show_model_space = model;
        after_structure.header.show_model_space = model;
        if !model {
            crate::io::set_saved_active_layout(&mut before_structure, &session.return_layout);
            crate::io::set_saved_active_layout(&mut after_structure, &session.return_layout);
        }
        let next = before_structure
            .next_handle()
            .max(after_structure.next_handle())
            .max(before_structure.header.handle_seed)
            .max(after_structure.header.handle_seed);
        // Reserving handles is not a content edit. Undoing every edit should
        // return a session to clean without reusing allocated handles.
        normalize_allocation(&mut before_structure, next);
        normalize_allocation(&mut after_structure, next);
        let structure = (before_structure != after_structure)
            .then_some(StructureSnapshot::Full(before_structure));
        let mut scopes: Vec<_> = checkpoint.constraints.iter().map(|c| c.scope).collect();
        for set in &tab.scene.session.parametric_constraints {
            if !scopes.contains(&set.scope) {
                scopes.push(set.scope);
            }
        }
        let parametric_constraints: Vec<_> = scopes
            .into_iter()
            .filter_map(|scope| {
                let empty =
                    || crate::scene::parametric_constraints::ParametricConstraintSet::new(scope);
                let a = checkpoint
                    .constraints
                    .iter()
                    .find(|c| c.scope == scope)
                    .cloned()
                    .unwrap_or_else(empty);
                let b = tab
                    .scene
                    .session.parametric_constraints
                    .iter()
                    .find(|c| c.scope == scope)
                    .cloned()
                    .unwrap_or_else(empty);
                (!same_constraints(&a, &b)).then_some(ParametricConstraintsEntryDelta {
                    scope,
                    before: a,
                    after: b,
                })
            })
            .collect();
        let named_parameters = (checkpoint.parameters != tab.scene.session.named_parameters).then(|| {
            (
                checkpoint.parameters.clone(),
                tab.scene.session.named_parameters.clone(),
            )
        });
        let active_layer = (checkpoint.active_layer != tab.active_layer)
            .then(|| (checkpoint.active_layer.clone(), tab.active_layer.clone()));
        if entities.is_empty()
            && structure.is_none()
            && parametric_constraints.is_empty()
            && named_parameters.is_none()
            && active_layer.is_none()
        {
            return None;
        }
        Some(DeltaSnapshot {
            visibility_states: None,
            entities,
            current_layout_before: session.return_layout.clone(),
            current_layout_after: session.return_layout.clone(),
            selected_before: Vec::new(),
            selected_after: Vec::new(),
            dirty_before: checkpoint.dirty,
            dirty_after: true,
            view: None,
            active_layer,
            layiso_state: None,
            structure,
            parametric_constraints,
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters,
            label: super::tab_document::HistoryLabel::formatted(
                format!("Edit block {}", session.block_name),
                "edit-block",
                session.block_name.to_owned().into(),
            ),
        })
    }

    pub(super) fn block_edit_dirty(&mut self, i: usize) -> bool {
        let tab = &self.tabs[i];
        let Some(history) = tab.block_edit_history.as_ref() else {
            return false;
        };
        let Some(session) = tab.active_block_edit_session() else {
            return false;
        };
        if tab.history.undo_stack.is_empty()
            && tab.history.pending.is_none()
            && session.unpersisted_pre_document.is_none()
            && history.checkpoint.active_layer == tab.active_layer
            && history.checkpoint.dirty == tab.dirty
            && history.checkpoint.parameters == tab.scene.session.named_parameters
        {
            return false;
        }
        self.block_edit_delta(i, false).is_some()
    }

    pub(super) fn validate_block_save_as_name(
        &self,
        i: usize,
        raw: &str,
    ) -> Result<String, String> {
        let name =
            crate::scene::block_service::validate_block_name(raw).map_err(|e| e.to_string())?;
        if self.tabs[i]
            .scene
            .session.document
            .block_records
            .get(&name)
            .is_some()
        {
            return Err(
                crate::scene::block_service::BlockServiceError::NameExists(name).to_string(),
            );
        }
        Ok(name)
    }

    pub(super) fn open_bedit_dialog(&mut self, i: usize) {
        if self.prefs.block_editor.locked {
            self.command_line
                .push_error(crate::t!("The Block Editor is locked by BLOCKEDITLOCK.").as_ref());
            return;
        }
        if self.tabs[i].refedit_session.is_some() {
            self.command_line.push_error(
                crate::t!("BEDIT: finish the active REFEDIT (REFCLOSE) first.").as_ref(),
            );
            return;
        }

        let existing_names =
            crate::scene::block_service::bedit_candidate_block_names(&self.tabs[i].scene.session.document);

        let initial_name = if let Some(session) = self.tabs[i].active_block_edit_session() {
            session.block_name.clone()
        } else if let Some(first) = existing_names.first() {
            first.clone()
        } else {
            String::new()
        };

        let preview = if !initial_name.is_empty() {
            self.tabs[i].scene.block_preview_wires(&initial_name)
        } else {
            Vec::new()
        };

        let description = if !initial_name.is_empty() {
            self.tabs[i]
                .scene
                .session.document
                .block_records
                .get(&initial_name)
                .map(|b| b.description.clone())
                .unwrap_or_default()
        } else {
            String::new()
        };

        let error = if initial_name.is_empty() {
            None
        } else {
            crate::scene::block_service::validate_block_name(&initial_name)
                .err()
                .map(|e| e.to_string())
        };

        self.block_dialogs.block_edit_picker = Some(crate::ui::window::block_edit_picker::State {
            document_id: self.tabs[i].id,
            name: initial_name,
            existing_names,
            preview,
            description,
            error,
            list_keys: Default::default(),
        });
        self.active_modal = Some(ModalKind::BlockEditPicker);
        self.reset_modal_geometry();
    }

    pub(super) fn apply_bedit_dialog(&mut self) -> Task<Message> {
        let Some(state) = self.block_dialogs.block_edit_picker.as_mut() else {
            return Task::none();
        };
        let id = state.document_id;
        let name = state.name.trim().to_string();
        let refused = state.error.is_some();
        if name.is_empty() || refused {
            if name.is_empty() {
                // `OK` is reachable with an empty field, and silence is not an
                // answer: say what the field is short of.
                state.error =
                    Some(crate::t!("The name must be at least one character long.").into_owned());
            }
            return Task::none();
        }
        let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Task::none();
        };
        self.active_tab = i;
        self.block_dialogs.block_edit_picker = None;
        self.active_modal = None;
        self.reset_modal_geometry();

        if let Some(record) = self.tabs[i].scene.session.document.block_records.get(&name) {
            let real_name = record.name.clone();
            self.dispatch_command(&format!("BEDIT_OPEN:{real_name}"))
        } else {
            self.dispatch_command(&format!("BEDIT_NEW:{name}"))
        }
    }

    pub(super) fn open_block_save_as_dialog(&mut self, i: usize) {
        let Some(session) = self.tabs[i].active_block_edit_session() else {
            self.command_line
                .push_error(crate::t!("No block editor is open.").as_ref());
            return;
        };
        let source = session.br_handle;
        let name = session.block_name.clone();
        let mut existing_names = self.tabs[i].scene.custom_block_names();
        existing_names.sort_by_key(|name| name.to_ascii_lowercase());
        self.block_dialogs.block_save_as = Some(crate::ui::window::block_save_as::State {
            document_id: self.tabs[i].id,
            source,
            name: String::new(),
            existing_names,
            preview: self.tabs[i].scene.block_preview_wires(&name),
            error: self.validate_block_save_as_name(i, "").err(),
        });
        self.active_modal = Some(ModalKind::BlockSaveAs);
        self.reset_modal_geometry();
    }

    pub(super) fn apply_block_save_as_dialog(&mut self) -> Task<Message> {
        let Some(state) = self.block_dialogs.block_save_as.as_ref() else {
            return Task::none();
        };
        let id = state.document_id;
        let source = state.source;
        let name = state.name.clone();
        let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Task::none();
        };
        if self.tabs[i]
            .active_block_edit_session()
            .is_none_or(|session| session.br_handle != source)
        {
            if let Some(state) = self.block_dialogs.block_save_as.as_mut() {
                state.error = Some(
                    crate::t!("The block editor has changed; reopen Save Block As.").into_owned(),
                );
            }
            return Task::none();
        }
        self.active_tab = i;
        if self.save_block_edit_as(i, &name) {
            self.block_dialogs.block_save_as = None;
            self.active_modal = None;
            self.reset_modal_geometry();
        } else if let Some(state) = self.block_dialogs.block_save_as.as_mut() {
            state.error = self.command_line.last_error.clone();
        }
        Task::none()
    }

    pub(super) fn save_block_edit_as(&mut self, i: usize, raw: &str) -> bool {
        let Some(session) = self.tabs[i].active_block_edit_session() else {
            self.command_line
                .push_error(crate::t!("No block editor is open.").as_ref());
            return false;
        };
        let source_name = session.block_name.clone();
        let source_handle = session.br_handle;
        let fresh = !self.block_palette_stale();
        let name = match self.validate_block_save_as_name(i, raw) {
            Ok(name) => name,
            Err(error) => {
                self.command_line.push_error(&error);
                return false;
            }
        };
        self.finish_pending_history(i);
        self.reconcile_block_edit_membership(i);
        let Some(history) = self.tabs[i].block_edit_history.as_ref() else {
            return false;
        };
        let copied = match super::block_save_as::copy_definition(
            &self.tabs[i].scene.session.document,
            history.checkpoint.document.clone(),
            &source_name,
            &name,
        ) {
            Ok(copied) => copied,
            Err(error) => {
                self.command_line.push_error(&error);
                return false;
            }
        };
        let mut constraints = history.checkpoint.constraints.clone();
        for mut set in self.tabs[i].scene.session.parametric_constraints.iter().filter(|set| {
            matches!(set.scope, crate::scene::parametric_constraints::ParametricScope::Block(handle) if copied.handles.contains_key(&handle))
        }).cloned() {
            if let Err(error) = remap_copied_constraints(&mut set, &copied.handles) {
                self.command_line.push_error(crate::t!(error).as_ref());
                return false;
            }
            constraints.push(set);
        }
        for entity in copied.document.entities_in_block(&name) {
            if let EntityType::Insert(insert) = entity {
                if crate::scene::block_service::would_create_cycle(
                    &copied.document,
                    &name,
                    &insert.block_name,
                ) {
                    self.command_line.push_error(
                        &crate::scene::block_service::circular_dependency_error(
                            &name,
                            &insert.block_name,
                        ),
                    );
                    return false;
                }
            }
        }
        let parameters = self.tabs[i].scene.session.named_parameters.clone();
        let active_layer = self.tabs[i].active_layer.clone();
        let before = std::mem::replace(&mut self.tabs[i].scene.session.document, copied.document);
        let touched = crate::app::update::blocks_palette::changed_block_names(
            &before,
            &self.tabs[i].scene.session.document,
        );
        drop(before);
        self.tabs[i].scene.session.parametric_constraints = constraints;
        self.tabs[i].scene.session.named_parameters = parameters;
        self.tabs[i].active_layer = active_layer;
        // A new definition always changes the document.
        let Some(mut delta) = self.block_edit_delta(i, true) else {
            return false;
        };
        delta.label = super::tab_document::HistoryLabel::formatted(
            format!("Save block as {name}"),
            "save-block",
            name.to_owned().into(),
        );
        let save_changes: Vec<(document::Handle, crate::scene::ChangeKind)> = delta
            .entities
            .iter()
            .map(|(handle, before, after)| {
                let kind = match (before, after) {
                    (None, Some(_)) => crate::scene::ChangeKind::Added,
                    (Some(_), None) => crate::scene::ChangeKind::Removed,
                    _ => crate::scene::ChangeKind::Modified,
                };
                (*handle, kind)
            })
            .collect();
        let Some(mut history) = self.tabs[i].block_edit_history.take() else {
            return false;
        };
        std::mem::swap(&mut self.tabs[i].history, &mut history.main);
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
        std::mem::swap(&mut self.tabs[i].history, &mut history.main);
        self.tabs[i].history = HistoryState::default();
        self.tabs[i].dirty = true;
        if let Some(session) = self.tabs[i].active_block_edit_session_mut() {
            debug_assert_eq!(session.br_handle, source_handle);
            session.br_handle = copied.record;
            session.block_name = name.clone();
            session.unpersisted_pre_document = None;
        }
        self.tabs[i].scene.block_edit.block_edit_block = Some(copied.record);
        self.reset_block_constraint_display(i);
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].active_grip = None;
        self.grip_edit.grip_hover = None;
        self.grip_edit.grip_popup = None;
        self.block_dialogs.visibility_popup = None;
        self.table_edit_ui.table_popup = None;
        for &(handle, _) in &save_changes {
            self.tabs[i].scene.reseed_derived_caches(handle);
        }
        history.checkpoint = self.block_edit_checkpoint(i);
        self.tabs[i].block_edit_history = Some(history);
        self.tabs[i].scene.bump_entities_restyled_with_block_deps(
            &save_changes,
            &[source_handle, copied.record],
            &touched,
        );
        self.tabs[i].refresh_active_ucs();
        self.note_block_changes(fresh, &touched);
        self.refresh_block_palette();
        self.refresh_properties();
        self.sync_ribbon_layers();
        self.command_line
            .push_output(crate::tf!("Block {} saved.", name).as_ref());
        true
    }

    /// Save-time representation edits belong to the preceding editor command,
    /// so local Undo cannot leave untracked members or reuse their handles.
    fn coalesce_saved_representations(
        &mut self,
        i: usize,
        mut before: Document,
        changes: &[(document::Handle, crate::scene::ChangeKind)],
    ) {
        let tab = &mut self.tabs[i];
        let mut doc_snapshot = tab.scene.session.document.snapshot_structure();
        let before_snapshot = before.snapshot_structure();
        let structure_changed = before_snapshot != doc_snapshot;
        let _ = &mut doc_snapshot;
        if changes.is_empty() && !structure_changed {
            return;
        }
        let doc = &tab.scene.session.document;
        let mut entity_diffs = Vec::new();
        for &(handle, _) in changes {
            let a = before.get_entity_arc(handle);
            let b = doc.get_entity_arc(handle);
            let same = match (&a, &b) {
                (Some(a_arc), Some(b_arc)) => {
                    std::sync::Arc::ptr_eq(a_arc, b_arc) || a_arc == b_arc
                }
                (None, None) => true,
                _ => false,
            };
            if !same {
                entity_diffs.push((handle, a, b));
            }
        }
        if entity_diffs.is_empty() && !structure_changed {
            return;
        }
        let Some(mut entry) = tab.history.last_undo_mut() else {
            return;
        };
        let HistorySnapshot::Delta(delta) = &mut *entry else {
            return;
        };
        for (handle, a, b) in entity_diffs {
            if let Some((_, _, after)) = delta.entities.iter_mut().find(|(h, _, _)| *h == handle) {
                *after = b;
            } else {
                delta.entities.push((handle, a, b));
            }
        }
        if structure_changed
            && !delta
                .structure
                .as_ref()
                .is_some_and(StructureSnapshot::is_full)
        {
            let broad = StructureSnapshot::Full(before_snapshot);
            delta.structure = Some(match delta.structure.take() {
                Some(specialized) => StructureSnapshot::Combined(vec![broad, specialized]),
                None => broad,
            });
        }
        delta.dirty_after = true;
    }

    pub(super) fn save_block_edit(&mut self, i: usize) -> bool {
        let Some(session) = self.tabs[i].active_block_edit_session() else {
            self.command_line
                .push_error(crate::t!("No block editor is open.").as_ref());
            return false;
        };
        let name = session.block_name.clone();
        // The palette keeps the other blocks' previews when it was up to
        // date before the save.
        let fresh = !self.block_palette_stale();
        let mut touched = vec![name.clone()];
        if let Err(error) = crate::scene::block_service::validate_block_name(&name) {
            // Existing anonymous definitions are editable; name validation
            // applies to named definitions rather than generated variants.
            if !name.starts_with('*') {
                self.command_line.push_error(&error.to_string());
                return false;
            }
        }
        let nested: Vec<_> = self.tabs[i]
            .scene
            .session.document
            .entities_in_block(&name)
            .filter_map(|entity| match entity {
                EntityType::Insert(ins) => Some(ins.block_name.clone()),
                _ => None,
            })
            .collect();
        for child in nested {
            if crate::scene::block_service::would_create_cycle(
                &self.tabs[i].scene.session.document,
                &name,
                &child,
            ) {
                self.command_line.push_error(
                    &crate::scene::block_service::circular_dependency_error(&name, &child),
                );
                return false;
            }
        }
        // A dynamic block leaves the editor showing its first visibility
        // state, with erased objects dropped from its states.
        let definition = session.br_handle;
        let mut save_changes = Vec::new();
        if self.block_edit_delta(i, true).is_some() {
            self.reconcile_block_edit_membership(i);
            self.finish_pending_history(i);
            let before_sync = self.tabs[i].scene.session.document.clone();
            let mut staged = before_sync.clone();
            crate::scene::block_visibility::finish_editing(&mut staged, definition);
            crate::scene::block_actions::prune_erased_targets(&mut staged, definition);
            let Some(history) = self.tabs[i].block_edit_history.as_ref() else {
                return false;
            };
            match crate::scene::block_actions::instance::refresh_after_edit(
                &staged,
                &history.checkpoint.document,
                definition,
            ) {
                Ok(document) => {
                    let (action_changes, action_blocks) =
                        self.apply_action_document_diff(i, document);
                    self.coalesce_saved_representations(i, before_sync, &action_changes);
                    save_changes.extend(action_changes);
                    // A dynamic block's references are drawn again too.
                    touched.extend(action_blocks);
                }
                Err(error) => {
                    self.command_line.push_error(crate::t!(error).as_ref());
                    return false;
                }
            }
            self.tabs[i].scene.session.visibility.visibility_states.remove(&definition);
        }
        // The saved definition advertises attributes because its body holds
        // them, so an attribute authored here marks the record and erasing the
        // last one takes the mark off again.
        crate::scene::Scene::sync_attribute_flag(&mut self.tabs[i].scene.session.document, &name);
        // The saved definition's terminator belongs after its body. The undo
        // entry below is taken afterwards, so it carries the swap.
        if let Err(error) = self.tabs[i].scene.reterminate_block_definition(&name) {
            self.command_line.push_error(&error);
            return false;
        }
        if let Some(delta) = self.block_edit_delta(i, true) {
            let Some(mut history) = self.tabs[i].block_edit_history.take() else {
                return false;
            };
            std::mem::swap(&mut self.tabs[i].history, &mut history.main);
            self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
            std::mem::swap(&mut self.tabs[i].history, &mut history.main);
            self.tabs[i].dirty = true;
            for &(handle, _) in &save_changes {
                self.tabs[i].scene.reseed_derived_caches(handle);
            }
            history.checkpoint = self.block_edit_checkpoint(i);
            self.tabs[i].block_edit_history = Some(history);
            self.tabs[i].scene.bump_entities_with_block_deps(
                &save_changes,
                &[definition],
                &touched,
                false,
            );
            self.note_block_changes(fresh, &touched);
        }
        if let Some(session) = self.tabs[i].active_block_edit_session_mut() {
            session.unpersisted_pre_document = None;
        }
        self.command_line
            .push_output(crate::tf!("Block {} saved.", name).as_ref());
        true
    }

    pub(super) fn close_block_edit(&mut self, i: usize, discard: bool) {
        self.finish_pending_history(i);
        let Some(session) = self.tabs[i].block_edits.pop() else {
            return;
        };
        if let Some(history) = self.tabs[i].block_edit_history.take() {
            if discard {
                if let Some(pre_doc) = session.unpersisted_pre_document {
                    self.tabs[i].scene.session.document = pre_doc;
                } else {
                    self.tabs[i].scene.session.document = history.checkpoint.document;
                }
                self.tabs[i].scene.session.parametric_constraints = history.checkpoint.constraints;
                self.tabs[i].scene.session.named_parameters = history.checkpoint.parameters;
                self.tabs[i].active_layer = history.checkpoint.active_layer;
                self.tabs[i].dirty = history.checkpoint.dirty;
                self.tabs[i].scene.models.hatches = history.checkpoint.hatches;
                self.tabs[i].scene.models.images = history.checkpoint.images;
                self.tabs[i].scene.models.meshes = history.checkpoint.meshes;
                self.tabs[i].scene.models.block_meshes = history.checkpoint.block_meshes;
                self.tabs[i].scene.models.solid_models = history.checkpoint.solid_models;
            }
            self.tabs[i].history = history.main;
            self.tabs[i].scene.session.visibility.object_isolation = history.return_isolation;
            self.tabs[i].block_edit_history = history.outer;
        }
        self.tabs[i].active_block_edit = None;
        // An open Parameters Manager cell belongs to the session that ended.
        self.tabs[i].parameters_panel = Default::default();
        // A nested block returns to its parent's editor, the outermost one
        // to the space it was opened from.
        self.restore_after_block_edit_close(
            i,
            session.return_block.as_deref(),
            &session.return_layout,
            &session.return_camera,
            !discard,
        );
        self.cancel_attr_editor();
        self.discard_block_tests(self.tabs[i].id);
    }

    pub(super) fn request_block_edit_close(
        &mut self,
        i: usize,
        continuation: BlockEditContinuation,
    ) -> Task<Message> {
        let id = self.tabs[i].id;
        if let Some(definition) = self.tabs[i]
            .active_block_edit_session()
            .map(|session| session.br_handle)
        {
            if self.block_edit_dirty(i) {
                let references = block_reference_count(&self.tabs[i].scene, definition);
                self.active_tab = i;
                self.pending.pending_block_close = Some((self.tabs[i].id, continuation, references));
                self.active_modal = Some(ModalKind::BlockEditChanges);
                return Task::none();
            }
            self.close_block_edit(i, true);
        }
        let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Task::none();
        };
        self.continue_after_block_edit(continuation, i)
    }

    fn continue_after_block_edit(
        &mut self,
        continuation: BlockEditContinuation,
        i: usize,
    ) -> Task<Message> {
        match continuation {
            BlockEditContinuation::Close => Task::none(),
            BlockEditContinuation::Switch(name) => {
                self.active_tab = i;
                self.dispatch_command(&format!("BEDIT_OPEN:{name}"))
            }
            BlockEditContinuation::Create(name) => {
                self.active_tab = i;
                self.dispatch_command(&format!("BEDIT_NEW:{name}"))
            }
            BlockEditContinuation::Layout(name) => {
                self.active_tab = i;
                self.on_layout_switch(name)
            }
            BlockEditContinuation::Tab(id) => self
                .tabs
                .iter()
                .position(|tab| tab.id == id)
                .map(|index| {
                    let close = self.on_tab_close(index);
                    if self.pending.pending_close.is_none() && self.pending.pending_block_close.is_none() {
                        Task::batch([close, self.continue_tab_close_queue()])
                    } else {
                        close
                    }
                })
                .unwrap_or_else(Task::none),
            BlockEditContinuation::Quit => self.request_quit_with_block_edits(),
        }
    }

    pub(super) fn resolve_block_edit_close(&mut self, save: bool) -> Task<Message> {
        let Some((id, continuation, _references)) = self.pending.pending_block_close.clone() else {
            return Task::none();
        };
        let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
            self.cancel_block_edit_close();
            return Task::none();
        };
        if save && !self.save_block_edit(i) {
            return Task::none();
        }
        self.pending.pending_block_close = None;
        self.active_modal = None;
        self.close_block_edit(i, !save);
        let Some(i) = self.tabs.iter().position(|tab| tab.id == id) else {
            return Task::none();
        };
        self.continue_after_block_edit(continuation, i)
    }

    pub(super) fn cancel_block_edit_close(&mut self) {
        self.pending.pending_block_close = None;
        self.pending.pending_tab_closes.clear();
        if self.focus_dialog(ModalKind::BlockEditChanges) {
            self.active_modal = None;
        }
    }

    /// The next drawing a quit asks about: an edited tab that is not a block
    /// test (a test closes without asking). The prompt, its Save and its
    /// Don't save all go by this, so they agree on which tabs are left.
    pub(in crate::app) fn next_unsaved_at_quit(&self) -> Option<usize> {
        // A drawing being saved is not asked about: quitting waits for its
        // save (`exit_app`, #5320). While the quit list applies, an unticked
        // drawing is not asked about either: its changes are dropped.
        #[cfg(not(target_arch = "wasm32"))]
        let saving = |tab: &crate::app::tab_document::DocumentTab| self.manual_save_running(tab.id);
        #[cfg(target_arch = "wasm32")]
        let saving = |_: &crate::app::tab_document::DocumentTab| false;
        let skip = &self.pending.quit_list;
        self.tabs.iter().position(|tab| {
            tab.dirty
                && tab.block_test.is_none()
                && !saving(tab)
                && !(skip.applying && skip.unticked.contains(&tab.id))
        })
    }

    pub(super) fn request_quit_with_block_edits(&mut self) -> Task<Message> {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|tab| tab.active_block_edit_session().is_some())
        {
            return self.request_block_edit_close(i, BlockEditContinuation::Quit);
        }
        if self.next_unsaved_at_quit().is_some() {
            self.pending.pending_close = Some(super::PendingClose::Quit);
            self.pending.quit_list = super::QuitList::default();
            self.open_unsaved_dialog_window()
        } else {
            self.exit_app()
        }
    }
}

/// The entities an edit of the block of `session` can have changed between
/// `before_doc` and `document`.
fn edited_handles(
    before_doc: &Document,
    document: &Document,
    session: &crate::modules::draw::modify::block_edit::BlockEditSession,
    for_save: bool,
) -> FxHashSet<document::Handle> {
    let mut candidate_handles: FxHashSet<document::Handle> = FxHashSet::default();
    if let Some(record) = before_doc.block_records.get(&session.block_name) {
        candidate_handles.extend(record.entity_handles.iter().copied());
        if !record.block_entity_handle.is_null() {
            candidate_handles.insert(record.block_entity_handle);
        }
        if !record.block_end_handle.is_null() {
            candidate_handles.insert(record.block_end_handle);
        }
    }
    if let Some(record) = document.block_records.get(&session.block_name) {
        candidate_handles.extend(record.entity_handles.iter().copied());
        if !record.block_entity_handle.is_null() {
            candidate_handles.insert(record.block_entity_handle);
        }
        if !record.block_end_handle.is_null() {
            candidate_handles.insert(record.block_end_handle);
        }
    }
    if for_save {
        // Save As can add both a definition and previously unsaved nested
        // representations. The structure snapshot carries their records;
        // the entity delta must carry their bodies and markers.
        let prior: FxHashSet<_> = before_doc.block_records.iter().map(|b| b.handle).collect();
        for record in document
            .block_records
            .iter()
            .filter(|b| !prior.contains(&b.handle))
        {
            candidate_handles.extend(record.entity_handles.iter().copied());
            candidate_handles.insert(record.block_entity_handle);
            candidate_handles.insert(record.block_end_handle);
        }
    }
    // Action-set edits can rebuild external references to this definition,
    // and nested property edits can rebuild a child representation.
    for document in [before_doc, document] {
        for entity in document.entities() {
            if let EntityType::Insert(insert) = entity {
                let definition = document.dynamic_definition_for_insert(insert.common.handle);
                let record = document.block_records.get(&insert.block_name);
                let nested_representation = insert.common.owner_handle == session.br_handle
                    && record.is_some_and(|record| {
                        definition.is_some_and(|def| def != record.handle)
                    });
                if definition == Some(session.br_handle) || nested_representation {
                    candidate_handles.insert(insert.common.handle);
                    if let Some(record) = record {
                        candidate_handles.extend(record.entity_handles.iter().copied());
                        candidate_handles.insert(record.block_entity_handle);
                        candidate_handles.insert(record.block_end_handle);
                    }
                }
            }
        }
    }
    let mut sub_handles = Vec::new();
    for &h in &candidate_handles {
        for document in [before_doc, document] {
            if let Some(EntityType::Insert(insert)) = document.get_entity(h) {
                sub_handles.extend(insert.attributes.iter().map(|a| a.common.handle));
                sub_handles.extend(insert.seqend_handle);
            }
        }
    }
    candidate_handles.extend(sub_handles);
    candidate_handles
}
