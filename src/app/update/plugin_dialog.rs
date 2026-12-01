//! How the application handles `PluginDialogMsg`, the messages of `crate::ui::window::plugin_dialog`.

use super::*;
use crate::ui::window::plugin_dialog::PluginDialogMsg;

impl OpenCADStudio {
    pub(super) fn update_plugin_dialog(&mut self, msg: PluginDialogMsg) -> Task<Message> {
        match msg {
            PluginDialogMsg::TextChange(id, val) => {
                // Each edit reaches the plugin as a "change", as a panel's
                // text field and a dialog's file field already report it,
                // so it can follow the input (filter a list, check a name).
                // A Number field reports its text as typed, partial or not.
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    state.text_values.insert(id.clone(), val.clone());
                    return self.dispatch_plugin_dialog_action(
                        id,
                        "change".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::Text(val)),
                    );
                }
                Task::none()
            }
            PluginDialogMsg::BoolToggle(id, val) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    state.bool_values.insert(id.clone(), val);
                    return self.dispatch_plugin_dialog_action(
                        id,
                        "toggle".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::Bool(val)),
                    );
                }
                Task::none()
            }
            PluginDialogMsg::ChoiceSelect(id, idx) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    state.choice_values.insert(id.clone(), idx);
                    let opt_text = state.choice_option_text(&id, idx);
                    let val = ocs_plugin_api::dialog::DialogValue::Choice {
                        index: idx,
                        text: opt_text,
                    };
                    return self.dispatch_plugin_dialog_action(id, "change".to_string(), Some(val));
                }
                Task::none()
            }
            PluginDialogMsg::ColorChange(id, rgb) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    state.color_values.insert(id.clone(), rgb);
                    return self.dispatch_plugin_dialog_action(
                        id,
                        "change".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::Color(rgb)),
                    );
                }
                Task::none()
            }
            PluginDialogMsg::TableCellChange(id, row, col, val) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    if let Some(rows) = state.table_values.get_mut(&id) {
                        if let Some(row_data) = rows.get_mut(row) {
                            if let Some(cell) = row_data.get_mut(col) {
                                *cell = val;
                            }
                        }
                    }
                }
                Task::none()
            }
            PluginDialogMsg::TableAddRow(id) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    let col_count = state.find_table_col_count(&id);
                    if let Some(rows) = state.table_values.get_mut(&id) {
                        rows.push(vec![String::new(); col_count]);
                    }
                    return self.dispatch_plugin_dialog_action(id, "add_row".to_string(), None);
                }
                Task::none()
            }
            PluginDialogMsg::TableRemoveRow(id, row_idx) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    if let Some(rows) = state.table_values.get_mut(&id) {
                        if row_idx < rows.len() {
                            rows.remove(row_idx);
                        }
                    }
                    return self.dispatch_plugin_dialog_action(
                        id,
                        "remove_row".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::Number(row_idx as f64)),
                    );
                }
                Task::none()
            }
            PluginDialogMsg::SectionToggle(id) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    if state.collapsed_sections.contains(&id) {
                        state.collapsed_sections.remove(&id);
                    } else {
                        state.collapsed_sections.insert(id);
                    }
                }
                Task::none()
            }
            PluginDialogMsg::FilePick(id) => {
                use crate::ui::window::plugin_dialog::{pick_path, pick_target, PickTarget};
                let (target, start) = match &self.plugins.plugin_dialog_state {
                    Some(state) => (
                        state
                            .def
                            .rows
                            .iter()
                            .find_map(|r| pick_target(&r.controls, &id)),
                        state.file_values.get(&id).map(std::path::PathBuf::from),
                    ),
                    None => (None, None),
                };
                let target = target.unwrap_or(PickTarget::File {
                    save: false,
                    extensions: Vec::new(),
                });
                let id_clone = id.clone();
                iced::Task::perform(pick_path(target, start), move |path| {
                    Message::PluginDialog(PluginDialogMsg::FilePicked(id_clone, path))
                })
            }
            PluginDialogMsg::FilePicked(id, path) => {
                if let Some(p) = path {
                    let path_str = p.to_string_lossy().to_string();
                    if let Some(state) = &mut self.plugins.plugin_dialog_state {
                        state.file_values.insert(id.clone(), path_str.clone());
                    }
                    return self.dispatch_plugin_dialog_action(
                        id,
                        "pick".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::FilePath(path_str)),
                    );
                }
                Task::none()
            }
            PluginDialogMsg::Date(id, msg) => {
                let Some(state) = &mut self.plugins.plugin_dialog_state else {
                    return Task::none();
                };
                let dismissed = msg == crate::ui::window::date_field::DateMsg::Close
                    && state
                        .open_calendar
                        .as_ref()
                        .is_some_and(|(o, _, _)| *o == id);
                if dismissed {
                    self.start_page.calendar_dismissed = Some(iced::time::Instant::now());
                }
                let Some(state) = &mut self.plugins.plugin_dialog_state else {
                    return Task::none();
                };
                let controls: Vec<_> = state
                    .def
                    .rows
                    .iter()
                    .flat_map(|r| r.controls.iter().cloned())
                    .collect();
                match crate::ui::window::date_field::step(
                    &mut state.open_calendar,
                    &mut state.text_values,
                    &controls,
                    &id,
                    msg,
                ) {
                    Some(picked) => self.dispatch_plugin_dialog_action(
                        id,
                        "pick".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::Text(picked)),
                    ),
                    None => Task::none(),
                }
            }
            PluginDialogMsg::FileTextChange(id, val) => {
                if let Some(state) = &mut self.plugins.plugin_dialog_state {
                    state.file_values.insert(id.clone(), val.clone());
                    return self.dispatch_plugin_dialog_action(
                        id,
                        "change".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::FilePath(val)),
                    );
                }
                Task::none()
            }
            PluginDialogMsg::ButtonClick(id, action) => {
                let tab_idx = self.dialog_target_tab_index();
                let action_for_event = action.clone().unwrap_or_else(|| "click".to_string());
                let (action_resp, panel_updates, dialog_meta) =
                    if let Some(state) = &self.plugins.plugin_dialog_state {
                        let current_values = state.collect_response_map();
                        let dialog_title = state.def.title.clone();
                        let owner_plugin_id = state.plugin_id.clone();
                        let owner_command_id = state.command_id;
                        let event = ocs_plugin_api::dialog::DialogEvent {
                            control_id: id.clone(),
                            action: action_for_event,
                            value: None,
                            current_values: current_values.clone(),
                        };
                        if let Some(cmd) = self
                            .tabs
                            .get_mut(tab_idx)
                            .and_then(|t| t.active_cmd.as_mut())
                        {
                            let resp = cmd.dialog_command_mut().map_or(
                        ocs_plugin_api::dialog::DialogActionResponse::None,
                        |c| c.on_dialog_action(event),
                    );
                            let updates = cmd.plugin_command_mut().map_or(Vec::new(), |c| c.take_pending_panel_updates());
                            (
                                Some(resp),
                                updates,
                                Some((
                                    dialog_title,
                                    owner_plugin_id,
                                    owner_command_id,
                                    current_values,
                                )),
                            )
                        } else {
                            (
                                None,
                                Vec::new(),
                                Some((
                                    dialog_title,
                                    owner_plugin_id,
                                    owner_command_id,
                                    current_values,
                                )),
                            )
                        }
                    } else {
                        (None, Vec::new(), None)
                    };

                let had_pending_updates = !panel_updates.is_empty();
                self.apply_panel_or_dialog_updates(panel_updates);

                match action_resp {
                    Some(ocs_plugin_api::dialog::DialogActionResponse::UpdateValues(values)) => {
                        if let Some(state) = &mut self.plugins.plugin_dialog_state {
                            state.update_values(values);
                        }
                        return Task::none();
                    }
                    Some(ocs_plugin_api::dialog::DialogActionResponse::ReplaceDialog(new_def)) => {
                        if let Some(state) = &mut self.plugins.plugin_dialog_state {
                            let tab_id = state.tab_id;
                            let plugin_id = state.plugin_id.clone();
                            let command_id = state.command_id;
                            *state =
                                crate::ui::window::plugin_dialog::PluginDialogState::new(*new_def)
                                    .with_owner(tab_id, plugin_id, command_id);
                        }
                        return Task::none();
                    }
                    Some(ocs_plugin_api::dialog::DialogActionResponse::Submit) => {
                        return self.on_plugin_dialog_submit();
                    }
                    Some(ocs_plugin_api::dialog::DialogActionResponse::Close) => {
                        return self.on_plugin_dialog_cancel();
                    }
                    Some(ocs_plugin_api::dialog::DialogActionResponse::None) | None => {
                        if had_pending_updates {
                            return Task::none();
                        }
                    }
                }

                // Fall back to the panel button click path when on_dialog_action returns None.
                let action_str = action.unwrap_or_default();
                let lower = action_str.to_ascii_lowercase();
                if lower == "close" || lower == "hide" {
                    return self.on_plugin_dialog_cancel();
                } else if lower == "clear" {
                    if let Some(state) = &mut self.plugins.plugin_dialog_state {
                        for rows in state.table_values.values_mut() {
                            rows.clear();
                        }
                    }
                    if let Some((dialog_title, owner_plugin_id, owner_command_id, current_values)) =
                        &dialog_meta
                    {
                        crate::plugin::v4_support::publish_panel_action_to_plugin(
                            owner_plugin_id.as_deref(),
                            *owner_command_id,
                            dialog_title.clone(),
                            id,
                            "clear".to_string(),
                            Some(ocs_plugin_api::dialog::DialogValue::Fields(
                                current_values.clone(),
                            )),
                        );
                    }
                    return Task::none();
                } else if lower == "reset" {
                    if let Some(state) = &mut self.plugins.plugin_dialog_state {
                        state.reset_values();
                    }
                    if let Some((dialog_title, owner_plugin_id, owner_command_id, current_values)) =
                        &dialog_meta
                    {
                        crate::plugin::v4_support::publish_panel_action_to_plugin(
                            owner_plugin_id.as_deref(),
                            *owner_command_id,
                            dialog_title.clone(),
                            id,
                            "reset".to_string(),
                            Some(ocs_plugin_api::dialog::DialogValue::Fields(
                                current_values.clone(),
                            )),
                        );
                    }
                    return Task::none();
                }

                // A button whose action names a command runs it, as panel
                // buttons do; a plain button is a click event for the plugin.
                if !action_str.is_empty() {
                    return self.dispatch_command(&action_str);
                }
                if let Some((dialog_title, owner_plugin_id, owner_command_id, current_values)) =
                    &dialog_meta
                {
                    crate::plugin::v4_support::publish_panel_action_to_plugin(
                        owner_plugin_id.as_deref(),
                        *owner_command_id,
                        dialog_title.clone(),
                        id,
                        "click".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::Fields(
                            current_values.clone(),
                        )),
                    );
                }
                Task::none()
            }
            PluginDialogMsg::ControlEvent(id, action, val) => {
                self.dispatch_plugin_dialog_action(id, action, val)
            }
            PluginDialogMsg::Submit => self.on_plugin_dialog_submit(),
            PluginDialogMsg::Cancel => self.on_plugin_dialog_cancel(),
        }
    }
}
