//! How the application handles `PluginPanelMsg`, the messages of `crate::ui::window::plugin_panel`.

use super::*;
use crate::ui::window::plugin_panel::PluginPanelMsg;

impl OpenCADStudio {
    pub(super) fn update_plugin_panel(&mut self, msg: PluginPanelMsg) -> Task<Message> {
        match msg {
            PluginPanelMsg::ButtonClick(panel_id, control_id, action) => {
                let action_str = action.unwrap_or_default();
                let lower = action_str.to_ascii_lowercase();

                // 1. Built-in keywords
                if lower == "close" || lower == "hide" {
                    if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                        panel.visible = false;
                    }
                    return Task::none();
                } else if lower == "clear" {
                    if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                        for rows in panel.table_values.values_mut() {
                            rows.clear();
                        }
                    }
                    crate::plugin::v4_support::publish_panel_action(
                        panel_id,
                        control_id,
                        "clear".to_string(),
                        None,
                    );
                    return Task::none();
                } else if lower == "reset" {
                    if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                        let def = panel.def.clone();
                        let owner = panel.owner_plugin_id.clone();
                        *panel = crate::ui::window::plugin_panel::PluginPanelState::from_def(def);
                        panel.owner_plugin_id = owner;
                    }
                    crate::plugin::v4_support::publish_panel_action(
                        panel_id,
                        control_id,
                        "reset".to_string(),
                        None,
                    );
                    return Task::none();
                }

                // 2. Direct CAD command
                if !action_str.is_empty() {
                    return self.dispatch_command(&action_str);
                }

                // 3. Otherwise broadcast as a button click event to plugin
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    control_id,
                    "click".to_string(),
                    None,
                );
                Task::none()
            }
            PluginPanelMsg::TextChange(panel_id, control_id, val) => {
                if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                    panel.text_values.insert(control_id.clone(), val.clone());
                }
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    control_id,
                    "change".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::Text(val)),
                );
                Task::none()
            }
            PluginPanelMsg::BoolToggle(panel_id, control_id, checked) => {
                if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                    panel.bool_values.insert(control_id.clone(), checked);
                }
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    control_id,
                    "change".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::Bool(checked)),
                );
                Task::none()
            }
            PluginPanelMsg::ChoiceSelect(panel_id, control_id, index, text) => {
                let choice_text = if !text.is_empty() {
                    text
                } else {
                    self.plugin_panels
                        .get(&panel_id)
                        .map(|p| p.choice_option_text(&control_id, index))
                        .unwrap_or_default()
                };
                if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                    panel.choice_values.insert(control_id.clone(), index);
                }
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    control_id,
                    "change".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::Choice {
                        index,
                        text: choice_text,
                    }),
                );
                Task::none()
            }
            PluginPanelMsg::SectionToggle(panel_id, section_id) => {
                if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                    if panel.collapsed_sections.contains(&section_id) {
                        panel.collapsed_sections.remove(&section_id);
                    } else {
                        panel.collapsed_sections.insert(section_id);
                    }
                }
                Task::none()
            }
            PluginPanelMsg::TableCellChange(panel_id, table_id, row, col, val) => {
                let mut current_rows = Vec::new();
                if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                    if let Some(rows) = panel.table_values.get_mut(&table_id) {
                        if let Some(r) = rows.get_mut(row) {
                            if let Some(c) = r.get_mut(col) {
                                *c = val.clone();
                            }
                        }
                        current_rows = rows.clone();
                    }
                }
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    table_id,
                    "cell_change".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::Table(current_rows)),
                );
                Task::none()
            }
            PluginPanelMsg::TableAddRow(panel_id, table_id) => {
                let mut current_rows = Vec::new();
                if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                    fn find_table_cols(
                        ctrls: &[ocs_plugin_api::dialog::DialogControl],
                        target: &str,
                    ) -> Option<usize> {
                        for c in ctrls {
                            match c {
                                ocs_plugin_api::dialog::DialogControl::Table {
                                    id,
                                    headers,
                                    ..
                                } if id == target => {
                                    return Some(headers.len());
                                }
                                ocs_plugin_api::dialog::DialogControl::Fields {
                                    controls, ..
                                }
                                | ocs_plugin_api::dialog::DialogControl::Row { controls, .. }
                                | ocs_plugin_api::dialog::DialogControl::Column {
                                    controls, ..
                                } => {
                                    if let Some(res) = find_table_cols(controls, target) {
                                        return Some(res);
                                    }
                                }
                                _ => {}
                            }
                        }
                        None
                    }
                    let col_count = find_table_cols(&panel.def.controls, &table_id).unwrap_or(2);
                    let rows = panel.table_values.entry(table_id.clone()).or_default();
                    rows.push(vec![String::new(); col_count]);
                    current_rows = rows.clone();
                }
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    table_id,
                    "add_row".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::Table(current_rows)),
                );
                Task::none()
            }
            PluginPanelMsg::TableRemoveRow(panel_id, table_id, row_idx) => {
                let mut current_rows = Vec::new();
                if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                    if let Some(rows) = panel.table_values.get_mut(&table_id) {
                        if row_idx < rows.len() {
                            rows.remove(row_idx);
                        }
                        current_rows = rows.clone();
                    }
                }
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    table_id,
                    "remove_row".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::Table(current_rows)),
                );
                Task::none()
            }
            PluginPanelMsg::FilePick(panel_id, control_id) => {
                use crate::ui::window::plugin_dialog::{pick_path, pick_target, PickTarget};
                // A panel's file field opens files without a filter, as
                // before; its folder field the folder dialog.
                let panel = self.plugin_panels.get(&panel_id);
                let folder = panel.is_some_and(|p| {
                    pick_target(&p.def.controls, &control_id) == Some(PickTarget::Folder)
                });
                let target = if folder {
                    PickTarget::Folder
                } else {
                    PickTarget::File {
                        save: false,
                        extensions: Vec::new(),
                    }
                };
                let start = panel
                    .and_then(|p| p.file_values.get(&control_id))
                    .map(std::path::PathBuf::from);
                let pid = panel_id.clone();
                let cid = control_id.clone();
                iced::Task::perform(pick_path(target, start), move |path| {
                    Message::PluginPanel(PluginPanelMsg::FilePicked(pid, cid, path))
                })
            }
            PluginPanelMsg::Date(panel_id, control_id, msg) => {
                let Some(panel) = self.plugin_panels.get_mut(&panel_id) else {
                    return Task::none();
                };
                if msg == crate::ui::window::date_field::DateMsg::Close
                    && panel
                        .open_calendar
                        .as_ref()
                        .is_some_and(|(o, _, _)| *o == control_id)
                {
                    self.calendar_dismissed = Some(iced::time::Instant::now());
                }
                let Some(panel) = self.plugin_panels.get_mut(&panel_id) else {
                    return Task::none();
                };
                let controls = panel.def.controls.clone();
                if let Some(picked) = crate::ui::window::date_field::step(
                    &mut panel.open_calendar,
                    &mut panel.text_values,
                    &controls,
                    &control_id,
                    msg,
                ) {
                    crate::plugin::v4_support::publish_panel_action(
                        panel_id,
                        control_id,
                        "pick".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::Text(picked)),
                    );
                }
                Task::none()
            }
            PluginPanelMsg::FilePicked(panel_id, control_id, path) => {
                if let Some(p) = path {
                    let s = p.to_string_lossy().to_string();
                    if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                        panel.file_values.insert(control_id.clone(), s.clone());
                    }
                    crate::plugin::v4_support::publish_panel_action(
                        panel_id,
                        control_id,
                        "file_picked".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::FilePath(s)),
                    );
                }
                Task::none()
            }
            PluginPanelMsg::FileTextChange(panel_id, control_id, val) => {
                if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                    panel.file_values.insert(control_id.clone(), val.clone());
                }
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    control_id,
                    "change".to_string(),
                    Some(ocs_plugin_api::dialog::DialogValue::FilePath(val)),
                );
                Task::none()
            }
        }
    }
}
