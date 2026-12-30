//! Duplicate in the Customize window: a copy of the picked toolbar, menu,
//! ribbon tab or ribbon panel, picked in turn.

use crate::app::OpenCADStudio;
use crate::ui::cui::{duplicate, edit_ribbon};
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
                let made =
                    self.edit_cui(|user, resolved| duplicate::toolbar(user, resolved, &from));
                if let Some(alias) = made {
                    self.show_toolbar(&alias, None);
                    self.save_config();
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

    /// Duplicate on the Ribbon page: a tab, a panel, or a panel on a tab,
    /// whose copy goes after it on that tab.
    pub(super) fn ribbon_duplicate(&mut self, picked: Option<TreeTarget>) {
        let made = match picked {
            Some(TreeTarget::RibbonTab(from)) => self
                .edit_cui(|user, resolved| duplicate::ribbon_tab(user, resolved, &from))
                .map(|alias| {
                    self.show_new_ribbon_tab(&alias);
                    TreeTarget::RibbonTab(alias)
                }),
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
