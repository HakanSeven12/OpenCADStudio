//! How the application handles `PointStyleMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::PointStyleMsg;

impl OpenCADStudio {
    pub(super) fn update_point_style(&mut self, msg: PointStyleMsg) -> Task<Message> {
        match msg {
            PointStyleMsg::SetMode(mode) => {
                self.point_ui.point_style_keys_active = true;
                self.set_point_mode_bits(!0, mode);
                Task::none()
            }
            PointStyleMsg::SizeRelative(relative) => {
                self.point_ui.point_size_relative = relative;
                Task::none()
            }
            PointStyleMsg::SizeInput(s) => {
                // The size field keeps the arrows until a cell is picked again.
                self.point_ui.point_style_keys_active = false;
                self.point_ui.point_size_buf = s;
                Task::none()
            }
            PointStyleMsg::ApplySize => {
                self.validate_point_size_input();
                Task::none()
            }
            PointStyleMsg::Ok => {
                if self.commit_point_style_dialog() {
                    self.close_active_modal();
                }
                Task::none()
            }
        }
    }
}
