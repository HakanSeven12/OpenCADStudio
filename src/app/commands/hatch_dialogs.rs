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
        let gaps_marked = self.hatch_gaps_marked();
        // Nobody is there to close the window in a script or a headless
        // session: every later command would wait behind it.
        let unattended = self.lifecycle.headless || self.scripts.script_running;
        if self.prefs.hatch_boundary_warning_off || unattended {
            self.command_line
                .push_output(&crate::tr!("hatch-cmd", "no-valid-boundary"));
            if let Some(marked) = gaps_marked {
                self.command_line.push_output(&marked);
            }
            self.hatch_reprompt();
            return;
        }
        self.hatch_ui.hatch_boundary_warning = Some(BoundaryWarningState {
            gap,
            gaps_marked,
            ..Default::default()
        });
        self.active_modal = Some(crate::app::ModalKind::HatchBoundaryWarning);
    }

    /// Close gap: repairs the gap on screen, then HATCH goes to the next one,
    /// or fills the area that has none left.
    pub(in crate::app) fn hatch_close_gap(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let gap = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel()?.hatch_gap_to_close());
        let edits = gap.and_then(|gap| {
            let document = &self.tabs[i].scene.session.document;
            // The repairs work in the world plane, as Geometry Cleanup does.
            let flat = |p: glam::DVec3| (p.z.abs() <= 1e-9).then_some([p.x, p.y]);
            crate::modules::manage::geometry_cleanup::closed_gap(
                (gap.object, document.get_entity(gap.object)?),
                flat(gap.from)?,
                (gap.other, document.get_entity(gap.other)?),
                flat(gap.to)?,
            )
        });
        let Some(edits) = edits else {
            self.command_line
                .push_error(&crate::tr!("hatch-warning", "gap-not-closed"));
            self.hatch_reprompt();
            return Task::none();
        };
        let changed: Vec<document::Handle> = edits.iter().map(|(handle, _)| *handle).collect();
        if changed
            .iter()
            .any(|&handle| self.reject_locked_edit(i, handle))
        {
            self.hatch_reprompt();
            return Task::none();
        }
        self.geometry_cleanup_apply(i, "HATCH", edits);
        self.hatch_gap_repaired(i, changed, true)
    }

    /// Undo of a Close gap while HATCH runs.
    pub(in crate::app) fn hatch_reopen_gap(
        &mut self,
        changed: Vec<document::Handle>,
    ) -> Task<Message> {
        let i = self.active_tab;
        // One entry of the undo list, whatever command run it is in, and the
        // command stays: undo ends the one that runs.
        let command = self.tabs[i].active_cmd.take();
        self.undo_entries_reported(1, true);
        self.tabs[i].active_cmd = command;
        self.hatch_gap_repaired(i, changed, false)
    }

    fn hatch_gap_repaired(
        &mut self,
        i: usize,
        changed: Vec<document::Handle>,
        closed: bool,
    ) -> Task<Message> {
        let tab = &mut self.tabs[i];
        let Some(panel) = tab
            .active_cmd
            .as_mut()
            .and_then(|command| command.hatch_panel_mut())
        else {
            return Task::none();
        };
        let Some(plane) = panel.hatch_source_plane() else {
            return Task::none();
        };
        let sources = tab
            .scene
            .boundary_sources_for_selection(plane, 1.0e-6, &changed);
        let result = panel.hatch_gap_repaired(changed, sources, closed);
        // The area shows filled as soon as its last gap is closed.
        self.refresh_area_preview(i);
        // What is left; the boundary warning says it itself.
        let missed = matches!(
            result,
            crate::command::CmdResult::Request(
                crate::command::result::HostRequest::HatchBoundaryMissed(_)
            )
        );
        if let Some(marked) = self.hatch_gaps_marked().filter(|_| !missed) {
            self.command_line.push_output(&marked);
        }
        self.apply_cmd_result(result)
    }

    /// The line that says how many gaps are marked in the drawing, and how
    /// large they are; `None` when there are none.
    fn hatch_gaps_marked(&self) -> Option<String> {
        let gaps = self.tabs[self.active_tab]
            .active_cmd
            .as_ref()?
            .hatch_panel()?
            .hatch_gaps();
        let largest = gaps.iter().map(|[a, b]| a.distance(*b)).reduce(f64::max)?;
        Some(crate::tr!(
            "hatch-warning",
            "gaps-marked",
            count = gaps.len().to_string(),
            size = crate::entities::prompt_values::length(largest)
        ))
    }

    /// The marks of the gaps that kept HATCH from a closed boundary: the
    /// middle of each, and whether it is the one zoomed to.
    pub(in crate::app) fn hatch_gap_marks(&self, i: usize) -> Vec<(glam::DVec3, bool)> {
        let Some(panel) = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel())
        else {
            return Vec::new();
        };
        let shown = panel.hatch_gap_shown();
        panel
            .hatch_gaps()
            .into_iter()
            .enumerate()
            .map(|(index, [a, b])| ((a + b) * 0.5, shown == Some(index)))
            .collect()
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
            HatchDialogMsg::WarningZoom => {
                self.close_active_modal();
                return self.feed_command(crate::command::StepInput::Text("Z".into()));
            }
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
                let command = self.tabs[i].active_cmd.as_ref();
                let editing = command
                    .and_then(|command| command.hatch_panel()?.hatch_panel_edit())
                    .is_some();
                let source = editing.then(|| (**hatch).clone());
                current = crate::entities::hatch::HatchSettings {
                    method: current.method,
                    separate: current.separate,
                    keep_boundaries: current.keep_boundaries,
                    gap_tolerance: current.gap_tolerance,
                    draw_order: current.draw_order,
                    // How an existing hatch follows and reads its boundary is
                    // its own.
                    associative: if editing { current.associative } else { picked.associative },
                    islands: if editing { current.islands } else { picked.islands },
                    ..picked
                };
                if let Some(c) = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|command| command.hatch_panel_mut())
                {
                    c.set_hatch_settings(current);
                    if let Some(source) = source {
                        c.set_hatch_inherited(source);
                    }
                }
                self.hatch_ui.hatch_drafts = Default::default();
                self.refresh_area_preview(i);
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
