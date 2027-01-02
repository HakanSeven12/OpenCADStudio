//! The Customize window's Command List: picking a file or toolbox,
//! renaming a toolbox, and the right-click menus' toolbox and tool edits
//! with their questions (see `ui::cui::edit_toolbox`).

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::edit_toolbox::{self, NewTool};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::{tools, Dialog, Msg, TitleFor, ToolDraft, TreeTarget};

impl OpenCADStudio {
    /// The command of the row picked in the tree, selected in the
    /// Command List and scrolled into view (nothing lit for a row that
    /// is no command).
    pub(super) fn reveal_tool(&mut self) -> Task<Message> {
        let id = self.picked_command_id();
        let Some(state) = self.cui_editor.as_mut() else {
            return Task::none();
        };
        let Some(id) = id else {
            state.command_shown = None;
            return Task::none();
        };
        // The window shows its working copy.
        let draft = state.draft.take();
        let cui = draft.as_ref().map_or(&self.cui, |draft| &draft.cui);
        let partials: Vec<String> = cui.partials().iter().map(|p| p.group.clone()).collect();
        let offset = tools::reveal(state, cui, &partials, &id);
        state.draft = draft;
        match offset {
            Some(y) => iced::widget::operation::scroll_to(
                iced::widget::Id::new(tools::LIST_ID),
                iced::widget::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(y),
                },
            ),
            None => Task::none(),
        }
    }

    /// The Command List's messages, on the working copy. `Err` gives
    /// back a message they do not handle.
    pub(super) fn update_cui_tools(&mut self, msg: Msg) -> Result<Task<Message>, Box<Msg>> {
        match msg {
            Msg::ToolboxDraft(text) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.toolbox_draft = Some(text);
                }
            }
            Msg::PickTools(target) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    // A file's Tabs or Panels: that page node, in its file.
                    if let TreeTarget::RibbonNode(node, _) = &target {
                        state.node = *node;
                    }
                    // A file's row of the tree: nothing else of it picked.
                    if matches!(
                        target,
                        TreeTarget::Group | TreeTarget::Partial(_) | TreeTarget::RibbonNode(..)
                    ) {
                        state.toolbar = None;
                        state.item = None;
                        state.menu = None;
                        state.qat_item = None;
                        state.ribbon_pick = None;
                        state.ws_pick = None;
                        state.mouse_pick = None;
                    }
                    state.lisp_pick = None;
                    state.toolbox_draft = None;
                    state.tools_pick = Some(target);
                    state.command_pick = None;
                    state.list = None;
                }
            }
            Msg::RenameToolbox(name, new) => {
                let below = self.cui.below_user().clone();
                if let Some(new) = self.edit_toolboxes(|files, resolved| {
                    edit_toolbox::rename_toolbox(files, &below, resolved, &name, &new)
                }) {
                    if let Some(state) = self.cui_editor.as_mut() {
                        if state.open_toolboxes.remove(&tools::box_key(&name)) {
                            state.open_toolboxes.insert(tools::box_key(&new));
                        }
                        state.tools_pick = Some(TreeTarget::Toolbox(new));
                        state.toolbox_draft = None;
                    }
                }
            }
            Msg::AppendToolbox(group) => {
                self.open_cui_dialog(Dialog::Title(TitleFor::Toolbox(group), String::new()));
            }
            Msg::NewToolIn(into, at) => self.open_cui_dialog(Dialog::NewTool {
                into,
                at,
                create: false,
                picked: None,
                draft: ToolDraft::default(),
            }),
            Msg::DeleteToolbox(name) => {
                let heading = crate::tr!("cui", "delete-toolbox");
                let dialog = if self.cui.resolved().toolbox_tools(&name).is_empty() {
                    Dialog::ConfirmToolbox(name)
                } else {
                    Dialog::Notice(heading, crate::tr!("cui", "toolbox-not-empty"))
                };
                self.open_cui_dialog(dialog);
            }
            Msg::DeleteTool(id) => {
                let heading = crate::tr!("cui", "delete-tool");
                let mut places = crate::ui::cui::command::places_of(self.cui.resolved(), &id);
                let keys = self.keys_of_command(&id);
                let keys = keys.iter().map(|key| {
                    let key = crate::ui::window::shortcuts::key_text(key);
                    format!("{}: {key}", crate::tr!("cui", "place-keyboard"))
                });
                places.extend(keys);
                let shipped = !self.cui.from_partial(&id)
                    && crate::ui::cui::edit_command::is_shipped(self.cui.base_commands(), &id);
                let dialog = if !places.is_empty() {
                    Dialog::Notice(
                        heading,
                        crate::tr!("cui", "tool-in-use", places = places.join(", ")),
                    )
                } else if shipped {
                    Dialog::Notice(heading, crate::tr!("cui", "tool-shipped"))
                } else {
                    Dialog::ConfirmTool(id)
                };
                self.open_cui_dialog(dialog);
            }
            Msg::DeleteAnswer(yes) => {
                let dialog = self.cui_editor.as_mut().and_then(|s| s.dialog.take());
                if !yes {
                    return Ok(Task::none());
                }
                match dialog {
                    Some(Dialog::ConfirmToolbox(name)) => {
                        let below = self.cui.below_user().clone();
                        if self
                            .edit_toolboxes(|files, resolved| {
                                edit_toolbox::delete_toolbox(files, &below, resolved, &name)
                            })
                            .is_some()
                        {
                            if let Some(state) = self.cui_editor.as_mut() {
                                state.tools_pick = None;
                            }
                        }
                    }
                    Some(Dialog::ConfirmTool(id)) => {
                        let base = self.cui.base_commands().to_vec();
                        if self
                            .edit_toolboxes(|files, resolved| {
                                edit_toolbox::delete_tool(files, &base, resolved, &id)
                            })
                            .is_some()
                        {
                            if let Some(state) = self.cui_editor.as_mut() {
                                state.command_pick = None;
                            }
                        }
                    }
                    Some(Dialog::ConfirmToolbar(alias, _)) => self.cui_delete_toolbar(&alias),
                    _ => {}
                }
            }
            msg => return Err(Box::new(msg)),
        }
        Ok(Task::none())
    }

    /// Open `dialog` in the window, the right-click menu closed.
    pub(super) fn open_cui_dialog(&mut self, dialog: Dialog) {
        if let Some(state) = self.cui_editor.as_mut() {
            state.tree_menu = None;
            state.list = None;
            state.dialog_at = iced::Vector::ZERO;
            state.dialog_grab = None;
            state.dialog = Some(dialog);
        }
    }

    /// The picked tool, dragged, let go on a toolbox (to its end) or on a
    /// tool (taking its place): it moves there, the toolbox unfolds and it
    /// stays picked. A dragged name of All commands is no tool: nothing.
    pub(super) fn cui_drop_tool(&mut self, dragged: &ToolDraft, target: TreeTarget) {
        let resolved = self.cui.resolved();
        let Some(id) = self
            .cui_editor
            .as_ref()
            .and_then(|s| s.command_pick.clone())
            .filter(|id| {
                resolved
                    .command(id)
                    .is_some_and(|c| tools::command_draft(c) == *dragged)
            })
        else {
            return;
        };
        let (to, at) = match target {
            TreeTarget::Toolbox(name) => (name, None),
            TreeTarget::Tool(other) => {
                if other.eq_ignore_ascii_case(&id) {
                    return;
                }
                let Some(group) = resolved.command(&other).map(|c| c.group.clone()) else {
                    return;
                };
                // Its place in the list as it is: before it when coming
                // from below, after it when coming from above.
                let at = resolved
                    .toolbox_tools(&group)
                    .iter()
                    .position(|c| c.id.eq_ignore_ascii_case(&other));
                (group, at)
            }
            _ => return,
        };
        let base = self.cui.base_commands().to_vec();
        let landed = self.edit_toolboxes(|files, resolved| {
            edit_toolbox::move_tool(files, &base, resolved, &id, &to, at)
        });
        if let (Some(landed), Some(state)) = (landed, self.cui_editor.as_mut()) {
            state.open_toolboxes.insert(tools::box_key(&to));
            state.command_pick = Some(landed);
            state.tools_pick = None;
        }
    }

    /// OK in "Add toolbox": the toolbox is made, unfolded and picked.
    pub(super) fn cui_add_toolbox(&mut self, group: Option<String>, name: &str) {
        let made = self.edit_toolboxes(|files, resolved| {
            edit_toolbox::append_toolbox(files, resolved, group.as_deref(), name)
        });
        if let (Some(name), Some(state)) = (made, self.cui_editor.as_mut()) {
            state.folded.remove(&tools::group_key(group.as_deref()));
            state.open_toolboxes.insert(tools::box_key(&name));
            state.tools_pick = Some(TreeTarget::Toolbox(name));
            state.command_pick = None;
        }
    }

    /// OK in "Add tool": the tool is made in its toolbox and picked.
    /// Answers whether it was (else the dialog stays, with the reason).
    pub(super) fn cui_add_new_tool(
        &mut self,
        into: &str,
        at: Option<usize>,
        draft: &ToolDraft,
    ) -> bool {
        let tool = NewTool {
            title: draft.title.clone(),
            help: draft.help.clone(),
            command: draft.command.clone(),
            small: draft.small.clone(),
            large: draft.large.clone(),
        };
        let made = self.edit_toolboxes(|files, resolved| {
            edit_toolbox::add_tool(files, resolved, into, at, &tool)
        });
        match (made, self.cui_editor.as_mut()) {
            (Some(id), Some(state)) => {
                state.open_toolboxes.insert(tools::box_key(into));
                state.command_pick = Some(id);
                state.tools_pick = None;
                true
            }
            _ => false,
        }
    }
}
