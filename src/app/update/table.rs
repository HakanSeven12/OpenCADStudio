//! How the application handles `TableMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::style::tablestyle::TableStyleMsg;
use crate::ui::messages::TableMsg;

impl OpenCADStudio {
    pub(super) fn update_table(&mut self, msg: TableMsg) -> Task<Message> {
        match msg {
            TableMsg::InsertStyle(value) => self.on_table_insert_style(value),
            TableMsg::InsertManageStyles => {
                let task = self.update(Message::TableStyle(TableStyleMsg::DialogOpen));
                self.table_style_manager.tablestyle_parent_table = true;
                task
            }
            TableMsg::InsertField(field) => self.on_table_insert_field(field),
            TableMsg::InsertApply => self.on_table_insert_apply(),
            TableMsg::CellsPaste(text) => {
                if let Some(text) = text {
                    self.paste_into_table_cells(&text);
                }
                Task::none()
            }
            TableMsg::RowPick(idx) => {
                if let Some(popup) = self.table_edit_ui.table_popup.take() {
                    self.apply_table_row(popup.insert_handle, idx);
                }
                Task::none()
            }
            // ── In-place MText editor ───────────────────────────────────
            TableMsg::EditorClick(point) => self.table_editor_click(point),
            TableMsg::ColorMore(field) => {
                self.table_style_dialog.ts_color_open = if self.table_style_dialog.ts_color_open == Some(field) {
                    None
                } else {
                    Some(field)
                };
                Task::none()
            }
        }
    }
}
