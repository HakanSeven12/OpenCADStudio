//! How the application handles `UnsavedDialogMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::UnsavedDialogMsg;

impl OpenCADStudio {
    pub(super) fn update_unsaved_dialog(&mut self, msg: UnsavedDialogMsg) -> Task<Message> {
        match msg {
            // ── Unsaved-changes dialog ────────────────────────────────────
            UnsavedDialogMsg::Cancel => {
                self.pending.pending_close = None;
                self.pending.pending_tab_closes.clear();
                self.close_unsaved_dialog_window()
            }
            UnsavedDialogMsg::Discard => self.on_unsaved_dialog_discard(),
            UnsavedDialogMsg::Save => self.on_unsaved_dialog_save(),
        }
    }
}
