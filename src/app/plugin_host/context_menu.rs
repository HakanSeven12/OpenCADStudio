// Right-click menu entries of plugins that own the selection (API v53).

use super::*;
use crate::ui::popup::context_menu::MenuRow;

#[cfg(test)]
use super::plugin_host_tests::context_menu::{TEST_CONTEXT_MENU_OWNER, TEST_CONTEXT_MENU_PICKS};

impl OpenCADStudio {
    /// The group of plugin entries the idle right-click menu ends with: the
    /// declared entries of every plugin whose manifest `xdata_apps` name an
    /// application of the XDATA of a selected entity, in load order.
    pub(in crate::app) fn plugin_context_menu_rows(&self) -> Vec<MenuRow> {
        let tab = self.active_tab;
        let selected: Vec<Handle> = self.tabs[tab]
            .scene
            .session
            .selection_set
            .selected
            .iter()
            .copied()
            .collect();
        let apps = self.xdata_apps(tab, &selected);
        if apps.is_empty() {
            return Vec::new();
        }
        let mut entries: Vec<(String, String, String)> = Vec::new();
        #[cfg(test)]
        TEST_CONTEXT_MENU_OWNER.with(|owner| {
            if let Some((app, plugin, owned, _)) = owner.borrow().as_ref() {
                if apps.iter().any(|a| a.eq_ignore_ascii_case(app)) {
                    entries.extend(
                        owned
                            .iter()
                            .map(|(id, label)| (plugin.clone(), id.clone(), label.clone())),
                    );
                }
            }
        });
        let disabled = self.disabled_plugin_ids();
        let apps: Vec<&str> = apps.iter().map(String::as_str).collect();
        let owners = crate::plugin::external::with_manager(|manager| {
            manager.xdata_owners(&apps, |id| disabled.contains(id))
        });
        for process in owners {
            let plugin = process.id().to_owned();
            entries.extend(
                process
                    .context_menu_entries()
                    .into_iter()
                    .map(|(id, label)| (plugin.clone(), id, label)),
            );
        }
        crate::ui::popup::context_menu::plugin_rows(entries)
    }

    /// Hand a pick of plugin `plugin`'s right-click menu entry `entry` to
    /// that plugin with the selected entities it owns (XDATA of one of its
    /// manifest `xdata_apps`), in selection order and in one undo step. A
    /// plugin error is reported.
    pub(in crate::app) fn plugin_context_menu_pick(&mut self, plugin: &str, entry: &str) {
        let tab = self.active_tab;
        let selected = self.tabs[tab].scene.selected_handles_in_order();
        #[cfg(test)]
        if let Some((app, handled)) = TEST_CONTEXT_MENU_OWNER.with(|owner| {
            owner
                .borrow()
                .as_ref()
                .filter(|(_, id, _, _)| id == plugin)
                .map(|(app, _, _, handled)| (app.clone(), *handled))
        }) {
            let handles = self.owned_handles(tab, &selected, &[app.as_str()]);
            TEST_CONTEXT_MENU_PICKS.with(|picks| {
                picks.borrow_mut().push((entry.to_owned(), handles));
            });
            if handled {
                self.refresh_properties();
            }
            return;
        }
        let disabled = self.disabled_plugin_ids();
        let Some(process) =
            crate::plugin::external::with_manager(|manager| manager.process(plugin))
                .filter(|process| process.is_alive() && !disabled.contains(process.id()))
        else {
            return;
        };
        let apps: Vec<&str> = process
            .manifest()
            .xdata_apps
            .iter()
            .map(String::as_str)
            .collect();
        let handles = self.owned_handles(tab, &selected, &apps);
        if handles.is_empty() {
            return;
        }
        let label = process.manifest().name.clone();
        let mut started = None;
        let answer = {
            let mut host = HostSession::new(self, tab);
            host.begin_undo_group(&label);
            let answer =
                process.context_menu(&mut host, entry, &handles, &mut |id| started = Some(id));
            host.end_undo_group();
            answer
        };
        match answer {
            Ok(true) => {
                self.start_hook_command(tab, &process, started);
                self.refresh_properties();
            }
            Ok(false) => {}
            Err(error) => self.push_plugin_error(&format!(
                "Plugin '{}' context menu error: {error}",
                process.id()
            )),
        }
    }

    /// The entities of `handles` carrying XDATA of one of `apps`, in order.
    fn owned_handles(&self, tab: usize, handles: &[Handle], apps: &[&str]) -> Vec<Handle> {
        handles
            .iter()
            .copied()
            .filter(|handle| {
                self.xdata_apps(tab, &[*handle])
                    .iter()
                    .any(|app| apps.iter().any(|owned| app.eq_ignore_ascii_case(owned)))
            })
            .collect()
    }
}
