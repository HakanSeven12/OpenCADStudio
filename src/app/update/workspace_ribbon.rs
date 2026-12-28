//! The ribbon tabs and panels a workspace hides, and the panel order of a
//! tab: kept in the customization file. The ribbon's right-click hides and
//! shows them in the current workspace; a panel dragged to another place
//! changes the tab itself, in every workspace.

use std::collections::BTreeSet;

use crate::app::OpenCADStudio;
use crate::modules::panel_extras::panel_key;
use crate::ui::cui::{CuiFile, Workspace, WsQat, WsRef};

/// The tabs (by module) and panels (by panel key) a workspace hides.
pub(crate) type RibbonHidden = (BTreeSet<String>, BTreeSet<String>);

/// Tabs the ribbon shows only in a state, never hidden by a workspace.
const CONTEXTUAL: [&str; 3] = ["text_editor", "table_cell", "block_editor"];

impl OpenCADStudio {
    /// The tabs (by module) and panels (by panel key) workspace
    /// `workspace` hides.
    pub(crate) fn ribbon_hidden_of(&self, workspace: &Workspace) -> RibbonHidden {
        let resolved = self.cui.resolved();
        let mut tabs = BTreeSet::new();
        let mut panels = BTreeSet::new();
        for tab in workspace.ribbon_tabs.iter().flatten() {
            let module = self.ribbon.tab_module_name(&tab.id);
            for panel in tab.panels.iter().filter(|p| !p.display) {
                if let Some(def) = resolved.ribbon_panel(&panel.id) {
                    panels.insert(panel_key(&module, panel_title(def)));
                }
            }
            if !tab.display {
                tabs.insert(module);
            }
        }
        (tabs, panels)
    }

    /// Workspace `workspace` hides tabs `tabs` (by module) and panels
    /// `panels` (by panel key), and shows the others it lists. One that
    /// lists no tabs (all of them) lists them all first, to hide one.
    pub(super) fn set_ribbon_hidden(
        &self,
        workspace: &mut Workspace,
        tabs: &BTreeSet<String>,
        panels: &BTreeSet<String>,
    ) {
        let resolved = self.cui.resolved();
        if workspace.ribbon_tabs.is_none() {
            if tabs.is_empty() && panels.is_empty() {
                return;
            }
            workspace.ribbon_tabs = Some(self.every_tab_ref());
        }
        // One it does not list (a contextual tab shows all the same) is
        // listed to hide it.
        if let Some(listed) = &mut workspace.ribbon_tabs {
            for tab in &resolved.ribbon_tabs {
                let module = self.ribbon.tab_module_name(&tab.alias);
                let known = listed
                    .iter()
                    .any(|t| self.ribbon.tab_module_name(&t.id) == module);
                if !known && tabs.contains(&module) {
                    listed.push(WsRef::new(tab.alias.clone()));
                }
            }
        }
        for tab in workspace.ribbon_tabs.iter_mut().flatten() {
            let module = self.ribbon.tab_module_name(&tab.id);
            tab.display = !tabs.contains(&module);
            let def = resolved.ribbon_tab(&tab.id);
            let prefix = format!("{module}/");
            tab.panels = panels
                .iter()
                .filter_map(|key| key.strip_prefix(&prefix))
                .map(|title| {
                    let alias = def
                        .and_then(|def| {
                            def.panels.iter().find(|p| {
                                resolved
                                    .ribbon_panel(p)
                                    .is_some_and(|panel| panel_title(panel) == title)
                            })
                        })
                        .cloned()
                        .unwrap_or_else(|| crate::ui::ribbon::native::panel_alias(&module, title));
                    WsRef {
                        display: false,
                        ..WsRef::new(alias)
                    }
                })
                .collect();
        }
    }

    /// Workspace `workspace` lists tabs `tabs` (by module) too, each in its
    /// place among the tabs of the customization.
    fn list_tabs(&self, workspace: &mut Workspace, tabs: &[String]) {
        if tabs.is_empty() {
            return;
        }
        let order: Vec<String> = self
            .cui
            .resolved()
            .ribbon_tabs
            .iter()
            .map(|tab| self.ribbon.tab_module_name(&tab.alias))
            .collect();
        let place = |module: &str| order.iter().position(|m| m == module);
        let listed = workspace
            .ribbon_tabs
            .get_or_insert_with(|| self.every_tab_ref());
        for module in tabs {
            let found = place(module);
            let id = found.map_or_else(
                || module.clone(),
                |at| self.cui.resolved().ribbon_tabs[at].alias.clone(),
            );
            let before = |t: &WsRef| place(&self.ribbon.tab_module_name(&t.id));
            let at = match found {
                Some(_) => listed.iter().position(|t| before(t) > found),
                None => None,
            };
            listed.insert(at.unwrap_or(listed.len()), WsRef::new(id));
        }
    }

    /// Every tab the ribbon has, as a workspace lists them: those of the
    /// customization (a partial file's aside) and the plugins'.
    fn every_tab_ref(&self) -> Vec<WsRef> {
        let resolved = self.cui.resolved();
        let mut refs: Vec<WsRef> = Vec::new();
        let mut modules = BTreeSet::new();
        for tab in &resolved.ribbon_tabs {
            let module = self.ribbon.tab_module_name(&tab.alias);
            if CONTEXTUAL.contains(&module.as_str()) || self.cui.from_partial(&tab.alias) {
                continue;
            }
            modules.insert(module);
            if crate::ui::ribbon::native::is_workspace_tab(&tab.alias) {
                continue;
            }
            refs.push(WsRef::new(tab.alias.clone()));
        }
        for (id, _) in self.ribbon.shipped_tabs() {
            if !CONTEXTUAL.contains(&id) && !modules.contains(id) {
                refs.push(WsRef::new(id));
            }
        }
        refs
    }

    /// The ribbon hides what the current workspace hides.
    pub(crate) fn show_workspace_ribbon_hidden(&mut self, workspace: Option<&Workspace>) {
        // Older settings keep theirs until they moved in.
        if !self.prefs.layout_in_cui {
            return;
        }
        let (tabs, panels) = workspace
            .map(|w| self.ribbon_hidden_of(w))
            .unwrap_or_default();
        let layout = self.ribbon.layout();
        if layout.hidden_tabs != tabs || layout.hidden_panels != panels {
            let mut layout = layout.clone();
            layout.hidden_tabs = tabs;
            layout.hidden_panels = panels;
            self.ribbon.set_layout(layout);
        }
    }

    /// A tab or panel hidden or shown on the ribbon goes into the current
    /// workspace; panels dragged to another place into their tab.
    pub(crate) fn sync_ribbon_into_cui(&mut self) {
        // Not before older settings moved their layout in.
        if !self.prefs.layout_in_cui {
            return;
        }
        let name = self.workspace_name();
        let Some(workspace) = self.cui.resolved().workspace(&name).cloned() else {
            return;
        };
        let added = self.ribbon.take_added_tabs();
        let layout = self.ribbon.layout().clone();
        let hidden = (layout.hidden_tabs.clone(), layout.hidden_panels.clone());
        let order_moves = self.order_into_tabs(&layout.panel_order);
        let synced = self
            .lifecycle
            .ribbon_hidden_synced
            .as_ref()
            .is_some_and(|(at, last)| at.eq_ignore_ascii_case(&name) && *last == hidden);
        let hidden_changed =
            !added.is_empty() || (!synced && self.ribbon_hidden_of(&workspace) != hidden);
        if !hidden_changed && order_moves.is_empty() {
            return;
        }
        let mut user = self.cui.user().clone();
        let resolved = self.cui.resolved();
        for (alias, order, _) in &order_moves {
            let _ =
                crate::ui::cui::edit_ribbon::order_tab_panels(&mut user, resolved, alias, order);
        }
        if hidden_changed {
            self.lifecycle.ribbon_hidden_synced = Some((name.clone(), hidden.clone()));
            let mut changed = workspace;
            self.list_tabs(&mut changed, &added);
            self.set_ribbon_hidden(&mut changed, &hidden.0, &hidden.1);
            let _ =
                crate::ui::cui::edit::edit_workspace(&mut user, resolved, &name, |w| *w = changed);
        }
        if !order_moves.is_empty() {
            let mut layout = layout;
            layout
                .panel_order
                .retain(|module, _| !order_moves.iter().any(|(_, _, m)| m == module));
            self.ribbon.set_layout(layout);
        }
        self.keep_user_cui(user);
    }

    /// The ribbon's menu: every tab has its panels in the shipped order
    /// again.
    pub(super) fn reset_panel_orders(&mut self) {
        self.keep_in_user_cui(crate::ui::cui::edit_ribbon::reset_panel_orders);
    }

    /// The Quick Access Toolbar was moved, hidden or shown: the workspace
    /// in use keeps that, unless it leaves the toolbar as it is.
    pub(crate) fn keep_qat_place(&mut self) {
        let name = self.workspace_name();
        let now = WsQat::of(self.ribbon.layout());
        self.keep_in_user_cui(|user, resolved| {
            let Some(workspace) = resolved.workspace(&name) else {
                return;
            };
            if workspace.qat != WsQat::Keep && workspace.qat != now {
                let _ =
                    crate::ui::cui::edit::edit_workspace(user, resolved, &name, |w| w.qat = now);
            }
        });
    }

    /// Make `change` in the user's customization file, and in the working
    /// copy of an open Customize window, whose Apply would undo it.
    fn keep_in_user_cui(&mut self, change: impl Fn(&mut CuiFile, &CuiFile)) {
        // The window's own edits are written once applied.
        if self.cui_drafting() {
            return;
        }
        let editor = self.cui_editor.as_mut();
        if let Some(draft) = editor.and_then(|state| state.draft.as_mut()) {
            let mut user = draft.cui.user().clone();
            change(&mut user, draft.cui.resolved());
            draft.cui.set_user(user);
        }
        let mut user = self.cui.user().clone();
        change(&mut user, self.cui.resolved());
        if user != *self.cui.user() {
            self.keep_user_cui(user);
        }
    }

    /// `user` is the user's customization file from now on: in effect and
    /// written. One that cannot be written holds for this session, said
    /// once.
    pub(super) fn keep_user_cui(&mut self, user: CuiFile) {
        self.cui.set_user(user);
        self.cui_changed();
        if crate::ui::cui::store::save_user(self.cui.user()).is_err()
            && !self.lifecycle.layout_not_saved_told
        {
            self.lifecycle.layout_not_saved_told = true;
            self.command_line
                .push_error(&crate::tr!("cui", "layout-not-saved"));
        }
    }

    /// The panel orders `orders` (by module, panel keys) as the tabs of
    /// the customization take them: (tab alias, panel aliases, module). A
    /// module without a tab there (a plugin's) is left out.
    fn order_into_tabs(
        &self,
        orders: &std::collections::BTreeMap<String, Vec<String>>,
    ) -> Vec<(String, Vec<String>, String)> {
        let resolved = self.cui.resolved();
        orders
            .iter()
            .filter_map(|(module, keys)| {
                let tab = resolved
                    .ribbon_tabs
                    .iter()
                    .find(|t| self.ribbon.tab_module_name(&t.alias) == *module)?;
                let prefix = format!("{module}/");
                let aliases = keys
                    .iter()
                    .filter_map(|key| key.strip_prefix(&prefix))
                    .filter_map(|title| {
                        tab.panels
                            .iter()
                            .find(|p| {
                                resolved
                                    .ribbon_panel(p)
                                    .is_some_and(|d| panel_title(d) == title)
                            })
                            .cloned()
                    })
                    .collect();
                Some((tab.alias.clone(), aliases, module.clone()))
            })
            .collect()
    }

    /// Older settings: the tabs and panels they hid go into workspace
    /// `workspace` (they were hidden in every one).
    pub(crate) fn move_ribbon_hidden(&self, workspace: &mut Workspace) {
        let layout = self.ribbon.layout();
        self.set_ribbon_hidden(workspace, &layout.hidden_tabs, &layout.hidden_panels);
    }

    /// Older settings: their panel orders go into the tabs.
    pub(crate) fn move_panel_orders(&self, user: &mut crate::ui::cui::CuiFile) {
        let resolved = self.cui.resolved();
        for (alias, order, _) in self.order_into_tabs(&self.ribbon.layout().panel_order) {
            let _ = crate::ui::cui::edit_ribbon::order_tab_panels(user, resolved, &alias, &order);
        }
    }
}

/// The title a panel's key is made of: its title, else its alias.
fn panel_title(def: &crate::ui::cui::ribbon::RibbonPanelDef) -> &str {
    if def.title.trim().is_empty() {
        &def.alias
    } else {
        &def.title
    }
}

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;

    /// A tab the workspace leaves out, shown from the ribbon's menu, joins
    /// the workspace in its place.
    #[test]
    fn a_shown_tab_joins_the_workspace() {
        use crate::ui::ribbon::RibbonMenuMsg;
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.set_workspace("Drafting & Annotation");
        let _ = app.update(crate::app::Message::RibbonMenu(RibbonMenuMsg::ToggleTab(
            "model",
        )));
        let workspace = app.cui.resolved().workspace("Drafting & Annotation");
        let tabs = workspace.unwrap().ribbon_tabs.as_ref().unwrap();
        assert!(tabs.iter().any(|t| t.id == "rtModel"));
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }

    /// A panel hidden on the ribbon is hidden in the workspace in use
    /// only; panels dragged to another place keep it in every workspace.
    #[test]
    fn a_hidden_panel_is_the_workspaces_and_an_order_the_tabs() {
        let _file = crate::app::update::customization_file_lock();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.dispatch_command("WSCURRENT Ribbon");
        let mut layout = app.ribbon.layout().clone();
        layout.hidden_panels.insert("draw/Modify".into());
        app.ribbon.set_layout(layout);
        app.save_config();
        let ribbon = app
            .cui
            .resolved()
            .workspace("Drafting & Annotation")
            .cloned()
            .unwrap();
        assert!(app.ribbon_hidden_of(&ribbon).1.contains("draw/Modify"));
        assert!(app.ribbon.layout().hidden_panels.contains("draw/Modify"));
        let _ = app.dispatch_command("WSCURRENT Classic");
        assert!(!app.ribbon.layout().hidden_panels.contains("draw/Modify"));
        let _ = app.dispatch_command("WSCURRENT Ribbon");
        assert!(app.ribbon.layout().hidden_panels.contains("draw/Modify"));

        // A panel the workspace cannot keep (a plugin's) is written once,
        // not again after every message.
        let mut layout = app.ribbon.layout().clone();
        layout.hidden_panels.insert("some_plugin/Tools".into());
        app.ribbon.set_layout(layout);
        app.save_config();
        let _ = crate::ui::cui::store::save_user(&Default::default());
        app.save_config();
        assert!(crate::ui::cui::store::load()
            .cui
            .user()
            .workspaces
            .is_empty());

        // The tab's panels in a new order: the tab in the user's file.
        let tab = app
            .cui
            .resolved()
            .ribbon_tabs
            .iter()
            .find(|t| app.ribbon.tab_module_name(&t.alias) == "draw")
            .cloned()
            .unwrap();
        let titles: Vec<String> = tab
            .panels
            .iter()
            .filter_map(|p| app.cui.resolved().ribbon_panel(p))
            .map(|p| p.title.clone())
            .collect();
        let mut layout = app.ribbon.layout().clone();
        let reversed: Vec<String> = titles.iter().rev().map(|t| format!("draw/{t}")).collect();
        layout.panel_order.insert("draw".into(), reversed);
        app.ribbon.set_layout(layout);
        app.save_config();
        assert!(app.ribbon.layout().panel_order.is_empty());
        let mut now = app
            .cui
            .user()
            .ribbon_tab(&tab.alias)
            .unwrap()
            .panels
            .clone();
        now.reverse();
        assert_eq!(now, tab.panels);
        // The ribbon's menu puts them back: nothing of the tab stays in
        // the user's file.
        assert!(!app.ribbon.is_default_layout());
        let reset = crate::ui::ribbon::RibbonMenuMsg::Reset;
        let _ = app.update(crate::app::Message::RibbonMenu(reset));
        assert!(app.cui.user().ribbon_tab(&tab.alias).is_none());
        assert!(app.ribbon.is_default_layout());
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }
}
