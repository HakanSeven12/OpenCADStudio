//! How the application handles `OverkillMsg`, the messages of `crate::ui::window::overkill`.

use super::*;
use crate::ui::window::overkill::OverkillMsg;

impl OpenCADStudio {
    pub(super) fn update_overkill(&mut self, msg: OverkillMsg) -> Task<Message> {
        match msg {
            OverkillMsg::SettingsChanged(settings) => {
                if let Some(state) = &mut self.dialogs.overkill_dialog {
                    state.settings = settings;
                }
                Task::none()
            }
            OverkillMsg::ToleranceChanged(value) => {
                if let Some(state) = &mut self.dialogs.overkill_dialog {
                    state.tolerance = value;
                }
                Task::none()
            }
            OverkillMsg::Ok => {
                let Some(settings) = self.dialogs.overkill_dialog.take().and_then(|s| s.parsed()) else {
                    return Task::none();
                };
                self.close_active_modal();
                self.dispatch_command(&settings.apply_command())
            }
        }
    }
}
