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
            let answer = {
                let mut host = HostSession::new(self, tab);
                host.begin_undo_group(&label);
                let answer = process.double_click(&mut host, handle, point);
                host.end_undo_group();
                answer
            };
            match answer {
                Ok(true) => {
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
