//! How the application handles `BlockEditMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::BlockEditMsg;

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
            BlockEditMsg::PickerApply => self.apply_bedit_dialog(),
            BlockEditMsg::ChangesDiscard => self.resolve_block_edit_close(false),
            BlockEditMsg::ChangesCancel => {
                self.cancel_block_edit_close();
                Task::none()
            }
        }
    }
}
