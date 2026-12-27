//! A save waits for the plugins that asked for it (#6026).
//!
//! A plugin that keeps coordinates of its own in records of the drawing moves
//! them after the user's edit. Saved in between, the file had the new geometry
//! with the old records. Such a plugin says with `drawing.drawn@1` that saves
//! are to wait until it is done with the last change.

use std::time::{Duration, Instant};

use crate::app::OpenCADStudio;

/// How long a save waits. A plugin has a request or two to make by then; one
/// that hangs must not keep the user from saving.
const LONGEST: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5_000 });

impl OpenCADStudio {
    /// Serves the plugins the drawing of tab `i` waits for until each is done
    /// with its last change, their own follow-up writes included.
    pub(super) fn settle_plugins_before_save(&mut self, i: usize) {
        // Only the drawing in front changes. A command of a plugin that saves
        // in the meantime comes back here.
        if i != self.active_tab
            || self.tabs[i].saves_wait_for.is_empty()
            || std::mem::replace(&mut self.plugin_ui.settling_before_save, true)
        {
            return;
        }
        let disabled = &self.plugin_ui.disabled_plugins;
        self.tabs[i].saves_wait_for.retain(|id| !disabled.contains(id) && runs(id));
        let (id, start) = (self.tabs[i].id, Instant::now());
        let late = loop {
            use ocs_plugin_api::process::{background_work_count, wait_background_work};
            let seen = background_work_count();
            self.pump_plugin_requests();
            // Another drawing in front ends the wait.
            if self.tabs.get(self.active_tab).is_none_or(|tab| tab.id != id) {
                break Vec::new();
            }
            // What a plugin just wrote is a change again, to be told and done.
            self.notify_plugins_document_changed();
            let told = self.plugin_ui.last_plugin_document;
            let version = told.filter(|(tab, _)| *tab == id).map_or(0, |(_, version)| version);
            let tab = &self.tabs[self.active_tab];
            let done = |id: &&String| tab.plugins_drawn.get(*id).is_some_and(|said| *said >= version);
            let late: Vec<String> =
                tab.saves_wait_for.iter().filter(|id| !done(id)).cloned().collect();
            let rest = LONGEST.saturating_sub(start.elapsed());
            if late.is_empty() || rest.is_zero() || !late.iter().any(|id| runs(id)) {
                break late;
            }
            wait_background_work(seen, rest.min(Duration::from_millis(100)));
        };
        self.plugin_ui.settling_before_save = false;
        if !late.is_empty() {
            self.command_line.push_warning(&crate::tr!(
                "plugin-busy",
                "before-save",
                plugins = late.join(", ")
            ));
        }
    }
}

/// Whether the process of the plugin is there. One that is not known to have
/// a process has none to lose.
fn runs(plugin: &str) -> bool {
    crate::plugin::external::with_manager(|manager| {
        manager.grip_endpoint(plugin).is_none_or(|(_, _, alive)| alive)
    })
}
