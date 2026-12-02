//! How the application handles `PolarCustomMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::PolarCustomMsg;

impl OpenCADStudio {
    pub(super) fn update_polar_custom(&mut self, msg: PolarCustomMsg) -> Task<Message> {
        match msg {
            PolarCustomMsg::Input(s) => {
                self.status_ui.polar_custom_input = s;
                Task::none()
            }
            PolarCustomMsg::SubmitPolarCustom => {
                // Accept any positive angle up to a full turn; ignore garbage.
                if let Ok(v) = self.status_ui.polar_custom_input.trim().parse::<f32>() {
                    if v > 0.0 && v <= 360.0 {
                        self.prefs.polar_increment_deg = v;
                        self.prefs.polar = true;
                        self.drafting_settings.ortho_mode = false;
                    }
                }
                self.status_ui.polar_custom_input.clear();
                self.status_ui.polar_popup_open = false;
                Task::none()
            }
        }
    }
}
