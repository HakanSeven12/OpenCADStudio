//! The point a plugin's interactive command names for ortho and polar
//! tracking to measure its next point from (API v71).
//!
//! A plugin that writes one segment per click and then starts drawing again
//! (`CommandStep::Dispatch` to a command that calls `start_interactive`)
//! starts a new command each time, and a new command has no last point: the
//! drafting aids then had nothing to measure from. The command can name the
//! end of its run instead, and the host uses it as the last point.

use crate::app::OpenCADStudio;

impl OpenCADStudio {
    /// Make the drafting base of tab `tab`'s plugin command, if it names one,
    /// the last point. Called when a plugin command starts and after each of
    /// its steps; a command that names none keeps the host's last point.
    pub(crate) fn sync_plugin_drafting_base(&mut self, tab: usize) {
        // The last point belongs to the tab the user is drawing in.
        if tab != self.active_tab {
            return;
        }
        let base = self
            .tabs
            .get(tab)
            .and_then(|t| t.active_cmd.as_ref())
            .and_then(|c| c.plugin_command())
            .and_then(|c| c.drafting_base());
        if let Some(base) = base {
            self.point_input.last_point = Some(base);
        }
    }
}

#[cfg(test)]
#[path = "drafting_base_tests.rs"]
mod tests;
