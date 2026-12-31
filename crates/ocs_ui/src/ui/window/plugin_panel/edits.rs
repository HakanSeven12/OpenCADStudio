//! What an edit in a dock panel changes, and what its plugin hears of it.

use super::*;

/// What a panel edit tells the plugin that owns the panel.
pub struct PanelEvent {
    pub panel: String,
    pub control: String,
    pub action: &'static str,
    pub value: Option<DialogValue>,
}

/// Applies a message that only edits a dock panel's values. Answers the
/// event to send the panel's plugin, if any, or hands the message back when
/// it needs the application.
pub fn edit_panels(
    panels: &mut std::collections::BTreeMap<String, PluginPanelState>,
    msg: PluginPanelMsg,
) -> Result<Option<PanelEvent>, PluginPanelMsg> {
    if !typing::goes_on_typing(&msg) {
        panels.values_mut().for_each(PluginPanelState::end_typing);
    }
    match msg {
        PluginPanelMsg::TextChange(panel_id, control_id, val) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.enter_text(&control_id, val.clone());
            }
            event(panel_id, control_id, "change", Some(DialogValue::Text(val)))
        }
        PluginPanelMsg::Submit(panel_id, control_id) => {
            // The keys before it went out as `change` one by one.
            let value = panels.get(&panel_id).and_then(|panel| {
                let text = panel.text_values.get(&control_id).cloned().map(DialogValue::Text);
                let path = || panel.file_values.get(&control_id).cloned().map(DialogValue::FilePath);
                text.or_else(path)
            });
            event(panel_id, control_id, SUBMIT, value)
        }
        PluginPanelMsg::BoolToggle(panel_id, control_id, checked) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                // Opening a popup closes the panel's other ones.
                if checked {
                    for other in crate::ui::window::plugin_dialog::popup_ids(&panel.def.controls) {
                        if other != control_id {
                            panel.bool_values.insert(other, false);
                        }
                    }
                }
                panel.bool_values.insert(control_id.clone(), checked);
            }
            event(panel_id, control_id, "change", Some(DialogValue::Bool(checked)))
        }
        PluginPanelMsg::RowPart(panel_id, control_id, action) => event(panel_id, control_id, action, None),
        PluginPanelMsg::Pointer(panel_id, control_id, action, points) => event(
            panel_id,
            control_id,
            action,
            Some(DialogValue::PreviewPoints(points)),
        ),
        PluginPanelMsg::ChoiceSelect(panel_id, control_id, index, text) => {
            let panel = panels.get_mut(&panel_id);
            let text = if text.is_empty() {
                panel
                    .as_ref()
                    .map(|p| p.choice_option_text(&control_id, index))
                    .unwrap_or_default()
            } else {
                text
            };
            if let Some(panel) = panel {
                panel.choice_values.insert(control_id.clone(), index);
            }
            event(panel_id, control_id, "change", Some(DialogValue::Choice { index, text }))
        }
        PluginPanelMsg::TextAreaAction(panel_id, control_id, action) => {
            let Some(panel) = panels.get_mut(&panel_id) else {
                return Ok(None);
            };
            let Some(text) = panel.text_areas.perform(&control_id, action) else {
                return Ok(None);
            };
            panel.enter_text(&control_id, text.clone());
            event(panel_id, control_id, "change", Some(DialogValue::Text(text)))
        }
        PluginPanelMsg::CadColorToggle(panel_id, control_id) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.host_pickers.toggle_color(&control_id);
            }
            Ok(None)
        }
        PluginPanelMsg::CadColorPick(panel_id, control_id, color) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.host_pickers.close_color();
                panel
                    .text_values
                    .insert(control_id.clone(), color.to_string());
            }
            event(
                panel_id,
                control_id,
                "change",
                Some(DialogValue::CadColor(color)),
            )
        }
        PluginPanelMsg::SliderChange(panel_id, control_id, val) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.enter_text(&control_id, val.to_string());
            }
            event(panel_id, control_id, "change", Some(DialogValue::Number(val)))
        }
        PluginPanelMsg::SectionToggle(panel_id, section_id) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                if !panel.collapsed_sections.remove(&section_id) {
                    panel.collapsed_sections.insert(section_id);
                }
            }
            Ok(None)
        }
        PluginPanelMsg::FilePicked(panel_id, control_id, path) => {
            let Some(path) = path else {
                return Ok(None);
            };
            let path = path.to_string_lossy().to_string();
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.file_values.insert(control_id.clone(), path.clone());
            }
            event(panel_id, control_id, "file_picked", Some(DialogValue::FilePath(path)))
        }
        PluginPanelMsg::FileTextChange(panel_id, control_id, val) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.enter_path(&control_id, val.clone());
            }
            event(panel_id, control_id, "change", Some(DialogValue::FilePath(val)))
        }
        other => edit_table(panels, other),
    }
}

/// The edits of a panel's tables, answered as [`edit_panels`] answers.
fn edit_table(
    panels: &mut std::collections::BTreeMap<String, PluginPanelState>,
    msg: PluginPanelMsg,
) -> Result<Option<PanelEvent>, PluginPanelMsg> {
    match msg {
        PluginPanelMsg::TableSort(panel_id, table_id, column) => {
            if let Some(panel) = panels.get_mut(&panel_id) {
                panel.table_sorts.toggle(&table_id, column);
            }
            Ok(None)
        }
        PluginPanelMsg::TableCellChange(panel_id, table_id, row, col, val) => {
            let mut rows_now = Vec::new();
            if let Some(rows) = panels
                .get_mut(&panel_id)
                .and_then(|panel| panel.table_values.get_mut(&table_id))
            {
                if let Some(cell) = rows.get_mut(row).and_then(|r| r.get_mut(col)) {
                    *cell = val;
                }
                rows_now = rows.clone();
            }
            event(panel_id, table_id, "cell_change", Some(DialogValue::Table(rows_now)))
        }
        PluginPanelMsg::TableFillColumn(panel_id, table_id, row, col) => {
            let mut rows_now = Vec::new();
            if let Some(rows) = panels
                .get_mut(&panel_id)
                .and_then(|panel| panel.table_values.get_mut(&table_id))
            {
                fill_table_column(rows, row, col);
                rows_now = rows.clone();
            }
            event(panel_id, table_id, "cell_change", Some(DialogValue::Table(rows_now)))
        }
        PluginPanelMsg::TableAddRow(panel_id, table_id) => {
            let mut rows_now = Vec::new();
            if let Some(panel) = panels.get_mut(&panel_id) {
                let col_count = table_columns(&panel.def.controls, &table_id).unwrap_or(2);
                let rows = panel.table_values.entry(table_id.clone()).or_default();
                rows.push(vec![String::new(); col_count]);
                rows_now = rows.clone();
            }
            event(panel_id, table_id, "add_row", Some(DialogValue::Table(rows_now)))
        }
        PluginPanelMsg::TableRemoveRow(panel_id, table_id, row_idx) => {
            let mut rows_now = Vec::new();
            if let Some(rows) = panels
                .get_mut(&panel_id)
                .and_then(|panel| panel.table_values.get_mut(&table_id))
            {
                if row_idx < rows.len() {
                    rows.remove(row_idx);
                }
                rows_now = rows.clone();
            }
            event(panel_id, table_id, "remove_row", Some(DialogValue::Table(rows_now)))
        }
        PluginPanelMsg::HostTableCellDraft(panel_id, table_id, row, column, val) => {
            // Host-local draft state only: the draft never reaches the
            // plugin, and only Enter commits it.
            if let Some(panel) = panels.get_mut(&panel_id) {
                if let Some(table) = panel.host_tables.get_mut(&table_id) {
                    table.drafts.insert(format!("{row}:{column}"), val);
                }
            }
            Ok(None)
        }
        PluginPanelMsg::HostTableCellCommit(panel_id, table_id, row, column) => {
            // The draft is kept: the application reads it when it runs the
            // commit (the host's write or the owner's `table_edit`
            // action) and clears it afterwards.
            Err(PluginPanelMsg::HostTableCellCommit(
                panel_id,
                table_id,
                row,
                column,
            ))
        }
        PluginPanelMsg::HostTableRowClick(panel_id, table_id, row) => {
            Err(PluginPanelMsg::HostTableRowClick(panel_id, table_id, row))
        }
        PluginPanelMsg::HostTableExpand(panel_id, table_id, row) => {
            Err(PluginPanelMsg::HostTableExpand(panel_id, table_id, row))
        }
        PluginPanelMsg::HostTableFetchNext(panel_id, table_id) => {
            Err(PluginPanelMsg::HostTableFetchNext(panel_id, table_id))
        }
        other => Err(other),
    }
}

fn event(
    panel: String,
    control: String,
    action: &'static str,
    value: Option<DialogValue>,
) -> Result<Option<PanelEvent>, PluginPanelMsg> {
    Ok(Some(PanelEvent {
        panel,
        control,
        action,
        value,
    }))
}

/// How many columns the table `target` has, searched through nested rows,
/// columns and field groups.
fn table_columns(controls: &[DialogControl], target: &str) -> Option<usize> {
    controls.iter().find_map(|control| match control {
        DialogControl::Table { id, headers, .. } | DialogControl::TypedTable { id, headers, .. }
            if id == target =>
        {
            Some(headers.len())
        }
        DialogControl::Fields { controls, .. }
        | DialogControl::Row { controls, .. }
        | DialogControl::Column { controls, .. }
        | DialogControl::Sized { controls, .. }
        | DialogControl::Scroll { controls, .. }
        | DialogControl::Tabs {
            pages: controls, ..
        }
        | DialogControl::Popup { controls, .. } => table_columns(controls, target),
        _ => None,
    })
}
