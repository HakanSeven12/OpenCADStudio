//! How the application handles `HistoryMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::HistoryMsg;

impl OpenCADStudio {
    pub(super) fn update_history(&mut self, msg: HistoryMsg) -> Task<Message> {
        match msg {
            HistoryMsg::Undo => {
                if self.table_edit_ui.table_cell_editor.is_some() {
                    self.mtext_undo();
                    return Task::none();
                }
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                // Mid-command Ctrl+Z: a drawing command steps itself back
                // (PLINE pops the last vertex) instead of the document undo
                // swallowing the whole in-progress object.
                let i = self.active_tab;
                let step = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|c| c.on_undo_step());
                if let Some(r) = step {
                    return self.apply_cmd_result(r);
                }
                self.undo_active_tab();
                Task::none()
            }
            HistoryMsg::Redo => {
                if self.table_edit_ui.table_cell_editor.is_some() {
                    self.mtext_redo();
                    return Task::none();
                }
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.redo_active_tab();
                Task::none()
            }
            HistoryMsg::UndoMany(steps) => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.ribbon.close_dropdown();
                self.undo_steps(steps);
                Task::none()
            }
            HistoryMsg::RedoMany(steps) => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.ribbon.close_dropdown();
                self.redo_steps(steps);
                Task::none()
            }
        }
    }
}
