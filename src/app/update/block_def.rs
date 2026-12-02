//! How the application handles `BlockDefMsg`, the messages of `crate::ui::window::block_definition`.

use super::*;
use crate::ui::window::block_definition::BlockDefMsg;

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
