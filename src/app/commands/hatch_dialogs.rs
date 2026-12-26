//! The boundary warning an empty-area HATCH / GRADIENT pick shows.

use super::*;
use crate::ui::window::hatch_dialogs::{BoundaryWarningState, HatchDialogMsg};

impl OpenCADStudio {
    /// A pick or selection with no closed boundary: the warning window, or
    /// the message once it is turned off or nobody can close it; the prompt
    /// comes back either way.
    pub(in crate::app) fn hatch_boundary_missed(&mut self, lead: String) {
        for line in lead.lines() {
            self.command_line.push_output(line);
        }
        let i = self.active_tab;
        let gap = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_gap_tolerance()))
            .unwrap_or(0.0);
        // A request answers with the refusal: a window would leave it unsaid.
        if self.control.routing {
            self.command_line
                .push_error(&crate::tr!("hatch-cmd", "no-valid-boundary"));
            self.hatch_reprompt();
            return;
        }
        // Nobody is there to close the window in a script or a headless
        // session: every later command would wait behind it.
        let unattended = self.lifecycle.headless || self.scripts.script_running;
        if self.prefs.hatch_boundary_warning_off || unattended {
            self.command_line
                .push_output(&crate::tr!("hatch-cmd", "no-valid-boundary"));
            self.hatch_reprompt();
            return;
        }
        self.hatch_ui.hatch_boundary_warning = Some(BoundaryWarningState {
            gap,
            ..Default::default()
        });
        self.active_modal = Some(crate::app::ModalKind::HatchBoundaryWarning);
    }

    pub(in crate::app) fn update_hatch_dialog(&mut self, message: HatchDialogMsg) -> Task<Message> {
        match message {
            HatchDialogMsg::WarningDetails(on) => {
                if let Some(state) = self.hatch_ui.hatch_boundary_warning.as_mut() {
                    state.details = on;
                }
            }
            HatchDialogMsg::WarningDontShow(on) => {
                if let Some(state) = self.hatch_ui.hatch_boundary_warning.as_mut() {
                    state.dont_show = on;
                }
            }
            HatchDialogMsg::WarningClose => self.close_active_modal(),
        }
        Task::none()
    }

    /// Closing the boundary warning: keep "Do not show this message again"
    /// and ask the prompt again.
    pub(in crate::app) fn close_hatch_boundary_warning(&mut self) {
        if let Some(state) = self.hatch_ui.hatch_boundary_warning.take() {
            if state.dont_show && !self.prefs.hatch_boundary_warning_off {
                self.prefs.hatch_boundary_warning_off = true;
                self.save_config();
            }
        }
        // After the window the search's verdict is printed, then the prompt.
        self.command_line
            .push_output(&crate::tr!("hatch-cmd", "no-valid-boundary"));
        self.hatch_reprompt();
    }

    /// Inherit Properties picked `handle`: a hatch's pattern, scale, angle,
    /// origin, islands, association and entity settings go to the running
    /// HATCH; the boundary method and the creation options stay (#4982).
    pub(in crate::app) fn hatch_inherit(&mut self, handle: document::Handle) {
        let i = self.active_tab;
        let Some(mut current) = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()))
        else {
            return;
        };
        match self.tabs[i].scene.session.document.get_entity(handle) {
            Some(document::EntityType::Hatch(hatch)) => {
                let picked = crate::entities::hatch::panel_settings(hatch, current.annotative);
                current = crate::entities::hatch::HatchSettings {
                    method: current.method,
                    separate: current.separate,
                    keep_boundaries: current.keep_boundaries,
                    gap_tolerance: current.gap_tolerance,
                    draw_order: current.draw_order,
                    ..picked
                };
                if let Some(c) = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|command| command.hatch_panel_mut())
                {
                    c.set_hatch_settings(current);
                }
                self.hatch_ui.hatch_drafts = Default::default();
                self.refresh_area_preview(i);
                self.refresh_hatch_panel_preview(i);
            }
            _ => self
                .command_line
                .push_error(&crate::t!("The selected object is not a hatch.")),
        }
        self.hatch_reprompt();
    }

    /// The running command's prompt and options again.
    pub(in crate::app) fn hatch_reprompt(&mut self) {
        let i = self.active_tab;
        if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
            self.command_line.push_info(&prompt);
        }
        let options = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|c| c.options())
            .unwrap_or_default();
        self.command_line.set_step_options(options);
    }
}
