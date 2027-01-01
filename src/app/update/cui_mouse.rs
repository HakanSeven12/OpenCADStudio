//! The Customize window's Mouse page: picking a row, giving a double-click
//! or a mouse button its command, and putting it back.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::edit::EditError;
use crate::ui::cui::{edit_workspace, mouse};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::mouse::{self as page, MouseEdit, Place, OTHER};
use crate::ui::window::cui_editor::{tools, tree, Dialog, Msg, ToolDraft, TreeTarget};

impl OpenCADStudio {
    /// The Mouse page's messages, on the working copy. `Err` gives back a
    /// message it does not handle.
    pub(super) fn update_cui_mouse(&mut self, msg: Msg) -> Result<Task<Message>, Box<Msg>> {
        let picked = self.cui_editor.as_ref().and_then(|s| s.mouse_pick.clone());
        match msg {
            Msg::Node(_) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.mouse_pick = None;
                }
                return Err(Box::new(msg));
            }
            Msg::Mouse(MouseEdit::Select(target)) => {
                self.pick_mouse_row(target);
                return Ok(self.reveal_tool());
            }
            Msg::Mouse(edit) => self.mouse_edit(edit),
            Msg::Delete => {
                // As the row's menu: what OCS has stays, without a command.
                if let Some(target) = picked {
                    let own = matches!(&target, TreeTarget::DoubleClick(id)
                        if self.cui.main().double_click(id).is_none());
                    self.mouse_edit(if own {
                        MouseEdit::Remove(target)
                    } else {
                        MouseEdit::Clear(target)
                    });
                }
            }
            Msg::Revert => {
                if let Some(target) = picked {
                    self.mouse_edit(MouseEdit::Revert(target));
                }
            }
            msg => return Err(Box::new(msg)),
        }
        Ok(Task::none())
    }

    /// Pick `target`, and show the node it is under.
    fn pick_mouse_row(&mut self, target: TreeTarget) {
        if let Some(state) = self.cui_editor.as_mut() {
            state.node = page::node_of(&target);
            state.mouse_pick = Some(target);
            state.command_pick = None;
            state.tools_pick = None;
        }
    }

    fn mouse_edit(&mut self, edit: MouseEdit) {
        match edit {
            MouseEdit::Select(target) => self.pick_mouse_row(target),
            MouseEdit::Clear(TreeTarget::DoubleClick(id)) => {
                self.edit_toolboxes(|files, resolved| {
                    mouse::set_double_click(files, resolved, &id, |action| action.command.clear())
                });
            }
            MouseEdit::Clear(TreeTarget::MouseButton(id, button)) => {
                self.edit_toolboxes(|files, resolved| {
                    mouse::set_mouse_button(files, resolved, &id, button, "")
                });
            }
            MouseEdit::Revert(TreeTarget::MouseButton(id, button)) => {
                self.edit_toolboxes(|files, _| {
                    mouse::revert_mouse_button(files.user, &id, button);
                    Ok(())
                });
            }
            MouseEdit::Revert(TreeTarget::DoubleClick(id))
                if self.cui.main().double_click(&id).is_some() =>
            {
                self.edit_toolboxes(|files, _| mouse::remove_double_click(files, &id));
            }
            MouseEdit::Remove(TreeTarget::DoubleClick(id)) => {
                // One that comes with OCS stays: it can do nothing.
                if self.cui.main().double_click(&id).is_some() {
                    return;
                }
                let done = self
                    .edit_toolboxes(|files, _| mouse::remove_double_click(files, &id))
                    .is_some();
                if let (true, Some(state)) = (done, self.cui_editor.as_mut()) {
                    state.mouse_pick = None;
                }
            }
            MouseEdit::Name(name) => {
                let pick = self.cui_editor.as_ref().and_then(|s| s.mouse_pick.clone());
                if let Some(TreeTarget::DoubleClick(id)) = pick {
                    self.edit_toolboxes(|files, resolved| {
                        mouse::set_double_click(files, resolved, &id, |action| action.name = name)
                    });
                }
            }
            MouseEdit::Kind(_) | MouseEdit::DxfName(_) | MouseEdit::NewName(_) => {
                self.mouse_dialog_edit(edit);
            }
            _ => {}
        }
    }

    /// A row on top of the dialog changed.
    fn mouse_dialog_edit(&mut self, edit: MouseEdit) {
        let Some(Dialog::Mouse {
            place: Place::DoubleClick {
                kind, name, other, ..
            },
            ..
        }) = self.cui_editor.as_mut().and_then(|s| s.dialog.as_mut())
        else {
            return;
        };
        match edit {
            MouseEdit::Kind(picked) => {
                *other = picked == OTHER;
                *kind = if *other { String::new() } else { picked };
            }
            MouseEdit::DxfName(text) => *kind = text,
            MouseEdit::NewName(text) => *name = text,
            _ => {}
        }
    }

    /// The dialog's OK: the place it was for gets the tool, and the name
    /// typed. `false` when something is still missing.
    pub(super) fn mouse_dialog_ok(&mut self, place: &Place, tool: Option<&ToolDraft>) -> bool {
        let Some(tool) = tool.filter(|tool| !tool.command.trim().is_empty()) else {
            return false;
        };
        let Some(target) = place.target() else {
            return false;
        };
        let name = match place {
            Place::DoubleClick { name, .. } => Some(name.clone()),
            Place::Button(..) | Place::Key(_) => None,
        };
        self.give_mouse_command(target, tool, name);
        true
    }

    /// Row `target` runs `draft` from now on, and is picked: a tool of the
    /// Command List by its command, a new one as a command of the user's.
    pub(super) fn give_mouse_command(
        &mut self,
        target: TreeTarget,
        draft: &ToolDraft,
        name: Option<String>,
    ) {
        if draft.command.trim().is_empty() {
            return;
        }
        let tool = draft.tool();
        let done = self.edit_toolboxes(|files, resolved| {
            let known = resolved
                .commands
                .iter()
                .find(|c| tools::command_draft(c) == *draft)
                .map(|c| c.id.clone());
            let command = match known {
                Some(id) => id,
                None => edit_workspace::command_for(files.user, resolved, &tool),
            };
            match &target {
                TreeTarget::DoubleClick(id) => {
                    mouse::set_double_click(files, resolved, id, |action| {
                        action.command = command;
                        if let Some(name) = name {
                            action.name = name;
                        }
                    })
                }
                TreeTarget::MouseButton(id, button) => {
                    mouse::set_mouse_button(files, resolved, id, *button, &command)
                }
                _ => Err(EditError::Missing),
            }
        });
        if done.is_some() {
            self.pick_mouse_row(target);
        }
    }

    /// The picked row of the Mouse page unfolded: its file's group, its node
    /// and its button group.
    pub(super) fn unfold_mouse_row(&mut self) {
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        let Some(target) = &state.mouse_pick else {
            return;
        };
        let (TreeTarget::DoubleClick(id) | TreeTarget::MouseButton(id, _)) = target else {
            return;
        };
        let node = page::node_of(target);
        let group = tree::file_of(&self.cui, node, id).unwrap_or_default();
        state.folded.remove(&tree::group_fold(group));
        state.folded.remove(&tree::node_fold(group, node));
        state.folded.remove(&page::button_fold(id));
    }
}
