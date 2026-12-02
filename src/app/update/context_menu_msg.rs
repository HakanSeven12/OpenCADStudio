//! How the application handles `ContextMenuMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ContextMenuMsg;

impl OpenCADStudio {
    pub(super) fn update_context_menu_msg(&mut self, msg: ContextMenuMsg) -> Task<Message> {
        match msg {
            ContextMenuMsg::Pick(action) => self.on_context_menu_pick(action),
            ContextMenuMsg::SubmenuToggle(id) => self.on_context_menu_submenu_toggle(id),
            ContextMenuMsg::Navigate(nav) => self.on_context_menu_navigate(nav),
        }
    }
}
