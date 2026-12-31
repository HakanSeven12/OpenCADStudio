use super::{Message, OpenCADStudio};
use crate::command::CadCommand;
use crate::scene::block_actions::{self as actions, Kind};
use document::{EntityType, Handle};
use iced::Task;
use crate::command::result::DocumentEdit;

mod bench;
mod preview;

pub use bench::{BlockBenchClipboard, BlockBenchHarness};

// These grips start an ordinary point-input command, keeping snapping, typed
// coordinates and Escape on the command driver's existing path.
pub(super) const TEST_GRIP_START: usize = crate::scene::pick::grip::CUSTOM_GRIP_ID_START;
pub(super) fn is_test_grip(id: usize) -> bool {
    id >= TEST_GRIP_START && crate::scene::block_grips::runtime::decode(id).is_some()
}
pub(in crate::app) fn lookup_action_arg(args: &str) -> bool {
    matches!(args.trim().to_ascii_uppercase().as_str(), "LOOKUP" | "L")
}
impl OpenCADStudio {
    pub(in crate::app) fn action_association_error(&self) -> Option<&'static str> {
        self.association_definition().err()
    }
    /// The edited definition whose actions can be associated, or why there is none.
    fn association_definition(&self) -> Result<Handle, &'static str> {
        let tab = &self.tabs[self.active_tab];
        let Some(session) = tab.active_block_edit_session() else {
            return Err("BASSOCIATE is only available in the Block Editor.");
        };
        let orphaned = actions::association::orphaned(&tab.scene.session.document, session.br_handle);
        if orphaned.is_empty() {
            return Err("This definition has no unassociated actions.");
        }
        let selected = tab
            .selected_authoring
            .filter(|selected| orphaned.contains(selected));
        let compatible = actions::actions(&tab.scene.session.document, session.br_handle)
            .into_iter()
            .filter(|(handle, _, _, _)| {
                orphaned.contains(handle) && selected.is_none_or(|selected| selected == *handle)
            })
            .any(|(_, _, kind, _)| {
                !actions::parameters(&tab.scene.session.document, session.br_handle, kind).is_empty()
            });
        if !compatible {
            return Err("Add a compatible parameter before associating an action.");
        }
        Ok(session.br_handle)
    }

    pub(in crate::app) fn start_block_action_association(&mut self) -> Task<Message> {
        let definition = match self.association_definition() {
            Ok(definition) => definition,
            Err(error) => {
                self.command_line.push_error(crate::t!(error).as_ref());
                return Task::none();
            }
        };
        let tab = &self.tabs[self.active_tab];
        let command = crate::modules::block_editor::associate::AssociateCommand::new(
            tab.id,
            definition,
            &tab.scene.session.document,
            tab.selected_authoring,
        );
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[self.active_tab].active_cmd = Some(Box::new(command));
        Task::none()
    }
    pub(in crate::app) fn reset_selected_block_references(&mut self, apply: bool) -> Task<Message> {
        let i = self.active_tab;
        let handles = self.tabs[i]
            .scene
            .selected_entities()
            .iter()
            .map(|(handle, _)| *handle)
            .collect::<Vec<_>>();
        if handles.is_empty() && !apply {
            let command = crate::modules::block_editor::reset::ResetCommand::new();
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return Task::none();
        }
        let mut staged = self.tabs[i].scene.session.document.clone();
        let mut changed = 0;
        for handle in handles {
            let Some(definition) = staged.dynamic_definition_for_insert(handle) else {
                continue;
            };
            if self.tabs[i].scene.is_layer_locked(handle) {
                self.command_line.push_error(
                    crate::t!("RESETBLOCK: a selected reference is on a locked layer.").as_ref(),
                );
                return Task::none();
            }
            let result = if let Some(test) = &self.tabs[i].block_test {
                if handle != test.insert || definition != test.definition
                    || staged.entities().any(|entity| matches!(entity, EntityType::Insert(other) if other.common.handle != handle && staged.dynamic_definition_for_insert(other.common.handle) == Some(definition))) {
                    self.command_line.push_error(crate::t!("Reset the single test reference or reopen Test Block.").as_ref());
                    return Task::none();
                }
                actions::instance::reset_test(&staged, &test.baseline, definition, handle)
            } else {
                actions::instance::reset(&staged, handle)
            };
            match result {
                Ok(Some(next)) => {
                    staged = next;
                    changed += 1;
                }
                Ok(None) => {}
                Err(error) => {
                    self.command_line.push_error(crate::t!(error).as_ref());
                    return Task::none();
                }
            }
        }
        if changed != 0 {
            self.push_undo_snapshot(
                i,
                super::tab_document::HistoryLabel::Message("Reset block references"),
            );
            self.apply_action_document_and_bump(i, staged);
            self.tabs[i].dirty = true;
            self.finish_pending_history(i);
            self.refresh_properties();
        }
        self.command_line
            .push_output(crate::tf!("Reset {} dynamic block references.", changed).as_ref());
        Task::none()
    }

    pub(in crate::app) fn action_error(&self, kind: Option<Kind>) -> Option<&'static str> {
        self.action_definition(kind).err()
    }
    /// The edited definition that can take an action of `kind`, or why there is none.
    fn action_definition(&self, kind: Option<Kind>) -> Result<Handle, &'static str> {
        let tab = &self.tabs[self.active_tab];
        let Some(s) = tab.active_block_edit_session() else {
            return Err("Open a block in the Block Editor before adding actions.");
        };
        if let Some(e) =
            crate::scene::block_point_parameter::placement_error(&tab.scene.session.document, s.br_handle)
        {
            return Err(e);
        }
        let has_candidate = match kind {
            Some(kind) => !actions::parameters(&tab.scene.session.document, s.br_handle, kind).is_empty(),
            // The type prompt also offers Lookup, whose parameter is not a
            // geometry action target.
            None => {
                !actions::all_parameters(&tab.scene.session.document, s.br_handle).is_empty()
                    || !crate::scene::block_lookup::parameters(&tab.scene.session.document, s.br_handle)
                        .is_empty()
            }
        };
        if !has_candidate {
            return Err("Place a compatible parameter before adding this action.");
        }
        Ok(s.br_handle)
    }
    pub(in crate::app) fn action_set_error(&self) -> Option<&'static str> {
        self.action_set_definition().err()
    }
    /// The edited definition whose actions can be edited, or why there is none.
    fn action_set_definition(&self) -> Result<Handle, &'static str> {
        let tab = &self.tabs[self.active_tab];
        let Some(session) = tab.active_block_edit_session() else {
            return Err("BACTIONSET is only available in the Block Editor.");
        };
        if let Some(e) = crate::scene::block_point_parameter::placement_error(
            &tab.scene.session.document,
            session.br_handle,
        ) {
            return Err(e);
        }
        if actions::actions(&tab.scene.session.document, session.br_handle).is_empty() {
            return Err("This block has no supported actions to edit.");
        }
        Ok(session.br_handle)
    }
    pub(in crate::app) fn start_block_action_set(&mut self) -> Task<Message> {
        let definition = match self.action_set_definition() {
            Ok(definition) => definition,
            Err(e) => {
                self.command_line.push_error(crate::t!(e).as_ref());
                return Task::none();
            }
        };
        let tab = &self.tabs[self.active_tab];
        let command = crate::modules::block_editor::action_set::ActionSetCommand::new(
            tab.id,
            definition,
            &tab.scene.session.document,
            tab.selected_authoring,
        );
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[self.active_tab].active_cmd = Some(Box::new(command));
        Task::none()
    }
    pub(super) fn apply_action_document_diff(
        &mut self,
        i: usize,
        mut staged: document::Document,
    ) -> (
        Vec<(document::Handle, crate::scene::ChangeKind)>,
        Vec<String>,
    ) {
        use crate::scene::ChangeKind;
        let doc = &mut self.tabs[i].scene.session.document;
        // Drawable entity iteration omits BLOCK and ENDBLK. Their records
        // still carry evaluated origins and delimit the published body.
        let markers = doc
            .block_records
            .iter()
            .chain(staged.block_records.iter())
            .flat_map(|record| [record.block_entity_handle, record.block_end_handle])
            .filter(|handle| !handle.is_null())
            .collect::<rustc_hash::FxHashSet<_>>();
        let mut seen_handles = rustc_hash::FxHashSet::default();
        let mut delta_changes = Vec::new();
        let changes = staged
            .entities()
            .chain(
                markers
                    .iter()
                    .filter_map(|&handle| staged.get_entity(handle)),
            )
            .filter_map(|e| {
                let handle = e.common().handle;
                if !seen_handles.insert(handle) {
                    return None;
                }
                let next = staged.get_entity(handle)?;
                match doc.get_entity(handle) {
                    Some(previous) if std::ptr::eq(previous, next) || previous == next => None,
                    Some(_) => {
                        delta_changes.push((handle, ChangeKind::Modified));
                        Some(e.clone())
                    }
                    None => {
                        delta_changes.push((handle, ChangeKind::Added));
                        Some(e.clone())
                    }
                }
            })
            .collect::<Vec<_>>();
        seen_handles.clear();
        let removed = doc
            .entities()
            .chain(markers.iter().filter_map(|&handle| doc.get_entity(handle)))
            .map(|e| e.common().handle)
            .filter(|h| seen_handles.insert(*h) && staged.get_entity(*h).is_none())
            .collect::<Vec<_>>();
        for &handle in &removed {
            delta_changes.push((handle, ChangeKind::Removed));
        }
        let mut touched_blocks = Vec::new();
        for next in staged.block_records.iter() {
            if doc.block_records.get(&next.name) != Some(next) {
                touched_blocks.push(next.name.clone());
            }
        }
        for prev in doc.block_records.iter() {
            if staged.block_records.get(&prev.name).is_none() {
                touched_blocks.push(prev.name.clone());
            }
        }
        // The staging document is consumed here, so take its structural
        // records directly instead of deep-cloning them for the live drawing.
        doc.swap_structure(staged.swap_structure(document::Document::new()));
        for handle in removed {
            doc.remove_entity_arc(handle);
        }
        for entity in changes {
            let handle = entity.common().handle;
            if let Some(current) = doc.get_entity_mut(handle) {
                *current = entity;
            } else {
                doc.restore_entity_arc(std::sync::Arc::new(entity));
            }
        }
        (delta_changes, touched_blocks)
    }

    #[cfg(test)]
    pub(super) fn apply_action_document(&mut self, i: usize, staged: document::Document) {
        let _ = self.apply_action_document_diff(i, staged);
    }

    pub(super) fn apply_action_document_and_bump(
        &mut self,
        i: usize,
        staged: document::Document,
    ) {
        let (delta_changes, touched_blocks) = self.apply_action_document_diff(i, staged);
        let scene = &mut self.tabs[i].scene;
        for &(handle, _) in &delta_changes {
            scene.reseed_derived_caches(handle);
        }
        if delta_changes.is_empty() && touched_blocks.is_empty() {
            if let Some(edited) = scene.block_edit.block_edit_block {
                scene.bump_block_definition(edited);
            }
            return;
        }
        scene.bump_entities_with_block_deps(&delta_changes, &[], &touched_blocks, false);
    }
    /// Lookup has no geometry action of its own: choose the parameter whose
    /// property table the new action edits.
    pub(in crate::app) fn start_block_lookup_action(
        &mut self,
        document: u64,
        definition: Handle,
    ) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].id != document
            || self.tabs[i]
                .active_block_edit_session()
                .map(|s| s.br_handle)
                != Some(definition)
        {
            self.command_line.push_error(
                crate::t!("The action's Block Editor session is no longer active.").as_ref(),
            );
            return Task::none();
        }
        if let Some(error) = self.lookup_table_error() {
            self.command_line.push_error(crate::t!(error).as_ref());
            return Task::none();
        }
        let candidates =
            crate::scene::block_lookup::parameters(&self.tabs[i].scene.session.document, definition)
                .into_iter()
                .map(
                    |(_, parameter)| crate::modules::block_editor::lookup_action::Candidate {
                        name: parameter.lookup_name.clone(),
                        point: actions::v(parameter.parameter.definition_point),
                    },
                )
                .collect();
        let command = crate::modules::block_editor::lookup_action::LookupActionCommand::new(
            document, definition, candidates,
        );
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::none()
    }
    pub(in crate::app) fn start_block_action(&mut self, args: &str) -> Task<Message> {
        if lookup_action_arg(args) {
            let i = self.active_tab;
            let Some(definition) = self.tabs[i]
                .active_block_edit_session()
                .map(|session| session.br_handle)
            else {
                self.command_line.push_error(
                    crate::t!("Open a block in the Block Editor before adding actions.").as_ref(),
                );
                return Task::none();
            };
            return self.start_block_lookup_action(self.tabs[i].id, definition);
        }
        let kind = if args.is_empty() {
            None
        } else {
            Kind::parse(args)
        };
        if !args.is_empty() && kind.is_none() {
            self.command_line.push_error(
                crate::t!("Supported actions: Move, Scale, Stretch, Polar Stretch, Rotate, Flip, Array, Lookup.")
                    .as_ref(),
            );
            return Task::none();
        }
        let definition = match self.action_definition(kind) {
            Ok(definition) => definition,
            Err(e) => {
                self.command_line.push_error(crate::t!(e).as_ref());
                return Task::none();
            }
        };
        let tab = &self.tabs[self.active_tab];
        let mut command = crate::modules::block_editor::action::ActionCommand::new(
            tab.id,
            definition,
            kind,
            &tab.scene.session.document,
        );
        if self.prefs.block_editor.action_bars {
            command = command.without_marker();
        }
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[self.active_tab].active_cmd = Some(Box::new(command));
        Task::none()
    }
    pub(in crate::app) fn start_block_action_for_parameter(
        &mut self,
        args: &str,
        parameter: document::Handle,
    ) -> Task<Message> {
        self.start_block_action_for_parameter_at(args, parameter, None)
    }
    fn start_block_action_for_parameter_at(
        &mut self,
        args: &str,
        parameter: document::Handle,
        xy_key_point: Option<actions::XyKeyPoint>,
    ) -> Task<Message> {
        let Some(kind) = Kind::parse(args) else {
            self.command_line.push_error(
                crate::t!("The Parameter Set's action type is not supported.").as_ref(),
            );
            return Task::none();
        };
        let definition = match self.action_definition(Some(kind)) {
            Ok(definition) => definition,
            Err(error) => {
                self.command_line.push_error(crate::t!(error).as_ref());
                return Task::none();
            }
        };
        let tab = &self.tabs[self.active_tab];
        let Some(mut command) = crate::modules::block_editor::action::ActionCommand::for_parameter(
            tab.id,
            definition,
            kind,
            &tab.scene.session.document,
            parameter,
            xy_key_point,
        ) else {
            self.command_line.push_error(
                crate::t!("The placed parameter is incompatible with this action.").as_ref(),
            );
            return Task::none();
        };
        if self.prefs.block_editor.action_bars {
            command = command.without_marker();
        }
        self.command_line.push_info(&command.prompt());
        self.command_line.set_step_options(command.options());
        self.tabs[self.active_tab].active_cmd = Some(Box::new(command));
        Task::none()
    }
    pub(in crate::app) fn start_xy_box_set_action(
        &mut self,
        parameter: document::Handle,
        kind: Kind,
        key_point: u8,
    ) -> Task<Message> {
        let key_point = match key_point {
            0 => actions::XyKeyPoint::Base,
            1 => actions::XyKeyPoint::X,
            2 => actions::XyKeyPoint::Y,
            3 => actions::XyKeyPoint::End,
            _ => return Task::none(),
        };
        self.start_block_action_for_parameter_at(kind.name(), parameter, Some(key_point))
    }
    pub(in crate::app) fn start_parameter_pair_action(
        &mut self,
        parameter: document::Handle,
        kind: Kind,
        side: u8,
    ) -> Task<Message> {
        let key_point = match side {
            0 => actions::XyKeyPoint::Base,
            1 => actions::XyKeyPoint::End,
            _ => return Task::none(),
        };
        self.start_block_action_for_parameter_at(kind.name(), parameter, Some(key_point))
    }
    pub(in crate::app) fn handle_block_action_result(
        &mut self,
        result: crate::command::CmdResult,
    ) -> Task<Message> {
        let i = self.active_tab;
        match result {
            crate::command::CmdResult::Edit(edit @ DocumentEdit::AssociateBlockAction { .. }) => {
                self.associate_block_action(i, edit)
            }
            crate::command::CmdResult::Edit(edit @ DocumentEdit::EditBlockActionSet { .. }) => {
                self.edit_block_action_set(i, edit)
            }
            crate::command::CmdResult::Edit(edit @ DocumentEdit::PlaceBlockAction { .. }) => {
                self.place_block_action(i, edit)
            }
            crate::command::CmdResult::Edit(edit @ DocumentEdit::EvaluateBlockParameter { .. }) => {
                self.evaluate_block_parameter(i, edit)
            }
            _ => unreachable!(),
        }
    }

    /// Ties an action to a parameter (BASSOCIATE).
    fn associate_block_action(&mut self, i: usize, edit: DocumentEdit) -> Task<Message> {
        let DocumentEdit::AssociateBlockAction {
            document,
            definition,
            action,
            expected,
            parameter,
            key_point,
        } = edit
        else {
            return Task::none();
        };
        let tab = &self.tabs[i];
        if tab.id != document
            || tab
                .active_block_edit_session()
                .map(|session| session.br_handle)
                != Some(definition)
            || tab.scene.session.document.objects.get(&action) != Some(expected.as_ref())
        {
            self.command_line.push_error(
                crate::t!(
                    "The action or its Block Editor session changed; restart BASSOCIATE."
                )
                .as_ref(),
            );
            return Task::none();
        }
        let mut staged = tab.scene.session.document.clone();
        let result = actions::association::associate(
            &mut staged,
            definition,
            action,
            parameter,
            key_point,
        )
        .and_then(|changed| {
            if changed && actions::association::orphaned(&staged, definition).is_empty() {
                staged = actions::instance::refresh_after_edit(
                    &staged,
                    &tab.scene.session.document,
                    definition,
                )?;
            }
            Ok(changed)
        });
        match result {
            Ok(changed) => {
                if changed {
                    self.push_undo_snapshot(
                        i,
                        super::tab_document::HistoryLabel::Message(
                            "Associate block action",
                        ),
                    );
                    self.apply_action_document_and_bump(i, staged);
                    self.tabs[i].dirty = true;
                    self.finish_pending_history(i);
                }
                self.tabs[i].active_cmd = None;
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].selected_authoring = Some(action);
                self.refresh_properties();
                self.command_line
                    .push_output(crate::t!("Action associated with parameter.").as_ref());
            }
            Err(error) => self.command_line.push_error(crate::t!(error).as_ref()),
        }
        Task::none()
    }

    /// Gives an action the objects and points picked for it (BACTIONSET).
    fn edit_block_action_set(&mut self, i: usize, edit: DocumentEdit) -> Task<Message> {
        let DocumentEdit::EditBlockActionSet {
            document,
            definition,
            action,
            expected,
            point_choices,
            targets,
            frame,
            rotate_only,
        } = edit
        else {
            return Task::none();
        };
        let tab = &self.tabs[i];
        if tab.id != document
            || tab.active_block_edit_session().map(|s| s.br_handle) != Some(definition)
            || tab.scene.session.document.objects.get(&action) != Some(expected.as_ref())
            || point_choices
                .as_ref()
                .is_some_and(|(target_kind, source, expected)| {
                    let current = actions::all_parameters(&tab.scene.session.document, definition)
                        .into_iter()
                        .filter(|p| p.is_action_target(*target_kind, *source))
                        .map(|p| (p.handle, p.id, p.name))
                        .collect::<Vec<_>>();
                    current != *expected
                })
        {
            self.command_line.push_error(
                crate::t!(
                    "The action or its Block Editor session changed; restart BACTIONSET."
                )
                .as_ref(),
            );
            return Task::none();
        }
        let mut staged = tab.scene.session.document.clone();
        let result = actions::retarget_frame_points(
            &mut staged,
            definition,
            action,
            &targets,
            frame.as_deref(),
        )
        .and_then(|changed| {
            let rotation_changed = match rotate_only.as_deref() {
                Some(targets) => actions::options::set_rotate_only(
                    &mut staged,
                    definition,
                    action,
                    targets,
                )?,
                None => false,
            };
            let changed = changed || rotation_changed;
            if changed {
                staged = actions::instance::refresh_after_edit(
                    &staged,
                    &tab.scene.session.document,
                    definition,
                )?;
            }
            Ok(changed)
        });
        match result {
            Ok(changed) => {
                if changed {
                    self.push_undo_snapshot(
                        i,
                        super::tab_document::HistoryLabel::Message("Action selection set"),
                    );
                    self.apply_action_document_and_bump(i, staged);
                    self.tabs[i].dirty = true;
                    self.finish_pending_history(i);
                }
                self.tabs[i].active_cmd = None;
                self.tabs[i].scene.clear_preview_wire();
                self.refresh_properties();
                self.command_line
                    .push_output(crate::t!("Action selection updated.").as_ref());
            }
            Err(e) => self.command_line.push_error(crate::t!(e).as_ref()),
        }
        Task::none()
    }

    /// Attaches a new action to its parameter, then starts the next action of a set.
    fn place_block_action(&mut self, i: usize, edit: DocumentEdit) -> Task<Message> {
        let DocumentEdit::PlaceBlockAction {
            document,
            definition,
            kind,
            parameter,
            xy_key_point,
            point_choices,
            targets,
            location,
            frame,
            array_offsets,
            displacement_overrides,
            rotate_only,
        } = edit
        else {
            return Task::none();
        };
        if self.tabs[i].id != document
            || self.tabs[i]
                .active_block_edit_session()
                .map(|s| s.br_handle)
                != Some(definition)
        {
            self.command_line.push_error(
                crate::t!("The action's Block Editor session is no longer active.")
                    .as_ref(),
            );
            return Task::none();
        }
        if point_choices
            .as_ref()
            .is_some_and(|(target_kind, source, expected)| {
                let current =
                    actions::all_parameters(&self.tabs[i].scene.session.document, definition)
                        .into_iter()
                        .filter(|p| p.is_action_target(*target_kind, *source))
                        .map(|p| (p.handle, p.id, p.name))
                        .collect::<Vec<_>>();
                current != *expected
                    || !actions::all_parameters(&self.tabs[i].scene.session.document, definition)
                        .iter()
                        .any(|p| p.handle == parameter && p.id == *source)
            })
        {
            self.command_line
                .push_error(crate::tr!("block-action-targets", "create-stale").as_str());
            return Task::none();
        }
        let mut staged = self.tabs[i].scene.session.document.clone();
        match actions::create_with_frame_points(
            &mut staged,
            definition,
            kind,
            parameter,
            xy_key_point,
            &targets,
            actions::ActionPlace { location, frame: frame.as_deref(), array_offsets },
        )
        .and_then(|handle| {
            if let Some((multiplier, angle)) = displacement_overrides {
                actions::options::set(&mut staged, definition, handle, multiplier, angle)?;
            }
            if kind == Kind::PolarStretch {
                actions::options::set_rotate_only(
                    &mut staged,
                    definition,
                    handle,
                    &rotate_only,
                )?;
            } else if !rotate_only.is_empty() {
                return Err("Rotate-only objects require a Polar Stretch action.");
            }
            if matches!(kind, Kind::Move | Kind::Flip)
                && targets.iter().any(|h| staged.get_entity(*h).is_none())
            {
                staged = actions::instance::refresh_after_edit(
                    &staged,
                    &self.tabs[i].scene.session.document,
                    definition,
                )?;
            }
            Ok(handle)
        }) {
            Ok(_) => {
                self.push_undo_snapshot(
                    i,
                    super::tab_document::HistoryLabel::formatted(
                        format!("{} action", kind.name()),
                        "action",
                        super::tab_document::HistoryLabel::Message(kind.name()),
                    ),
                );
                self.apply_action_document_and_bump(i, staged);
                self.tabs[i].dirty = true;
                self.tabs[i].active_cmd = None;
                self.tabs[i].scene.clear_preview_wire();
                self.finish_pending_history(i);
                self.refresh_properties();
                self.command_line.push_output(crate::tf!("{} action attached. Select the reference and use its parameter grip, or open Test Block.",crate::t!(kind.name())).as_ref());
                return self.start_next_set_action(i, kind, parameter, xy_key_point);
            }
            Err(e) => self.command_line.push_error(crate::t!(e).as_ref()),
        }
        Task::none()
    }

    /// After an action of a set was attached to `parameter`: starts the next
    /// one of the set, or ends the set.
    fn start_next_set_action(
        &mut self,
        i: usize,
        kind: Kind,
        parameter: Handle,
        xy_key_point: Option<actions::XyKeyPoint>,
    ) -> Task<Message> {
        if let Some((set_parameter, expected_kind, next_key_point)) =
            self.tabs[i].pending_xy_box_set
        {
            let completed_key_point = match xy_key_point {
                Some(actions::XyKeyPoint::Base) => 0,
                Some(actions::XyKeyPoint::X) => 1,
                Some(actions::XyKeyPoint::Y) => 2,
                Some(actions::XyKeyPoint::End) => 3,
                None => 3,
            };
            if set_parameter == parameter
                && kind == expected_kind
                && usize::from(next_key_point) == completed_key_point
                && next_key_point < 3
            {
                let next = next_key_point + 1;
                self.tabs[i].pending_xy_box_set = Some((parameter, kind, next));
                return self.start_xy_box_set_action(parameter, kind, next);
            }
            self.tabs[i].pending_xy_box_set = None;
            self.tabs[i].pending_set_snapshot = None;
        }
        if let Some((set_parameter, expected_kind, expected_side)) =
            self.tabs[i].pending_action_pair
        {
            let completed_side = match xy_key_point {
                Some(actions::XyKeyPoint::Base) => Some(0),
                Some(actions::XyKeyPoint::End) | None => Some(1),
                _ => None,
            };
            if set_parameter == parameter
                && kind == expected_kind
                && completed_side == Some(expected_side)
                && expected_side == 0
            {
                self.tabs[i].pending_action_pair = Some((parameter, kind, 1));
                return self.start_parameter_pair_action(parameter, kind, 1);
            }
            self.tabs[i].pending_action_pair = None;
            self.tabs[i].pending_set_snapshot = None;
        }
        Task::none()
    }

    /// Sets a parameter of a block reference, or of the reference in Test Block.
    fn evaluate_block_parameter(&mut self, i: usize, edit: DocumentEdit) -> Task<Message> {
        let DocumentEdit::EvaluateBlockParameter {
            grip,
            insert,
            document,
            definition,
            parameter,
            value,
        } = edit
        else {
            return Task::none();
        };
        if self.tabs[i].id != document {
            return Task::none();
        }
        let source = self.tabs[i]
            .block_test
            .as_ref()
            .filter(|test| insert.is_none() && test.definition == definition)
            .map(|test| test.baseline.as_ref())
            .unwrap_or(&self.tabs[i].scene.session.document);
        if grip.is_some_and(|id| {
            !crate::scene::block_grips::runtime::action_grip_available(
                source, definition, parameter, id,
            )
        }) {
            return Task::none();
        }
        if let Some(insert) = insert {
            return self.evaluate_reference_parameter(insert, definition, parameter, value);
        }
        let Some(test) = self.tabs[i].block_test.as_ref() else {
            return Task::none();
        };
        if test.definition != definition
            || !actions::has_action(&test.baseline, definition, parameter)
        {
            return Task::none();
        }
        let Some(EntityType::Insert(insert)) =
            self.tabs[i].scene.session.document.get_entity(test.insert)
        else {
            return Task::none();
        };
        if self.tabs[i].scene.is_layer_locked(test.insert) {
            self.command_line
                .push_error(crate::t!("The test reference is on a locked layer.").as_ref());
            return Task::none();
        }
        let doc = &self.tabs[i].scene.session.document;
        if doc.entities().any(|e|matches!(e,EntityType::Insert(other) if other.common.handle!=test.insert && (other.block_name==insert.block_name||doc.dynamic_definition_for_insert(other.common.handle)==Some(definition)))) {
            self.command_line.push_error(crate::t!("Test actions with one reference in Test Block. Remove the extra references or reopen Test Block.").as_ref());return Task::none();
        }
        let Some(inverse) =
            crate::scene::inverse_affine(&crate::scene::render_graph::insert_transform(
                &self.tabs[i].scene.session.document,
                insert,
            ))
        else {
            self.command_line.push_error(
                crate::t!("The test reference has a singular transform.").as_ref(),
            );
            return Task::none();
        };
        let local =
            value.map_points(|point| actions::v(inverse.apply(actions::native(point))));
        match actions::instance::evaluate_test_value(
            &self.tabs[i].scene.session.document,
            &test.baseline,
            definition,
            test.insert,
            parameter,
            local,
        ) {
            Ok(staged) => {
                if let Some(staged) = staged {
                    self.push_undo_snapshot(
                        i,
                        super::tab_document::HistoryLabel::Message("Test block parameter"),
                    );
                    self.apply_action_document_and_bump(i, staged);
                    self.tabs[i].dirty = true;
                    self.finish_pending_history(i);
                }
                self.tabs[i].active_cmd = None;
                self.tabs[i].scene.clear_preview_wire();
                self.refresh_properties();
            }
            Err(e) => self.command_line.push_error(crate::t!(e).as_ref()),
        }
        Task::none()
    }
    pub(super) fn custom_block_grip_at_cursor(
        &self,
        i: usize,
        point: iced::Point,
        width: f32,
        height: f32,
    ) -> bool {
        use crate::scene::pick::grip::{
            find_hit_grip, find_hit_grip_paper, find_hit_grip_rte, is_custom_block_marker,
        };
        let tab = &self.tabs[i];
        if !tab.selected_grips.iter().any(is_custom_block_marker) {
            return false;
        }
        let frame = tab.scene.viewport_edit_frame((width, height));
        let rect = frame
            .as_ref()
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| tab.scene.active_model_tile_bounds(width, height));
        let bounds = iced::Rectangle::with_size(iced::Size::new(rect.width, rect.height));
        let local = iced::Point::new(point.x - rect.x, point.y - rect.y);
        let hit = if let Some((camera, _)) = frame {
            find_hit_grip_rte(
                local,
                &tab.selected_grips,
                camera.view_proj_rte(bounds),
                camera.eye(),
                bounds,
            )
        } else if tab.scene.session.current_layout != "Model" {
            let camera = tab.scene.view_state.camera.borrow();
            let half_h = camera.ortho_size();
            let half_w = half_h * rect.width / rect.height.max(1.);
            find_hit_grip_paper(
                local,
                &tab.selected_grips,
                camera.target.x as f32,
                camera.target.y as f32,
                half_w,
                half_h,
                bounds,
            )
        } else {
            find_hit_grip(
                local,
                &tab.selected_grips,
                &tab.scene.view_state.camera.borrow(),
                bounds,
            )
        };
        hit.is_some_and(|(index, _, _, _)| {
            is_custom_block_marker(&tab.selected_grips[index])
                && tab.selected_grip_handles.get(index).is_some_and(|handle| {
                    matches!(
                        tab.scene.session.document.get_entity(*handle),
                        Some(EntityType::Insert(_))
                    )
                })
        })
    }

    pub(super) fn refresh_test_action_grips(&mut self, wo: [f64; 3]) {
        let i = self.active_tab;
        let tab = &self.tabs[i];
        let Some(test) = tab.block_test.as_ref() else {
            self.refresh_reference_action_grips(wo);
            return;
        };
        if tab.selected_handle != Some(test.insert) {
            return;
        }
        let Some(EntityType::Insert(insert)) = tab.scene.session.document.get_entity(test.insert) else {
            return;
        };
        let transform = crate::scene::render_graph::insert_transform(&tab.scene.session.document, insert);
        let mut grips = vec![];
        let all = actions::actions(&test.baseline, test.definition);
        for p in actions::all_parameters(&test.baseline, test.definition) {
            if !all.iter().any(|(_, _, _, id)| *id == p.id) {
                continue;
            }
            let Ok(value) = actions::instance::test_value(&tab.scene.session.document, test.insert, &p)
            else {
                continue;
            };
            let Ok(p) =
                actions::instance::grip_parameter(&tab.scene.session.document, test.insert, &p, true)
            else {
                continue;
            };
            for grip in actions::instance::action_grips(
                &tab.scene.session.document,
                &test.baseline,
                test.definition,
                test.insert,
                &p,
                value,
                true,
            ) {
                grips.push(crate::scene::model::object::GripDef {
                    id: grip.id,
                    world: actions::v(transform.apply(actions::native(grip.point)))
                        - glam::DVec3::from_array(wo),
                    is_midpoint: false,
                    shape: parameter_grip_shape(&p),
                    dir: grip.direction.and_then(|direction| {
                        actions::v(transform.apply_rotation(actions::native(direction)))
                            .try_normalize()
                    }),
                    axis: None,
                });
            }
        }
        grips.extend(self.alignment_grip_markers(test.insert, wo));
        let handle = test.insert;
        let tab = &mut self.tabs[i];
        for grip in grips {
            tab.selected_grips.push(grip);
            tab.selected_grip_handles.push(handle);
        }
    }
    pub(super) fn start_test_action_grip(&mut self, handle: Handle, id: usize) -> bool {
        if !is_test_grip(id) {
            return false;
        }
        if self.start_alignment_grip(handle, id) {
            return true;
        }
        let i = self.active_tab;
        let tab = &self.tabs[i];
        let Some(test) = tab.block_test.as_ref() else {
            return self.start_reference_action_grip(handle, id);
        };
        if handle != test.insert {
            return false;
        }
        if tab.scene.is_layer_locked(handle) {
            return true;
        }
        let Some((node, role)) = crate::scene::block_grips::runtime::decode(id) else {
            return false;
        };
        let Some(p) = actions::all_parameters(&test.baseline, test.definition)
            .into_iter()
            .find(|p| p.id == node)
        else {
            return false;
        };
        if !actions::has_action(&test.baseline, test.definition, p.handle) {
            return false;
        }
        let Ok(value) = actions::instance::test_value(&tab.scene.session.document, test.insert, &p) else {
            return false;
        };
        let Ok(p) = actions::instance::grip_parameter(&tab.scene.session.document, test.insert, &p, true)
        else {
            return false;
        };
        let Some(grip) = actions::instance::action_grips(
            &tab.scene.session.document,
            &test.baseline,
            test.definition,
            test.insert,
            &p,
            value,
            true,
        )
        .into_iter()
        .find(|grip| grip.role == role) else {
            return false;
        };
        if p.flip {
            let state = actions::instance::test_value(&tab.scene.session.document, test.insert, &p);
            let document = tab.id;
            let definition = test.definition;
            return self.toggle_action_grip(document, definition, p.handle, None, state);
        }
        let Some(EntityType::Insert(reference)) = tab.scene.session.document.get_entity(test.insert) else {
            return false;
        };
        let to_world = crate::scene::render_graph::insert_transform(&tab.scene.session.document, reference);
        let Some(to_local) = crate::scene::inverse_affine(&to_world) else {
            return false;
        };
        let Ok(frame) = actions::instance::test_frame(&tab.scene.session.document, test.insert, &p) else {
            return false;
        };
        let command = crate::modules::block_editor::action::TestParameterCommand {
            grip_input: Some(crate::scene::block_grips::runtime::Input {
                id,
                role,
                frame,
                offset: grip.offset,
                point: p.point,
                linear_axis: p.linear.then(|| (frame.end - frame.base).normalize()),
                limits: crate::scene::block_grips::runtime::Limits::read(
                    &test.baseline,
                    test.definition,
                    &p,
                ),
                to_world,
                to_local,
            }),
            display_offset: glam::DVec3::ZERO,
            insert: None,
            document: tab.id,
            definition: test.definition,
            parameter: p.handle,
            rotation: p.rotation,
        };
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.grip_edit.grip_hover = None;
        self.grip_edit.grip_popup = None;
        true
    }
}

impl OpenCADStudio {
    /// Parameter grips of every selected dynamic block reference; the
    /// alignment markers only for a single selected reference.
    fn refresh_reference_action_grips(&mut self, wo: [f64; 3]) {
        let i = self.active_tab;
        if self.tabs[i].active_block_edit_session().is_some() {
            return;
        }
        let handles = self.tabs[i].scene.selected_handles_in_order();
        let limit = self.prefs.grip_object_limit;
        if limit > 0 && handles.len() > limit as usize {
            return;
        }
        let single = handles.len() == 1;
        for handle in handles {
            self.push_reference_action_grips(handle, single, wo);
        }
    }
    fn push_reference_action_grips(&mut self, handle: Handle, alignment: bool, wo: [f64; 3]) {
        let i = self.active_tab;
        let mut grips = self.reference_action_grips(i, handle, wo);
        if alignment {
            grips.extend(self.alignment_grip_markers(handle, wo));
        }
        for grip in grips {
            self.tabs[i].selected_grips.push(grip);
            self.tabs[i].selected_grip_handles.push(handle);
        }
    }
    /// The parameter grips a placed dynamic block reference shows: one per
    /// grip of each parameter that drives an action.
    pub(in crate::app) fn reference_action_grips(
        &self,
        i: usize,
        handle: Handle,
        wo: [f64; 3],
    ) -> Vec<crate::scene::model::object::GripDef> {
        let tab = &self.tabs[i];
        let Some(def) = actions::instance::definition(&tab.scene.session.document, handle) else {
            return Vec::new();
        };
        let Some(EntityType::Insert(reference)) = tab.scene.session.document.get_entity(handle) else {
            return Vec::new();
        };
        let transform =
            crate::scene::render_graph::insert_transform(&tab.scene.session.document, reference);
        let all = actions::actions(&tab.scene.session.document, def);
        let mut grips = vec![];
        for p in actions::all_parameters(&tab.scene.session.document, def) {
            if !all.iter().any(|(_, _, _, id)| *id == p.id) {
                continue;
            }
            let Ok(value) = actions::instance::value(&tab.scene.session.document, handle, &p) else {
                continue;
            };
            let Ok(p) = actions::instance::grip_parameter(&tab.scene.session.document, handle, &p, false)
            else {
                continue;
            };
            for grip in actions::instance::action_grips(
                &tab.scene.session.document,
                &tab.scene.session.document,
                def,
                handle,
                &p,
                value,
                false,
            ) {
                grips.push(crate::scene::model::object::GripDef {
                    id: grip.id,
                    world: actions::v(transform.apply(actions::native(grip.point)))
                        - glam::DVec3::from_array(wo),
                    is_midpoint: false,
                    shape: parameter_grip_shape(&p),
                    dir: grip.direction.and_then(|direction| {
                        actions::v(transform.apply_rotation(actions::native(direction)))
                            .try_normalize()
                    }),
                    axis: None,
                });
            }
        }
        grips
    }
    fn start_reference_action_grip(&mut self, handle: Handle, id: usize) -> bool {
        let i = self.active_tab;
        let tab = &self.tabs[i];
        if tab.active_block_edit_session().is_some() || !tab.scene.session.selection_set.selected.contains(&handle) {
            return false;
        }
        let Some(def) = actions::instance::definition(&tab.scene.session.document, handle) else {
            return false;
        };
        if tab.scene.is_layer_locked(handle) {
            return true;
        }
        let Some((node, role)) = crate::scene::block_grips::runtime::decode(id) else {
            return false;
        };
        let Some(p) = actions::all_parameters(&tab.scene.session.document, def)
            .into_iter()
            .find(|p| p.id == node)
        else {
            return false;
        };
        if !actions::has_action(&tab.scene.session.document, def, p.handle) {
            return false;
        }
        let Ok(value) = actions::instance::value(&tab.scene.session.document, handle, &p) else {
            return false;
        };
        let Ok(p) = actions::instance::grip_parameter(&tab.scene.session.document, handle, &p, false)
        else {
            return false;
        };
        let Some(grip) = actions::instance::action_grips(
            &tab.scene.session.document,
            &tab.scene.session.document,
            def,
            handle,
            &p,
            value,
            false,
        )
        .into_iter()
        .find(|grip| grip.role == role) else {
            return false;
        };
        if p.flip {
            let state = actions::instance::value(&tab.scene.session.document, handle, &p);
            let document = tab.id;
            return self.toggle_action_grip(document, def, p.handle, Some(handle), state);
        }
        let Some(EntityType::Insert(reference)) = tab.scene.session.document.get_entity(handle) else {
            return false;
        };
        let to_world = crate::scene::render_graph::insert_transform(&tab.scene.session.document, reference);
        let Some(to_local) = crate::scene::inverse_affine(&to_world) else {
            return false;
        };
        let Ok(frame) = actions::instance::frame(&tab.scene.session.document, handle, &p) else {
            return false;
        };
        let command = crate::modules::block_editor::action::TestParameterCommand {
            grip_input: Some(crate::scene::block_grips::runtime::Input {
                id,
                role,
                frame,
                offset: grip.offset,
                point: p.point,
                linear_axis: p.linear.then(|| (frame.end - frame.base).normalize()),
                limits: crate::scene::block_grips::runtime::Limits::read(
                    &tab.scene.session.document,
                    def,
                    &p,
                ),
                to_world,
                to_local,
            }),
            display_offset: glam::DVec3::ZERO,
            insert: Some(handle),
            document: tab.id,
            definition: def,
            parameter: p.handle,
            rotation: p.rotation,
        };
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.grip_edit.grip_hover = None;
        self.grip_edit.grip_popup = None;
        true
    }
    fn evaluate_reference_parameter(
        &mut self,
        handle: Handle,
        definition: Handle,
        parameter: Handle,
        value: actions::Value,
    ) -> Task<Message> {
        let i = self.active_tab;
        let tab = &self.tabs[i];
        if tab.active_block_edit_session().is_some()
            || tab.block_test.is_some()
            || actions::instance::definition(&tab.scene.session.document, handle) != Some(definition)
            || !actions::has_action(&tab.scene.session.document, definition, parameter)
        {
            return Task::none();
        }
        if tab.scene.is_layer_locked(handle) {
            return Task::none();
        }
        let Some(EntityType::Insert(reference)) = tab.scene.session.document.get_entity(handle) else {
            return Task::none();
        };
        let Some(inverse) = crate::scene::inverse_affine(
            &crate::scene::render_graph::insert_transform(&tab.scene.session.document, reference),
        ) else {
            return Task::none();
        };
        let local = value.map_points(|point| actions::v(inverse.apply(actions::native(point))));
        let profile = crate::perf::enabled();
        let started = iced::time::Instant::now();
        let staged =
            actions::instance::evaluate_value(&tab.scene.session.document, handle, parameter, local);
        let evaluated_at = iced::time::Instant::now();
        match staged {
            Ok(staged) => {
                if let Some(staged) = staged {
                    self.push_undo_snapshot(
                        i,
                        super::tab_document::HistoryLabel::Message("Block reference parameter"),
                    );
                    let snapshot_at = iced::time::Instant::now();
                    self.apply_action_document_and_bump(i, staged);
                    let applied_at = iced::time::Instant::now();
                    self.tabs[i].dirty = true;
                    self.finish_pending_history(i);
                    if profile {
                        let ms = |duration: std::time::Duration| duration.as_secs_f64() * 1000.0;
                        eprintln!(
                            "[perf] block-reference-commit evaluate={:.2}ms history-before={:.2}ms apply={:.2}ms history-after={:.2}ms",
                            ms(evaluated_at - started),
                            ms(snapshot_at - evaluated_at),
                            ms(applied_at - snapshot_at),
                            ms(applied_at.elapsed()),
                        );
                    }
                }
                self.tabs[i].active_cmd = None;
                self.tabs[i].scene.clear_preview_wire();
                self.refresh_properties();
            }
            Err(e) => self.command_line.push_error(crate::t!(e).as_ref()),
        }
        Task::none()
    }
}

impl OpenCADStudio {
    fn toggle_action_grip(
        &mut self,
        document: u64,
        definition: Handle,
        parameter: Handle,
        insert: Option<Handle>,
        state: Result<actions::Value, &'static str>,
    ) -> bool {
        match state {
            Ok(actions::Value::Flip(state)) => {
                let _ = self.handle_block_action_result(
                    crate::command::CmdResult::Edit(DocumentEdit::EvaluateBlockParameter {
                        grip: None,
                        document,
                        definition,
                        parameter,
                        insert,
                        value: actions::Value::Flip(!state),
                    }),
                );
            }
            Err(e) => self.command_line.push_error(crate::t!(e).as_ref()),
            _ => return false,
        }
        self.grip_edit.grip_hover = None;
        self.grip_edit.grip_popup = None;
        true
    }
}

/// Grip shape by parameter kind: flip = arrow, rotation = circle,
/// linear = triangle, point / XY / polar = square.
fn parameter_grip_shape(p: &actions::Parameter) -> crate::scene::model::object::GripShape {
    use crate::scene::model::object::GripShape;
    if p.flip {
        GripShape::Arrow
    } else if p.rotation {
        GripShape::Circle
    } else if p.linear {
        GripShape::Triangle
    } else {
        GripShape::Square
    }
}
