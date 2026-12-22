// Double-clicks on entities a plugin owns (API v53).

use super::*;

#[cfg(test)]
use super::plugin_host_tests::double_click::{TEST_DOUBLE_CLICKS, TEST_DOUBLE_CLICK_OWNER};

impl OpenCADStudio {
    /// Offer a double-click on `handle` at world `point` to the plugins
    /// whose manifest `xdata_apps` name an application of the entity's
    /// XDATA, in load order, each call in one undo step. `true` once one of
    /// them handled it; `false` leaves the double-click to the host's own
    /// editors, as does a plugin error, which is reported.
    pub(in crate::app) fn plugin_double_click(
        &mut self,
        tab: usize,
        handle: Handle,
        point: [f64; 3],
    ) -> bool {
        let apps = self.xdata_apps(tab, &[handle]);
        if apps.is_empty() {
            return false;
        }
        #[cfg(test)]
        if let Some(handled) = TEST_DOUBLE_CLICK_OWNER.with(|owner| {
            owner
                .borrow()
                .as_ref()
                .filter(|(app, _)| apps.iter().any(|a| a.eq_ignore_ascii_case(app)))
                .map(|(_, handled)| *handled)
        }) {
            TEST_DOUBLE_CLICKS.with(|clicks| clicks.borrow_mut().push(handle));
            return handled;
        }
        let disabled = self.disabled_plugin_ids();
        let apps: Vec<&str> = apps.iter().map(String::as_str).collect();
        let owners = crate::plugin::external::with_manager(|manager| {
            manager.xdata_owners(&apps, |id| disabled.contains(id))
        });
        for process in owners {
            let label = process.manifest().name.clone();
            let mut started = None;
            let answer = {
                let mut host = HostSession::new(self, tab);
                host.begin_undo_group(&label);
                let answer =
                    process.double_click(&mut host, handle, point, &mut |id| started = Some(id));
                host.end_undo_group();
                answer
            };
            match answer {
                Ok(true) => {
                    self.start_hook_command(tab, &process, started);
                    self.refresh_properties();
                    return true;
                }
                Ok(false) => {}
                Err(error) => self.push_plugin_error(&format!(
                    "Plugin '{}' double-click error: {error}",
                    process.id()
                )),
            }
        }
        false
    }

    /// Make the interactive command `command_id`, which plugin `process`
    /// started while it handled a double-click or a menu pick, the active
    /// command of `tab`; its modal dialog opens with it, as after a command
    /// the plugin ran from the command line.
    pub(super) fn start_hook_command(
        &mut self,
        tab: usize,
        process: &std::sync::Arc<ocs_plugin_api::process::PluginProcess>,
        command_id: Option<u64>,
    ) {
        if let Some(id) = command_id {
            self.reset_command_start_state(tab);
            self.set_active_command(
                tab,
                Box::new(PluginProcessInteractiveAdapter::new(
                    std::sync::Arc::clone(process),
                    id,
                )),
            );
        }
    }

    /// Start the interactive command `command_id`, which plugin `process`
    /// asked for outside a host call (a press of its panel's button, a
    /// notification). A command the user is in the middle of is not cut
    /// short for it: the plugin's one is dropped and the command line says so.
    pub(in crate::app) fn start_requested_command(
        &mut self,
        tab: usize,
        process: &std::sync::Arc<ocs_plugin_api::process::PluginProcess>,
        command_id: u64,
    ) {
        let reason = if self.tabs[tab].is_start {
            "no drawing is open"
        } else if self.tabs[tab].active_cmd.is_some() || self.tabs[tab].suspended_cmd.is_some() {
            "another command is running"
        } else {
            self.start_hook_command(tab, process, Some(command_id));
            return;
        };
        let _ = process.drop_interactive(command_id);
        self.push_plugin_error(&format!(
            "Plugin '{}' could not start its command: {reason}",
            process.id()
        ));
    }

    /// The XDATA application names of the entities `handles`, each once,
    /// in first-seen order.
    pub(super) fn xdata_apps(&self, tab: usize, handles: &[Handle]) -> Vec<String> {
        let document = &self.tabs[tab].scene.session.document;
        let mut apps: Vec<String> = Vec::new();
        for entity in handles
            .iter()
            .filter_map(|handle| document.get_entity(*handle))
        {
            for record in entity.common().extended_data.records() {
                if !apps
                    .iter()
                    .any(|app| app.eq_ignore_ascii_case(&record.application_name))
                {
                    apps.push(record.application_name.clone());
                }
            }
        }
        apps
    }
}
