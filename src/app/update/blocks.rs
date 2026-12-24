//! How the application handles the block windows' messages: Block Definition, the block editor and its settings, the action bar, cycles, states, Save As, Write Block and the attribute editor.

use super::*;
use crate::ui::window::block_definition::BlockDefMsg;
use crate::ui::messages::BlockEditMsg;
use crate::ui::window::block_editor_settings::BlockEditorSettingsMsg;
use crate::ui::messages::BlockActionBarMsg;
use crate::ui::messages::BlockCycleMsg;
use crate::ui::messages::BlockStatePickMsg;
use crate::ui::messages::BlockWindowsMsg;
use crate::ui::messages::BlockSaveAsMsg;
use crate::ui::window::wblock::WblockMsg;
use crate::ui::window::attribute_editor::AttrMsg;
use crate::ui::messages::ColorWindowMsg;

// ── block_def ──
// How the application handles `BlockDefMsg`, the messages of `crate::ui::window::block_definition`.

impl OpenCADStudio {
    pub(super) fn update_block_def(&mut self, msg: BlockDefMsg) -> Task<Message> {
        let msg = match self.block_dialogs.block_definition.as_mut() {
            Some(state) => match state.edit(msg) {
                Some(msg) => msg,
                None => return Task::none(),
            },
            None => msg,
        };
        match msg {
            BlockDefMsg::Name(name) => {
                if let Some(state) = self.block_dialogs.block_definition.as_mut() {
                    state.name = name;
                    state.error_message = None;
                    state.confirm_redefine = None;
                }
                self.refresh_block_definition_preview();
                Task::none()
            }
            BlockDefMsg::NameSelect(chosen) => {
                if let Some(state) = self.block_dialogs.block_definition.as_mut() {
                    state.name = chosen.clone();
                    state.error_message = None;
                    state.confirm_redefine = None;
                    // Redefining an existing block starts from the base point
                    // that definition already has, printed at the drawing's
                    // precision; a name that is not a definition starts at zero.
                    let base = crate::scene::render_graph::block_base_point(
                        &self.tabs[self.active_tab].scene.session.document,
                        &chosen,
                    );
                    state.set_base_point(glam::DVec3::new(base.x, base.y, base.z));
                }
                self.refresh_block_definition_preview();
                Task::none()
            }
            BlockDefMsg::PickPoint => {
                self.active_modal = None;
                let cmd = crate::modules::insert::create_block::BlockPickBasePointCommand;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[self.active_tab].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            BlockDefMsg::SelectObjects => {
                self.active_modal = None;
                use crate::modules::draw::select::SelectObjectsCommand;
                let cmd = SelectObjectsCommand::plain("BLOCK", "BLOCK_OBJECTS_GATHERED");
                self.command_line.push_info(&cmd.prompt());
                self.tabs[self.active_tab].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            BlockDefMsg::QuickSelect => {
                self.active_modal = None;
                self.on_qselect_open()
            }
            BlockDefMsg::Hyperlink => {
                self.hyperlink_dialog.hyperlink_editor_block = None;
                if let Some(state) = self.block_dialogs.block_definition.as_ref() {
                    self.hyperlink_dialog.hyperlink_editor_url = state.hyperlink_url.clone();
                    self.hyperlink_dialog.hyperlink_editor_description = state.hyperlink_desc.clone();
                    self.hyperlink_dialog.hyperlink_editor_mixed = false;
                    self.hyperlink_dialog.hyperlink_editor_dirty = false;
                    self.hyperlink_dialog.hyperlink_editor_handles.clear();
                    self.hyperlink_dialog.hyperlink_options =
                        crate::ui::window::hyperlink_dialog::HyperlinkOptions {
                            edit: !self.hyperlink_dialog.hyperlink_editor_url.is_empty(),
                            dwf: true,
                            address_only: true,
                            ..Default::default()
                        };
                    self.active_modal = Some(crate::app::ModalKind::Hyperlink);
                }
                Task::none()
            }
            BlockDefMsg::Help => {
                self.command_line.push_info(
                    crate::t!("BLOCK creates a block definition from objects you select.").as_ref(),
                );
                Task::none()
            }
            BlockDefMsg::ConfirmRedefine(_) => self.commit_block_definition(true),
            m @ (BlockDefMsg::Apply | BlockDefMsg::CreateEmpty) => {
                let create_empty = matches!(m, BlockDefMsg::CreateEmpty);
                let Some(state) = self.block_dialogs.block_definition.as_mut() else {
                    return Task::none();
                };
                let name = state.name.trim().to_string();
                if name.is_empty() {
                    state.error_message = Some(
                        crate::t!("The name must be at least one character long.").into_owned(),
                    );
                    return Task::none();
                }
                if let Some(_ch) = state.invalid_name_char() {
                    state.error_message = Some(
                        crate::t!("The name contains unsupported characters. The following characters are not supported: \\ < > / ? \" : ; * | , = `")
                            .into_owned(),
                    );
                    return Task::none();
                }
                if name.starts_with('*') {
                    state.error_message =
                        Some(crate::t!("Block name cannot start with '*'.").into_owned());
                    return Task::none();
                }
                // No objects: the band offers to select some or to define
                // an empty block.
                if !state.objects_specify_onscreen
                    && state.selected_handles.is_empty()
                    && !create_empty
                {
                    state.empty_prompt = true;
                    return Task::none();
                }
                state.empty_prompt = false;
                let i = self.active_tab;
                if self.tabs[i]
                    .scene
                    .session.document
                    .block_records
                    .get(&name)
                    .is_some()
                {
                    state.confirm_redefine = Some(name);
                    return Task::none();
                }
                self.commit_block_definition(false)
            }
            // `BlockDefinitionState::edit` applied the rest, or no dialog is open.
            _ => Task::none(),
        }
    }
}

// ── block_edit ──
// How the application handles `BlockEditMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_block_edit(&mut self, msg: BlockEditMsg) -> Task<Message> {
        match msg {
            BlockEditMsg::Switch(name) => {
                self.layout_ui.layout_list_open = false;
                self.on_block_edit_switch(name)
            }
            BlockEditMsg::ChangesSave => self.resolve_block_edit_close(true),
            // The two fields narrow the list and the footer's count; they write
            // no parameter.
            // A click moved focus off the open cell: keep what was typed, as
            // Enter would. An untouched numeric field stays open, an untouched
            // description keeps the text it opened on, and an emptied
            // description is a text to write.
            BlockEditMsg::PickerName(name) => {
                if let Some(state) = self.block_dialogs.block_edit_picker.as_mut() {
                    state.list_keys.active = false;
                    state.name = name.clone();
                    let trimmed = name.trim();
                    state.error = if trimmed.is_empty() {
                        None
                    } else {
                        crate::scene::block_service::validate_block_name(trimmed)
                            .err()
                            .map(|e| e.to_string())
                    };
                    if let Some(tab_idx) = self.tabs.iter().position(|t| t.id == state.document_id)
                    {
                        if let Some(matched) = state
                            .existing_names
                            .iter()
                            .find(|n| n.eq_ignore_ascii_case(trimmed))
                        {
                            state.preview = self.tabs[tab_idx].scene.block_preview_wires(matched);
                            state.description = self.tabs[tab_idx]
                                .scene
                                .session.document
                                .block_records
                                .get(matched)
                                .map(|b| b.description.clone())
                                .unwrap_or_default();
                        } else {
                            state.preview.clear();
                            state.description.clear();
                        }
                    }
                }
                Task::none()
            }
            BlockEditMsg::PickerSelect(name) => {
                if let Some(state) = self.block_dialogs.block_edit_picker.as_mut() {
                    state.list_keys.active = true;
                    state.name = name.clone();
                    state.error = None;
                    if let Some(tab_idx) = self.tabs.iter().position(|t| t.id == state.document_id)
                    {
                        state.preview = self.tabs[tab_idx].scene.block_preview_wires(&name);
                        state.description = self.tabs[tab_idx]
                            .scene
                            .session.document
                            .block_records
                            .get(&name)
                            .map(|b| b.description.clone())
                            .unwrap_or_default();
                    }
                }
                Task::none()
            }
            BlockEditMsg::PickerListScrolled(view) => {
                if let Some(state) = self.block_dialogs.block_edit_picker.as_mut() {
                    state.list_keys.view = Some(view);
                }
                Task::none()
            }
            BlockEditMsg::PickerApply => self.apply_bedit_dialog(),
            BlockEditMsg::ChangesDiscard => self.resolve_block_edit_close(false),
            BlockEditMsg::ChangesCancel => {
                self.cancel_block_edit_close();
                Task::none()
            }
        }
    }
}

// ── block_editor_settings ──
// How the application handles `BlockEditorSettingsMsg`, the messages of `crate::ui::window::block_editor_settings`.

impl OpenCADStudio {
    pub(super) fn update_block_editor_settings(&mut self, msg: BlockEditorSettingsMsg) -> Task<Message> {
        match msg {
            BlockEditorSettingsMsg::Input(index, value) => {
                if let Some(state) = &mut self.block_dialogs.block_editor_settings {
                    if let Some(field) = state.values.get_mut(index) {
                        *field = value;
                    }
                    state.error = None;
                }
                Task::none()
            }
            BlockEditorSettingsMsg::BlockConstraintColorInput(index, value) => {
                if let Some(state) = &mut self.block_dialogs.block_editor_settings {
                    if let Some(color) = state.constraint_colors.get_mut(index) {
                        *color = value;
                    }
                    state.error = None;
                }
                Task::none()
            }
            BlockEditorSettingsMsg::ToggleBlockConstraintStatus => self.dispatch_command("BCONSTATUSMODE TOGGLE"),
            BlockEditorSettingsMsg::Reset => {
                if self.block_dialogs.block_editor_settings.is_some() {
                    self.block_dialogs.block_editor_settings =
                        Some(crate::ui::window::block_editor_settings::State::new(
                            &super::super::settings::BlockEditorPreferences::default(),
                        ));
                }
                Task::none()
            }
            BlockEditorSettingsMsg::Apply => {
                if self.active_modal == Some(super::super::ModalKind::BlockEditorSettings) {
                    if let Some(state) = &mut self.block_dialogs.block_editor_settings {
                        let mut staged = self.prefs.block_editor.clone();
                        for ((name, _), value) in super::super::settings::BLOCK_DISPLAY_VARIABLES
                            .iter()
                            .zip(&state.values)
                        {
                            if let Err(error) = staged.set_display_variable(name, value) {
                                state.error = Some(format!("{name}: {}", crate::t!(error)));
                                return Task::none();
                            }
                        }
                        for (index, value) in state.constraint_colors.iter().enumerate() {
                            let normalized = crate::ui::overlay::authoring::normalize_color(value);
                            let Some(color) =
                                normalized.filter(|value| value != "BYLAYER" && value != "BYBLOCK")
                            else {
                                state.error = Some(crate::t!("Constraint colors require an index from 1 to 255 or RGB:r,g,b.").into_owned());
                                return Task::none();
                            };
                            staged.constraint_colors[index] = color;
                        }
                        self.prefs.block_editor = staged;
                        self.sync_block_constraint_colors();
                        self.refresh_properties();
                        self.persist_settings_if_changed();
                        self.block_dialogs.block_editor_settings = None;
                        self.close_active_modal();
                    }
                }
                Task::none()
            }
        }
    }
}

// ── block_action_bar ──
// How the application handles `BlockActionBarMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_block_action_bar(&mut self, msg: BlockActionBarMsg) -> Task<Message> {
        match msg {
            BlockActionBarMsg::Select(handle) => self.handle_action_bar(handle, false),
            BlockActionBarMsg::Edit(handle) => self.handle_action_bar(handle, true),
            BlockActionBarMsg::Move(handle, offset) => {
                self.move_action_bar(handle, offset);
                Task::none()
            }
            BlockActionBarMsg::Hide(handle) => {
                let i = self.active_tab;
                if self.action_bar_error().is_none()
                    && self.tabs[i].active_cmd.is_none()
                    && self.tabs[i]
                        .active_block_edit_session()
                        .is_some_and(|session| {
                            crate::scene::block_action_bars::groups(
                                &self.tabs[i].scene.session.document,
                                session.br_handle,
                            )
                            .iter()
                            .any(|group| group.parameter == handle)
                        })
                {
                    self.tabs[i].action_bars.hidden.insert(handle);
                }
                Task::none()
            }
        }
    }
}

// ── block_cycle ──
// How the application handles `BlockCycleMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_block_cycle(&mut self, msg: BlockCycleMsg) -> Task<Message> {
        match msg {
            BlockCycleMsg::Select(index) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    state.list_keys.active = true;
                    if index < state.rows.len() {
                        state.selected = Some(index);
                    }
                }
                Task::none()
            }
            BlockCycleMsg::ListScrolled(view) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    state.list_keys.view = Some(view);
                }
                Task::none()
            }
            BlockCycleMsg::Enable(index, enabled) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    // Its checkbox sits in the row, and a click there selects.
                    state.list_keys.active = true;
                    if let Some(row) = state.rows.get_mut(index) {
                        row.enabled = enabled;
                        state.selected = Some(index);
                    }
                    state.error = None;
                }
                Task::none()
            }
            BlockCycleMsg::Move(index, up) => {
                if let Some(state) = self.block_dialogs.block_cycle_order.as_mut() {
                    let target = if up {
                        index.checked_sub(1)
                    } else {
                        index.checked_add(1)
                    };
                    if let Some(target) = target
                        .filter(|target| *target < state.rows.len() && index < state.rows.len())
                    {
                        state.rows.swap(index, target);
                        state.selected = state.selected.map(|selected| {
                            if selected == index {
                                target
                            } else if selected == target {
                                index
                            } else {
                                selected
                            }
                        });
                        state.error = None;
                    }
                }
                Task::none()
            }
            BlockCycleMsg::Apply => self.apply_block_cycle_order(),
        }
    }
}

// ── block_state_pick ──
// How the application handles `BlockStatePickMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_block_state_pick(&mut self, msg: BlockStatePickMsg) -> Task<Message> {
        match msg {
            BlockStatePickMsg::VisibilityPick(idx) => {
                if let Some(popup) = self.block_dialogs.visibility_popup.take() {
                    self.apply_visibility_state(popup.insert_handle, idx);
                }
                Task::none()
            }
            BlockStatePickMsg::TestVisibilityPick(idx) => {
                let i = self.active_tab;
                if let Some(insert) = self.tabs[i].block_test.as_ref().map(|test| test.insert) {
                    self.apply_visibility_state(insert, idx);
                    self.finish_pending_history(i);
                    self.refresh_properties();
                }
                Task::none()
            }
            BlockStatePickMsg::TestLookupPick(idx) => {
                let i = self.active_tab;
                let Some((insert, baseline)) = self.tabs[i]
                    .block_test
                    .as_ref()
                    .map(|test| (test.insert, test.baseline.clone()))
                else {
                    return Task::none();
                };
                if self.reject_locked_edit(i, insert) {
                    return Task::none();
                }
                let Some(value) = self
                    .test_block_widgets(i)
                    .and_then(|widgets| widgets.lookup)
                    .and_then(|widget| widget.items.get(idx).cloned())
                else {
                    return Task::none();
                };
                let result = crate::scene::block_lookup::evaluate_test_choice(
                    &self.tabs[i].scene.session.document,
                    baseline.as_ref(),
                    insert,
                    &value,
                );
                match result {
                    Ok(Some(staged)) => {
                        self.push_undo_snapshot(i, "Lookup value");
                        self.apply_action_document_and_bump(i, staged);
                        self.tabs[i].dirty = true;
                        self.finish_pending_history(i);
                        self.refresh_properties();
                    }
                    Ok(None) => {}
                    Err(error) => self.command_line.push_error(crate::t!(error).as_ref()),
                }
                Task::none()
            }
        }
    }
}

// ── block_windows ──
// How the application handles `BlockWindowsMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_block_windows(&mut self, msg: BlockWindowsMsg) -> Task<Message> {
        match msg {
            BlockWindowsMsg::Visibility(action) => self.handle_block_visibility(action),
            BlockWindowsMsg::Lookup(action) => self.handle_block_lookup(action),
            BlockWindowsMsg::PropertiesTable(action) => self.handle_block_properties_table(action),
            BlockWindowsMsg::AuthoringPaletteTabSelected(tab) => {
                if self.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes) {
                    self.palettes.authoring_palette_tab = tab;
                }
                Task::none()
            }
        }
    }
}

// ── block_save_as ──
// How the application handles `BlockSaveAsMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_block_save_as(&mut self, msg: BlockSaveAsMsg) -> Task<Message> {
        match msg {
            BlockSaveAsMsg::Name(name) => {
                let i = self.active_tab;
                let error = self.validate_block_save_as_name(i, &name).err();
                if let Some(state) = self.block_dialogs.block_save_as.as_mut() {
                    state.name = name;
                    state.error = error;
                }
                Task::none()
            }
            BlockSaveAsMsg::Apply => self.apply_block_save_as_dialog(),
        }
    }
}

// ── wblock ──
// How the application handles `WblockMsg`, the messages of `crate::ui::window::wblock`.

impl OpenCADStudio {
    /// BSAVEFILE: write the block open in the Block Editor to a drawing
    /// file of its own, as it stands in the editor, starting in the block
    /// library folder.
    pub(in crate::app) fn save_edited_block_as_file(&mut self, i: usize) -> Task<Message> {
        let Some(session) = self.tabs[i].active_block_edit_session() else {
            self.command_line
                .push_error(crate::t!("No block editor is open.").as_ref());
            return Task::none();
        };
        let name = session.block_name.clone();
        if self.lifecycle.read_only {
            self.command_line.push_error(
                crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
            );
            return Task::none();
        }
        let document = self.tabs[i].id;
        let folder = self.block_file_folder(i);
        let ext = self.new_drawing_extension();
        // A name may hold characters a file name cannot.
        let file: String = name
            .chars()
            .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
            .collect();
        Task::perform(
            async move {
                let mut dialog = crate::io::with_written_formats(crate::sys::file_dialog(), ext)
                    .set_title(crate::t!("Save Block to File").as_ref())
                    .set_file_name(format!("{file}.{ext}"));
                if let Some(folder) = folder {
                    dialog = dialog.set_directory(folder);
                }
                dialog
                    .save_file()
                    .await
                    .map(|h| crate::sys::handle_path(&h))
            },
            move |path| {
                Message::Wblock(WblockMsg::EditedBlockFile(document, name.clone(), path))
            },
        )
    }

    /// Where a block file goes first: BLOCKNAVIGATE's folder, else the
    /// library folder the Blocks palette shows, else the drawing's.
    fn block_file_folder(&self, i: usize) -> Option<std::path::PathBuf> {
        let navigate = self.prefs.block_navigate.trim();
        let palette = &self.block_dialogs.block_palette;
        Some(navigate)
            .filter(|p| !p.is_empty() && *p != ".")
            .map(std::path::PathBuf::from)
            .into_iter()
            .chain(palette.library_dir.clone())
            .chain(palette.library_resume.clone())
            .chain(
                self.tabs[i]
                    .current_path
                    .as_ref()
                    .and_then(|p| p.parent().map(|p| p.to_path_buf())),
            )
            .find(|dir| dir.is_dir())
            // The system's dialog takes full paths only.
            .and_then(|dir| std::path::absolute(dir).ok())
    }

    pub(in crate::app) fn save_edited_block_file(
        &mut self,
        document: u64,
        name: String,
        path: Option<std::path::PathBuf>,
    ) -> Task<Message> {
        let Some(mut path) = path else {
            return Task::none();
        };
        if path.extension().is_none() {
            path.set_extension(self.new_drawing_extension());
            // The system's dialog asked about the name without its extension.
            if path.exists() {
                self.command_line
                    .push_error(crate::tf!("{} already exists.", path.display()).as_ref());
                return Task::none();
            }
        }
        let Some(i) = self.tabs.iter().position(|tab| tab.id == document) else {
            return Task::none();
        };
        // Writing a block over a drawing that is open would lose the drawing.
        if self
            .tabs
            .iter()
            .any(|tab| tab.current_path.as_ref() == Some(&path))
        {
            self.command_line
                .push_error(crate::t!("Cannot write to the current drawing file.").as_ref());
            return Task::none();
        }
        self.finish_pending_history(i);
        self.reconcile_block_edit_membership(i);
        let unit = self.tabs[i].scene.session.document.header.insertion_units;
        let source = crate::modules::insert::block_cmdline::WblockSource::Block(name);
        self.wblock_write(i, source, path, unit)
    }

    pub(super) fn update_wblock(&mut self, msg: WblockMsg) -> Task<Message> {
        let msg = match self.dialogs.wblock.as_mut() {
            Some(state) => match state.edit(msg) {
                Some(msg) => msg,
                None => return Task::none(),
            },
            None => msg,
        };
        match msg {
            WblockMsg::Save(block_name) => {
                if self.lifecycle.read_only {
                    self.command_line.push_error(
                        crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
                    );
                    return Task::none();
                }
                let name = block_name.clone();
                let ext = self.new_drawing_extension();
                let title = if block_name == "-" {
                    crate::t!("Create Drawing File").into_owned()
                } else {
                    crate::t!("Save Block As").into_owned()
                };
                Task::perform(
                    async move {
                        let path = crate::io::with_written_formats(crate::sys::file_dialog(), ext)
                            .set_title(&title)
                            .set_file_name(format!("block.{ext}"))
                            .save_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h));
                        (name, path)
                    },
                    |(name, path)| Message::Wblock(WblockMsg::SaveResult(name, path)),
                )
            }
            WblockMsg::SaveResult(block_name, Some(path)) if block_name == "-" => {
                self.dispatch_command(&format!("_-WBLOCKFILE {}", path.display()))
            }
            WblockMsg::SaveResult(block_name, Some(path)) => {
                self.on_wblock_save_result_some(block_name, path)
            }
            WblockMsg::SaveResult(_, None) => Task::none(),
            WblockMsg::WriteFinished(block_name, path, result) => {
                // A written file is not reported (as in the reference); a
                // failed write is.
                let _ = &block_name;
                if let Err(error) = result {
                    self.command_line
                        .push_error(crate::tf!("WBLOCK save failed: {error}").as_ref());
                    return Task::none();
                }
                self.relist_block_library(&path)
            }
            WblockMsg::EditedBlockFile(document, name, path) => {
                self.save_edited_block_file(document, name, path)
            }
            WblockMsg::PickPoint => {
                self.active_modal = None;
                let cmd = crate::modules::insert::wblock::WblockPickBasePointCommand;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[self.active_tab].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            WblockMsg::SelectObjects => {
                self.active_modal = None;
                use crate::modules::draw::select::SelectObjectsCommand;
                let cmd = SelectObjectsCommand::plain("WBLOCK", "WBLOCK_OBJECTS_GATHERED");
                self.command_line.push_info(&cmd.prompt());
                self.tabs[self.active_tab].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            WblockMsg::QuickSelect => {
                self.active_modal = None;
                self.on_qselect_open()
            }
            WblockMsg::BrowsePath => {
                let typed = self.dialogs.wblock.as_ref().map(|state| std::path::PathBuf::from(&state.file_path));
                let default_name = typed
                    .as_deref()
                    .and_then(|path| path.file_name()?.to_str())
                    .map_or_else(|| format!("new_block.{}", self.new_drawing_extension()), str::to_string);
                let ext = typed
                    .and_then(|path| ocs_save::external_format(path.extension()?.to_str()?)?.extensions().first().copied())
                    .unwrap_or_else(|| self.new_drawing_extension());
                Task::perform(
                    async move {
                        let path = crate::io::with_written_formats(crate::sys::file_dialog(), ext)
                            .set_title(crate::t!("Save Block As").as_ref())
                            .set_file_name(&default_name)
                            .save_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h));
                        path
                    },
                    |v0| Message::Wblock(WblockMsg::BrowsePathResult(v0)),
                )
            }
            WblockMsg::Help => {
                self.command_line.push_info(
                    crate::t!("WBLOCK writes objects, a block, or the entire drawing to a new drawing file.").as_ref(),
                );
                Task::none()
            }
            WblockMsg::Apply => {
                if self.lifecycle.read_only {
                    self.dialogs.wblock = None;
                    self.active_modal = None;
                    self.command_line.push_error(
                        crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
                    );
                    return Task::none();
                }
                let new_extension = self.new_drawing_extension();
                let Some(state) = self.dialogs.wblock.as_mut() else {
                    return Task::none();
                };
                use crate::ui::window::wblock::{WblockObjectMode, WblockSourceMode};
                match state.source_mode {
                    WblockSourceMode::Block => {
                        let name = state.block_name.trim();
                        if name.is_empty() {
                            state.error_message = Some(
                                crate::t!("Please select or enter a block name.").into_owned(),
                            );
                            return Task::none();
                        }
                        let i = self.active_tab;
                        if self.tabs[i]
                            .scene
                            .session.document
                            .block_records
                            .get(name)
                            .is_none()
                        {
                            state.error_message = Some(
                                crate::tf!("Block \"{}\" does not exist in drawing.", name)
                                    .into_owned(),
                            );
                            return Task::none();
                        }
                    }
                    WblockSourceMode::Objects => {
                        if state.selected_handles.is_empty() {
                            state.error_message = Some(
                                crate::t!("No objects selected. You must select objects to define a block.")
                                    .into_owned(),
                            );
                            return Task::none();
                        }
                    }
                    WblockSourceMode::EntireDrawing => {}
                }

                let path_str = state.file_path.trim().to_string();
                if path_str.is_empty() {
                    state.error_message =
                        Some(crate::t!("Please specify a file name and path.").into_owned());
                    return Task::none();
                }

                let mut path = std::path::PathBuf::from(path_str);
                if path.extension().is_none() {
                    path.set_extension(new_extension);
                }

                let i = self.active_tab;
                if let Some(current_path) = self.tabs[i].current_path.as_ref() {
                    if current_path == &path {
                        state.error_message = Some(
                            crate::t!("Cannot write to the current drawing file.").into_owned(),
                        );
                        return Task::none();
                    }
                }

                let state = self.dialogs.wblock.take().unwrap();
                self.active_modal = None;
                use crate::modules::insert::block_cmdline::WblockSource;
                use crate::ui::window::block_definition::BlockObjectMode;
                let mode = match state.object_mode {
                    WblockObjectMode::Retain => BlockObjectMode::Retain,
                    WblockObjectMode::Convert => BlockObjectMode::Convert,
                    WblockObjectMode::Delete => BlockObjectMode::Delete,
                };
                crate::modules::insert::block_cmdline::defaults().wblock_mode = mode;
                self.absorb_command_settings();
                self.persist_settings_if_changed();
                let source = match state.source_mode {
                    WblockSourceMode::Block => {
                        WblockSource::Block(state.block_name.trim().to_string())
                    }
                    WblockSourceMode::EntireDrawing => WblockSource::Drawing,
                    WblockSourceMode::Objects => WblockSource::Objects {
                        handles: state.selected_handles.clone(),
                        base: state.parse_base_point(),
                        mode,
                    },
                };
                self.wblock_write(i, source, path, state.unit)
            }
            // `WblockState::edit` applied the rest, or no dialog is open.
            _ => Task::none(),
        }
    }
}

// ── attr ──
// How the application handles `AttrMsg`, the messages of `crate::ui::window::attribute_editor`.

impl OpenCADStudio {
    pub(super) fn update_attr(&mut self, msg: AttrMsg) -> Task<Message> {
        if msg.is_typing() {
            self.attribute_editor.attr_editor_list_keys.active = false;
        }
        match msg {
            AttrMsg::EditorOpen(handle) => {
                self.open_attribute_editor(handle);
                Task::none()
            }
            AttrMsg::EditorTab(t) => {
                self.attribute_editor.attr_editor_tab = t;
                Task::none()
            }
            AttrMsg::EditorListScrolled(view) => {
                self.attribute_editor.attr_editor_list_keys.view = Some(view);
                Task::none()
            }
            AttrMsg::EditorSelect(idx) => {
                self.attribute_editor.attr_editor_list_keys.active = true;
                if idx < self.attribute_editor.attr_editor_rows.len() {
                    if idx != self.attribute_editor.attr_editor_selected {
                        self.attribute_editor.attr_editor_caret = None;
                    }
                    self.attribute_editor.attr_editor_selected = idx;
                }
                Task::none()
            }
            AttrMsg::EditorInput { idx, value } => {
                if let Some(r) = self.attribute_editor.attr_editor_rows.get_mut(idx) {
                    r.value = value;
                    // Retyping the whole value drops its fields.
                    if r.field.take().is_some() {
                        r.field_changed = true;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorTemplate { idx, template } => {
                if let Some(r) = self.attribute_editor.attr_editor_rows.get_mut(idx) {
                    if let Some(fields) = r.field.as_mut() {
                        fields.template = template;
                        r.value = fields.render(|f| f.value.clone());
                        r.field_changed = true;
                        // The last field taken out leaves plain text.
                        if fields.is_empty() {
                            r.field = None;
                        }
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorCaret(at) => {
                self.attribute_editor.attr_editor_caret = Some(at);
                Task::none()
            }
            AttrMsg::EditorTextStyle(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.text_style = s;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorJustify(label) => {
                if let Some((h, v)) =
                    crate::ui::window::attribute_editor::justify_from_label(&label)
                {
                    if let Some(r) = self.attr_row_selected_mut() {
                        r.h_align = h;
                        r.v_align = v;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorHeight(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.height = s;
                }
                self.attribute_editor.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Height);
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorRotation(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.rotation = s;
                }
                self.attribute_editor.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Rotation);
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorWidth(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.width_factor = s;
                }
                self.attribute_editor.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Width);
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorOblique(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.oblique = s;
                }
                self.attribute_editor.attr_editor_editing =
                    Some(crate::ui::window::attribute_editor::AttrField::Oblique);
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorBackwards(b) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.backwards = b;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorUpsideDown(b) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.upside_down = b;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorLayer(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.layer = s;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorLinetype(s) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.linetype = if s == "ByLayer" { String::new() } else { s };
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorColor(label) => {
                if label == crate::ui::window::attribute_editor::SELECT_COLOR {
                    let current = self
                        .attribute_editor.attr_editor_rows
                        .get(self.attribute_editor.attr_editor_selected)
                        .map(|r| r.color)
                        .unwrap_or(document::types::Color::ByLayer);
                    return self.update(Message::ColorWindow(ColorWindowMsg::OpenColorWindow(
                        crate::app::ColorPickTarget::AttrEditor,
                        current,
                    )));
                }
                if let Some(c) = crate::ui::window::attribute_editor::color_from_label(&label) {
                    if let Some(r) = self.attr_row_selected_mut() {
                        r.color = c;
                    }
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorLineweight(lw) => {
                if let Some(r) = self.attr_row_selected_mut() {
                    r.line_weight = lw;
                }
                self.attr_editor_preview();
                Task::none()
            }
            AttrMsg::EditorApply
            | AttrMsg::EditorOk
            | AttrMsg::EditorCancel
            | AttrMsg::EditorHelp
            | AttrMsg::EditorSelectBlock
            | AttrMsg::EditorAnswer(_)
            | AttrMsg::EditorDismissError
            | AttrMsg::EditorEditValue
            | AttrMsg::EditorInsertField
            | AttrMsg::EditorBoundary(_)
            | AttrMsg::EditorAnnotative(_)
            | AttrMsg::EditorColorValue(_) => self.on_attr_editor_msg(Message::Attr(msg)),
        }
    }
}
