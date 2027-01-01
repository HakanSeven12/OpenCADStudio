//! Duplicate in the Customize window: a copy of the picked toolbar, menu,
//! ribbon tab or ribbon panel, or of one in the right column, picked in turn.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::{duplicate, edit_ribbon};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::pick::Of;
use crate::ui::window::cui_editor::{Node, TreeTarget};

impl OpenCADStudio {
    /// Duplicate on the Toolbars and the two menu pages.
    pub(super) fn cui_duplicate(&mut self) {
        let Some(state) = self.cui_editor.as_ref() else {
            return;
        };
        match state.node {
            Node::Toolbars => {
                let Some(from) = state.toolbar.clone() else {
                    return;
                };
                if let Some(alias) = self.copy_of_toolbar(&from) {
                    if let Some(state) = self.cui_editor.as_mut() {
                        state.toolbar = Some(alias);
                        state.item = None;
                    }
                }
            }
            Node::Menus | Node::ShortcutMenus => {
                let Some((from, _)) = state.menu.clone() else {
                    return;
                };
                let made = self.edit_cui(|user, resolved| duplicate::menu(user, resolved, &from));
                if let (Some(alias), Some(state)) = (made, self.cui_editor.as_mut()) {
                    state.menu = Some((alias, Vec::new()));
                }
            }
            _ => {}
        }
    }

    /// A copy of toolbar `from`, shown: its alias.
    fn copy_of_toolbar(&mut self, from: &str) -> Option<String> {
        let alias = self.edit_cui(|user, resolved| duplicate::toolbar(user, resolved, from))?;
        self.show_toolbar(&alias, None);
        self.save_config();
        Some(alias)
    }

    /// A copy of ribbon tab `from`, shown: its alias.
    fn copy_of_tab(&mut self, from: &str) -> Option<String> {
        let alias = self.edit_cui(|user, resolved| duplicate::ribbon_tab(user, resolved, from))?;
        self.show_new_ribbon_tab(&alias);
        Some(alias)
    }

    /// Duplicate in the Command List: the copy is under it, and picked.
    pub(super) fn cui_duplicate_tool(&mut self, id: &str) -> Task<Message> {
        let made = self.edit_toolboxes(|files, resolved| duplicate::command(files, resolved, id));
        if let (Some(made), Some(state)) = (made, self.cui_editor.as_mut()) {
            state.command_pick = Some(made);
            state.tools_pick = None;
        }
        self.reveal_tool()
    }

    /// Duplicate in the right column's list: the copy is in that list, and
    /// picked there. The page and its picked row stay as they are.
    pub(super) fn cui_duplicate_listed(&mut self, of: Of, id: &str) {
        let made = match of {
            Of::Panels => {
                self.edit_cui(|user, resolved| duplicate::ribbon_panel(user, resolved, id))
            }
            Of::StateTabs | Of::Tabs => self.copy_of_tab(id),
            Of::Menus => self.edit_cui(|user, resolved| duplicate::menu(user, resolved, id)),
            Of::Toolbars => self.copy_of_toolbar(id),
            Of::Palettes | Of::Controls => None,
        };
        if let (Some(made), Some(state)) = (made, self.cui_editor.as_mut()) {
            state.item_pick = Some(made);
        }
    }

    /// Duplicate on the Ribbon page: a tab, a panel, or a panel on a tab,
    /// whose copy goes after it on that tab.
    pub(super) fn ribbon_duplicate(&mut self, picked: Option<TreeTarget>) {
        let made = match picked {
            Some(TreeTarget::RibbonTab(from)) => self.copy_of_tab(&from).map(TreeTarget::RibbonTab),
            Some(TreeTarget::RibbonPanel(from)) => self
                .edit_cui(|user, resolved| duplicate::ribbon_panel(user, resolved, &from))
                .map(TreeTarget::RibbonPanel),
            Some(TreeTarget::RibbonTabPanel(tab, index)) => {
                let tab_def = self.cui.resolved().ribbon_tab(&tab);
                let Some(from) = tab_def.and_then(|t| t.panels.get(index)).cloned() else {
                    return;
                };
                self.edit_cui(|user, resolved| {
                    let copy = duplicate::ribbon_panel(user, resolved, &from)?;
                    edit_ribbon::tab_add_panel(user, resolved, &tab, &copy, Some(index + 1))
                })
                .map(|at| TreeTarget::RibbonTabPanel(tab.clone(), at))
            }
            _ => None,
        };
        if made.is_some() {
            self.set_ribbon_pick(made);
        }
    }

    /// The workspace in use shows new ribbon tab `alias`, when it lists its
    /// tabs.
    pub(super) fn show_new_ribbon_tab(&mut self, alias: &str) {
        let workspace = self.workspace_name();
        let resolved = self.cui.resolved();
        let lists = resolved
            .workspace(&workspace)
            .is_some_and(|w| w.ribbon_tabs.is_some());
        if !lists {
            return;
        }
        let tab = alias.to_string();
        self.edit_cui(|user, resolved| {
            crate::ui::cui::edit::edit_workspace(user, resolved, &workspace, |w| {
                w.ribbon_tabs
                    .get_or_insert_with(Vec::new)
                    .push(crate::ui::cui::WsRef::new(tab));
            })
        });
    }
}
