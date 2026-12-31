//! The Customize window's Properties page: what Quick Properties and the
//! tooltip show of each kind of object.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::object_props as props;
use crate::ui::message::Message;
use crate::ui::window::cui_editor::object_props::PropsEdit;
use crate::ui::window::cui_editor::Msg;

impl OpenCADStudio {
    /// The Properties page's messages, on the working copy. `Err` gives back
    /// a message it does not handle.
    pub(super) fn update_cui_object_props(&mut self, msg: Msg) -> Result<Task<Message>, Box<Msg>> {
        let edit = match msg {
            Msg::ObjectProps(edit) => edit,
            Msg::Revert => PropsEdit::Revert,
            msg => return Err(Box::new(msg)),
        };
        let Some(state) = self.cui_editor.as_mut() else {
            return Ok(Task::none());
        };
        if let PropsEdit::Select(kind) = edit {
            state.object_props.kind = kind;
            return Ok(iced::widget::operation::scroll_to(
                iced::widget::Id::new(crate::ui::window::cui_editor::object_props::TABLE_ID),
                iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
            ));
        }
        let kind = state.object_props.kind.clone();
        let below = self.cui.below_user().clone();
        self.edit_toolboxes(|files, resolved| {
            let user = files.user;
            match edit {
                PropsEdit::Set(which, id, on) => {
                    props::set(user, resolved, &below, which, &kind, &id, on);
                }
                PropsEdit::Copy(from) => props::copy(user, resolved, &below, from, &kind),
                PropsEdit::LeaveOut(out) => props::leave_out(user, resolved, &below, &kind, out),
                PropsEdit::Revert => props::revert(user, resolved, &below, &kind),
                PropsEdit::Select(_) => {}
            }
            Ok(())
        });
        Ok(Task::none())
    }
}
