//! How the application handles `ToleranceDialogMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ToleranceDialogMsg;

impl OpenCADStudio {
    pub(super) fn update_tolerance_dialog(&mut self, msg: ToleranceDialogMsg) -> Task<Message> {
        match msg {
            ToleranceDialogMsg::Field(field) => {
                if let Some(state) = self.dialogs.geometric_tolerance.as_mut() {
                    state.apply_field(field);
                }
                Task::none()
            }
            ToleranceDialogMsg::Toggle(toggle) => {
                if let Some(state) = self.dialogs.geometric_tolerance.as_mut() {
                    state.apply_toggle(toggle);
                }
                Task::none()
            }
            ToleranceDialogMsg::Apply => {
                self.apply_tolerance_dialog_edit();
                Task::none()
            }
            ToleranceDialogMsg::Ok => {
                let editing = self
                    .dialogs.geometric_tolerance
                    .as_ref()
                    .and_then(|state| state.editing)
                    .is_some();
                if editing {
                    if self.apply_tolerance_dialog_edit() {
                        self.dialogs.geometric_tolerance = None;
                        self.active_modal = None;
                        self.reset_modal_geometry();
                    }
                } else {
                    self.begin_tolerance_placement();
                    self.reset_modal_geometry();
                }
                Task::none()
            }
        }
    }
}
