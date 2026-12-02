//! How the application handles `ExternalChangeMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ExternalChangeMsg;

impl OpenCADStudio {
    pub(super) fn update_external_change(&mut self, msg: ExternalChangeMsg) -> Task<Message> {
        match msg {
            #[cfg(not(target_arch = "wasm32"))]
            ExternalChangeMsg::Reload => self.on_external_change_reload(),
            #[cfg(not(target_arch = "wasm32"))]
            ExternalChangeMsg::SaveAs => self.on_external_change_save_as(),
            #[cfg(not(target_arch = "wasm32"))]
            ExternalChangeMsg::Overwrite => self.on_external_change_overwrite(),
            #[cfg(not(target_arch = "wasm32"))]
            ExternalChangeMsg::Cancel => {
                self.close_active_modal();
                Task::none()
            }
        }
    }
}
