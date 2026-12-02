//! How the application handles `StyleRenameMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::StyleRenameMsg;

impl OpenCADStudio {
    pub(super) fn update_style_rename(&mut self, msg: StyleRenameMsg) -> Task<Message> {
        match msg {
            // ── Shared inline rename (all style managers) ─────────────────
            StyleRenameMsg::Start(crate::app::StyleKind::Text, name)
                if self.active_modal == Some(super::super::ModalKind::TextStyle) =>
            {
                if self.style_editor_blocked(crate::app::StyleKind::Text) {
                    return Task::none();
                }
                self.text_style_go_on(crate::ui::style::textstyle::Pending::Rename(name))
            }
            StyleRenameMsg::Start(kind, name) => {
                self.style_rename_start(kind, name);
                // Focus the freshly-shown rename field so the user can type
                // immediately after the double click.
                iced::widget::operation::focus(crate::ui::style::style_list::rename_input_id())
            }
            StyleRenameMsg::Edit(s) => {
                self.style_manager.style_rename_buf = s;
                Task::none()
            }
            StyleRenameMsg::Commit(kind) => {
                self.style_rename_commit(kind);
                Task::none()
            }
            StyleRenameMsg::Focus(focused) => {
                let typed = self
                    .style_manager.style_rename
                    .as_ref()
                    .is_some_and(|name| *name != self.style_manager.style_rename_buf);
                if typed && focused != Some(crate::ui::style::style_list::rename_input_id()) {
                    if let Some(kind) = self.style_manager.style_rename_kind {
                        self.style_rename_commit(kind);
                    }
                }
                Task::none()
            }
            StyleRenameMsg::Cancel => {
                self.style_rename_cancel();
                Task::none()
            }
        }
    }
}
