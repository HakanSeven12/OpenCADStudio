//! How the application handles `LayerStateMsg`, the messages of `crate::ui::window::layer_state_manager`.

use super::*;
use crate::ui::window::layer_state_manager::LayerStateMsg;

impl OpenCADStudio {
    pub(super) fn update_layer_state(&mut self, msg: LayerStateMsg) -> Task<Message> {
        let Some(msg) = self.layer_manager.layer_state.edit(msg) else {
            return Task::none();
        };
        match msg {
            LayerStateMsg::ManagerOpen => {
                let i = self.active_tab;
                self.ribbon.close_dropdown();
                if self.tabs[i].is_start {
                    self.command_line.push_info(
                        crate::t!("Open or create a drawing to manage layer states.").as_ref(),
                    );
                    return Task::none();
                }
                let mut names: Vec<String> = self.tabs[i]
                    .scene
                    .session.document
                    .layer_states()
                    .into_iter()
                    .map(|state| state.name)
                    .collect();
                names.sort_by_key(|name| name.to_lowercase());
                self.load_layer_state_editor(names.into_iter().next());
                self.active_modal = Some(super::super::ModalKind::LayerStateManager);
                Task::none()
            }
            LayerStateMsg::ManagerSelect(name) => {
                self.load_layer_state_editor(Some(name));
                Task::none()
            }
            LayerStateMsg::ManagerNew => {
                self.load_layer_state_editor(None);
                Task::none()
            }
            LayerStateMsg::ManagerSave => {
                let i = self.active_tab;
                let name = self.layer_manager.layer_state.name_buf.trim().to_string();
                if name.is_empty() {
                    self.command_line
                        .push_error(crate::t!("Layer state name cannot be empty.").as_ref());
                    return Task::none();
                }
                let old_name = self.layer_manager.layer_state.selected.clone();
                let duplicate =
                    self.tabs[i]
                        .scene
                        .session.document
                        .layer_states()
                        .into_iter()
                        .any(|state| {
                            state.name.eq_ignore_ascii_case(&name)
                                && old_name
                                    .as_deref()
                                    .is_none_or(|old| !state.name.eq_ignore_ascii_case(old))
                        });
                if duplicate {
                    self.command_line
                        .push_error(crate::tf!("Layer state \"{name}\" already exists.").as_ref());
                    return Task::none();
                }

                self.push_undo_snapshot(i, "LAYERSTATE SAVE");
                if let Some(old_name) = old_name.as_deref() {
                    if !old_name.eq_ignore_ascii_case(&name) {
                        self.tabs[i]
                            .scene
                            .session.document
                            .rename_layer_state(old_name, &name);
                    }
                }
                self.tabs[i]
                    .scene
                    .session.document
                    .capture_layer_state(&name, self.layer_manager.layer_state.description_buf.trim());
                self.tabs[i].dirty = true;
                self.layer_manager.layer_state.selected = Some(name.clone());
                self.layer_manager.layer_state.name_buf = name.clone();
                self.command_line.push_output(
                    crate::tf!("LAYERSTATE: saved \"{name}\" in the drawing.").as_ref(),
                );
                Task::none()
            }
            LayerStateMsg::ManagerRestore => {
                let i = self.active_tab;
                let Some(name) = self.layer_manager.layer_state.selected.clone() else {
                    return Task::none();
                };
                let layer_names: Vec<String> = self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .map(|layer| layer.name.clone())
                    .collect();
                self.push_undo_snapshot(i, "LAYERSTATE RESTORE");
                let restored = self.restore_layer_state_here(i, &name);
                let active = self.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_layer_name
                    .clone();
                self.tabs[i].active_layer = active;
                self.tabs[i]
                    .scene
                    .invalidate_layer_dependencies(&layer_names);
                self.tabs[i].dirty = true;
                self.refresh_layer_panel();
                self.command_line.push_output(
                    crate::tf!("LAYERSTATE: restored \"{name}\" ({restored} layer(s)).").as_ref(),
                );
                Task::none()
            }
            LayerStateMsg::ManagerDelete => {
                let i = self.active_tab;
                let Some(name) = self.layer_manager.layer_state.selected.clone() else {
                    return Task::none();
                };
                self.push_undo_snapshot(i, "LAYERSTATE DELETE");
                if self.tabs[i].scene.session.document.delete_layer_state(&name) {
                    self.tabs[i].dirty = true;
                    let mut names: Vec<String> = self.tabs[i]
                        .scene
                        .session.document
                        .layer_states()
                        .into_iter()
                        .map(|state| state.name)
                        .collect();
                    names.sort_by_key(|name| name.to_lowercase());
                    self.load_layer_state_editor(names.into_iter().next());
                    self.command_line
                        .push_output(crate::tf!("LAYERSTATE: deleted \"{name}\".").as_ref());
                }
                Task::none()
            }
            LayerStateMsg::ManagerEdit => {
                let i = self.active_tab;
                let Some(name) = self.layer_manager.layer_state.selected.clone() else {
                    return Task::none();
                };
                let Some(state) = self.tabs[i].scene.session.document.layer_state(&name) else {
                    self.command_line
                        .push_error(crate::tf!("Layer state \"{name}\" was not found.").as_ref());
                    return Task::none();
                };
                self.layer_manager.layer_state.edit_draft = Some(state);
                self.layer_manager.layer_state.edit_filter.clear();
                self.layer_manager.layer_state.edit_color_open = None;
                self.active_modal = Some(super::super::ModalKind::LayerStateEditor);
                Task::none()
            }
            LayerStateMsg::EditorSave => {
                let i = self.active_tab;
                let Some(draft) = self.layer_manager.layer_state.edit_draft.as_ref() else {
                    return Task::none();
                };
                let name = draft.name.trim().to_string();
                if name.is_empty() {
                    self.command_line
                        .push_error(crate::t!("Layer state name cannot be empty.").as_ref());
                    return Task::none();
                }
                let old_name = self.layer_manager.layer_state.selected.clone();
                let duplicate =
                    self.tabs[i]
                        .scene
                        .session.document
                        .layer_states()
                        .into_iter()
                        .any(|state| {
                            state.name.eq_ignore_ascii_case(&name)
                                && old_name
                                    .as_deref()
                                    .is_none_or(|old| !state.name.eq_ignore_ascii_case(old))
                        });
                if duplicate {
                    self.command_line
                        .push_error(crate::tf!("Layer state \"{name}\" already exists.").as_ref());
                    return Task::none();
                }
                let Some(state) = self.layer_manager.layer_state.edit_draft.take() else {
                    return Task::none();
                };
                let mut state = state;
                state.name.clone_from(&name);
                state.description = state.description.trim().to_string();
                let description = state.description.clone();
                let linetypes: Vec<String> = state
                    .layers
                    .iter()
                    .map(|layer| layer.line_type.clone())
                    .collect();
                self.push_undo_snapshot(i, "LAYERSTATE EDIT");
                for lt in &linetypes {
                    let _ = self.ensure_tab_catalog_linetype(i, lt);
                }
                if let Some(old_name) = old_name.as_deref() {
                    if !old_name.eq_ignore_ascii_case(&name) {
                        self.tabs[i]
                            .scene
                            .session.document
                            .rename_layer_state(old_name, &name);
                    }
                }
                self.tabs[i].scene.session.document.store_layer_state(state);
                self.tabs[i].dirty = true;
                self.layer_manager.layer_state.selected = Some(name.clone());
                self.layer_manager.layer_state.name_buf = name.clone();
                self.layer_manager.layer_state.description_buf = description;
                self.layer_manager.layer_state.edit_filter.clear();
                self.layer_manager.layer_state.edit_color_open = None;
                self.active_modal = Some(super::super::ModalKind::LayerStateManager);
                self.command_line
                    .push_output(crate::tf!("LAYERSTATE: updated \"{name}\".").as_ref());
                Task::none()
            }
            LayerStateMsg::EditorCancel => {
                self.layer_manager.layer_state.close_editor();
                self.active_modal = Some(super::super::ModalKind::LayerStateManager);
                Task::none()
            }
            // `LayerStateEditor::edit` applied the rest.
            _ => Task::none(),
        }
    }
}
