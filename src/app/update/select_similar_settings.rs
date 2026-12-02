//! How the application handles `SelectSimilarSettingsMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::SelectSimilarSettingsMsg;

impl OpenCADStudio {
    pub(super) fn update_select_similar_settings(&mut self, msg: SelectSimilarSettingsMsg) -> Task<Message> {
        match msg {
            SelectSimilarSettingsMsg::Toggle(bit) => {
                if let Some(mode) = self.dialogs.select_similar_settings.as_mut() {
                    *mode ^= bit;
                }
                Task::none()
            }
            SelectSimilarSettingsMsg::Ok => {
                if let Some(mode) = self.dialogs.select_similar_settings {
                    self.prefs.select_similar_mode = mode;
                    self.persist_settings_if_changed();
                }
                self.close_active_modal();
                Task::none()
            }
        }
    }
}
