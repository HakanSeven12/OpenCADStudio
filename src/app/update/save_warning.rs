//! How the application handles `SaveWarningMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::SaveWarningMsg;

impl OpenCADStudio {
    pub(super) fn update_save_warning(&mut self, msg: SaveWarningMsg) -> Task<Message> {
        match msg {
            SaveWarningMsg::AecDropSameVersion => self.on_aec_drop_same_version(),
            SaveWarningMsg::AecDropProceed => self.on_aec_drop_proceed(),
            SaveWarningMsg::AecDropBack => {
                self.active_modal = Some(crate::app::ModalKind::SaveDialog);
                Task::none()
            }
            SaveWarningMsg::ConversionLossProceed => self.on_conversion_loss_proceed(),
            SaveWarningMsg::IfccadAlphaProceed => self.on_ifccad_alpha_proceed(),
            SaveWarningMsg::ConversionLossBack => {
                self.active_modal = None;
                self.pending.pending_conversion_save = None;
                self.save_warnings.conversion_losses.clear();
                Task::none()
            }
        }
    }
}
