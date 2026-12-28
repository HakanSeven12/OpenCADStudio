//! A save or a plot waits for the plugins that asked for it (#6026).
//!
//! A plugin that keeps coordinates of its own in records of the drawing moves
//! them after the user's edit. Saved in between, the file had the new geometry
//! with the old records. Such a plugin says with `drawing.drawn@1` that saves
//! are to wait until it is done with the last change. A plugin that keeps a
//! legend or a table on a sheet says the same of plots: made right behind a
//! change, the paper would show the one from before it.

use std::time::{Duration, Instant};

use crate::app::OpenCADStudio;

/// How long a save or a plot waits. A plugin has a request or two to make by then; one
/// that hangs must not keep the user from either.
const LONGEST: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5_000 });

/// What waits for the plugins.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Waits {
    Save,
    Plot,
}

impl OpenCADStudio {
    /// Serves the plugins the drawing of tab `i` waits for until each is done
    /// with its last change, their own follow-up writes included.
    pub(in crate::app) fn settle_plugins(&mut self, i: usize, waits: Waits) {
        // Only the drawing in front changes. A command of a plugin that saves
        // in the meantime comes back here.
        if i != self.active_tab
            || self.tabs[i].waits_for(waits).is_empty()
            || std::mem::replace(&mut self.plugin_ui.settling, true)
        {
            return;
        }
        let disabled = &self.plugin_ui.disabled_plugins;
        self.tabs[i].waits_for(waits).retain(|id| !disabled.contains(id) && runs(id));
        let (id, start) = (self.tabs[i].id, Instant::now());
        let mut told = waits == Waits::Save;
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
            let last = self.plugin_ui.last_plugin_document;
            let version = last.filter(|(tab, _)| *tab == id).map_or(0, |(_, version)| version);
            let tab = &mut self.tabs[self.active_tab];
            let mut late = tab.waits_for(waits).clone();
            late.retain(|id| tab.plugins_drawn.get(id).is_none_or(|said| *said < version));
            let late = Vec::from_iter(late);
            let rest = LONGEST.saturating_sub(start.elapsed());
            if late.is_empty() || !late.iter().any(|id| runs(id)) {
                break late;
            }
            // Work a plugin leaves until the paper asks for it.
            if !std::mem::replace(&mut told, true) {
                crate::plugin::v4_support::publish_plot_waits(&late, id);
            }
            if rest.is_zero() {
                break late;
            }
            wait_background_work(seen, rest.min(Duration::from_millis(100)));
        };
        self.plugin_ui.settling = false;
        if !late.is_empty() {
            let plugins = late.join(", ");
            self.command_line.push_warning(&match waits {
                Waits::Save => crate::tr!("plugin-busy", "before-save", plugins = plugins),
                Waits::Plot => crate::tr!("plugin-busy", "before-plot", plugins = plugins),
            });
        }
    }
}

impl crate::app::DocumentTab {
    fn waits_for(&mut self, waits: Waits) -> &mut std::collections::BTreeSet<String> {
        match waits {
            Waits::Save => &mut self.saves_wait_for,
            Waits::Plot => &mut self.plots_wait_for,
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
