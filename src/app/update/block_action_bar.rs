//! How the application handles `BlockActionBarMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::BlockActionBarMsg;

impl OpenCADStudio {
    pub(super) fn update_block_action_bar(&mut self, msg: BlockActionBarMsg) -> Task<Message> {
        match msg {
            BlockActionBarMsg::Select(handle) => self.handle_action_bar(handle, false),
            BlockActionBarMsg::Edit(handle) => self.handle_action_bar(handle, true),
            BlockActionBarMsg::Move(handle, offset) => {
                self.move_action_bar(handle, offset);
                Task::none()
            }
            BlockActionBarMsg::Hide(handle) => {
                let i = self.active_tab;
                if self.action_bar_error().is_none()
                    && self.tabs[i].active_cmd.is_none()
                    && self.tabs[i]
                        .active_block_edit_session()
                        .is_some_and(|session| {
                            crate::scene::block_action_bars::groups(
                                &self.tabs[i].scene.session.document,
                                session.br_handle,
                            )
                            .iter()
                            .any(|group| group.parameter == handle)
                        })
                {
                    self.tabs[i].action_bars.hidden.insert(handle);
                }
                Task::none()
            }
        }
    }
}
