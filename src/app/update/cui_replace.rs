//! Replace in the Customize window: another panel, tab, menu, toolbar or
//! command where the picked row has one (see `ui::cui::replace`).

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::edit_workspace::{self as ew, WsList};
use crate::ui::cui::ribbon::ContextRule;
use crate::ui::cui::{replace, ControlKind};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::ribbon::RibbonEdit;
use crate::ui::window::cui_editor::{Msg, Node, ToolDraft, TreeTarget};

impl OpenCADStudio {
    /// `id`, picked from the list, in the place of what row `target` refers
    /// to: that row stays the picked one.
    pub(super) fn cui_replace(&mut self, target: TreeTarget, id: &str) -> Task<Message> {
        // A control becomes the other kind, as from its Control property.
        if let TreeTarget::ToolbarItem(..) | TreeTarget::QatItem(_) | TreeTarget::PanelPart(..) =
            target
        {
            let Some(kind) = ControlKind::from_key(id) else {
                return Task::none();
            };
            return self.update_cui_node(match target {
                TreeTarget::PanelPart(..) => Msg::Ribbon(RibbonEdit::Control(kind)),
                _ => Msg::Control(kind),
            });
        }
        let done = self.edit_cui(|user, resolved| match &target {
            TreeTarget::RibbonTabPanel(tab, index) => {
                replace::tab_panel(user, resolved, tab, *index, id)
            }
            TreeTarget::TabRuleTab(key, index) => {
                replace::state_tab(user, resolved, &ContextRule::from_key(key), *index, id)
            }
            TreeTarget::WsItem(name, which, index) => {
                replace::ws_ref(user, resolved, name, *which, *index, id)
            }
            _ => Ok(()),
        });
        if done.is_some() {
            if matches!(target, TreeTarget::WsItem(..)) {
                self.set_ws_pick(Some(target));
            } else {
                self.set_ribbon_pick(Some(target));
            }
        }
        self.reveal_item()
    }

    /// `draft` in the place of the picked row's command: a toolbar or ribbon
    /// button, a menu item, or an On Switch command.
    pub(super) fn cui_replace_command(&mut self, draft: &ToolDraft) -> Task<Message> {
        let new = draft.tool();
        if self.cui_editor.as_ref().map(|s| s.node) == Some(Node::Workspaces) {
            let Some(TreeTarget::WsItem(name, WsList::OnSwitch, index)) = self.ws_pick() else {
                return Task::none();
            };
            self.edit_cui(|user, resolved| {
                let id = ew::command_for(user, resolved, &new);
                replace::ws_ref(user, resolved, &name, WsList::OnSwitch, index, &id)
            });
            return Task::none();
        }
        self.edit_picked_place(|tool| *tool = replace::tool(tool, new));
        self.show_placed()
    }
}
