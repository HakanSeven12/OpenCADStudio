//! How the application handles `GripMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::GripMsg;

impl OpenCADStudio {
    pub(super) fn update_grip(&mut self, msg: GripMsg) -> Task<Message> {
        match msg {
            GripMsg::DwellTick => {
                let i = self.active_tab;
                // Reuse the move-time logic — `p` is the last cursor
                // position the viewport saw, which is also what the
                // hover state was last set with.
                let p = self.tabs[i]
                    .scene
                    .selection
                    .borrow()
                    .input
                    .last_move_pos
                    .unwrap_or(self.cursor_pos);
                self.update_grip_hover(i, p);
                Task::none()
            }
            GripMsg::MenuPick(idx) => self.on_grip_menu_pick(idx),
            GripMsg::SizeChanged(size) => {
                self.theme.model_space.grip_size = size.clamp(1, 25);
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            GripMsg::ColorChanged(color) => {
                self.theme.model_space.grip_color = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            GripMsg::HotChanged(color) => {
                self.theme.model_space.grip_hot = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            GripMsg::HoverChanged(color) => {
                self.theme.model_space.grip_hover = color;
                self.sync_model_space_theme(false);
                self.persist_settings_if_changed();
                Task::none()
            }
            GripMsg::ObjectLimitChanged(limit) => {
                self.prefs.grip_object_limit = limit.clamp(0, 32767);
                self.persist_settings_if_changed();
                Task::none()
            }
        }
    }
}
