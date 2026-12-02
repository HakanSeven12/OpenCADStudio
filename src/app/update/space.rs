//! How the application handles `SpaceMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::SpaceMsg;

impl OpenCADStudio {
    pub(super) fn update_space(&mut self, msg: SpaceMsg) -> Task<Message> {
        match msg {
            SpaceMsg::SplitModelViewport(horizontal) => {
                let i = self.active_tab;
                self.tabs[i].scene.split_active_pane(horizontal);
                self.tabs[i].scene.epochs.camera_generation += 1;
                Task::none()
            }
            SpaceMsg::CloseModelViewport => {
                let i = self.active_tab;
                self.tabs[i].scene.close_active_pane();
                self.tabs[i].scene.epochs.camera_generation += 1;
                self.sync_render_mode_to_active_tile(i);
                self.adopt_view_display(i);
                Task::none()
            }
            SpaceMsg::EnterViewport(handle) => {
                let i = self.active_tab;
                let context_changed = self.tabs[i].scene.session.active_viewport != Some(handle);
                // Ctrl+R and CHSPACE's target choice move within the command.
                let keep_command = std::mem::take(&mut self.viewport_switch_keeps_command)
                    || self.pending.chspace_pending.is_some();
                let cancel_task = if context_changed && !keep_command {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                let perf = crate::perf::enabled();
                let total = Instant::now();
                if context_changed {
                    self.tabs[i].scene.clear_preview_wire();
                }
                // Clear paper-space selection before entering model space.
                if !keep_command {
                    self.tabs[i].scene.session.deselect_all();
                }
                self.tabs[i].scene.session.active_viewport = Some(handle);
                // Fold a stale UTM saved view onto the effective (auto-fit)
                // centre so pan/zoom, paper↔model and the display all agree —
                // otherwise the camera auto-fits to the model while the cursor
                // math stays at the origin, jittering as pan toggles the two.
                let phase = Instant::now();
                self.tabs[i].scene.normalize_active_viewport_view();
                let normalize_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // Grid/snap follow the entered viewport.
                let phase = Instant::now();
                self.adopt_view_display(i);
                let display_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // Adopt the entered viewport's own per-viewport UCS.
                let phase = Instant::now();
                self.tabs[i].refresh_active_ucs();
                let ucs_ms = phase.elapsed().as_secs_f64() * 1000.0;
                let phase = Instant::now();
                self.refresh_properties();
                let properties_ms = phase.elapsed().as_secs_f64() * 1000.0;
                // The entered viewport is now the space being walked.
                self.walk_space_changed();
                self.command_line.push_output(crate::t!("MSPACE").as_ref());
                if perf {
                    crate::perf_record!(
                        "[perf] viewport-enter total={:.2}ms normalize={:.2}ms display={:.2}ms ucs={:.2}ms properties={:.2}ms handle={}",
                        total.elapsed().as_secs_f64() * 1000.0,
                        normalize_ms,
                        display_ms,
                        ucs_ms,
                        properties_ms,
                        handle.value(),
                    );
                }
                if context_changed {
                    self.sync_dyn_fields();
                }
                cancel_task
            }
            SpaceMsg::ExitViewport => {
                let i = self.active_tab;
                let context_changed = self.tabs[i].scene.session.active_viewport.is_some();
                let keep_command = std::mem::take(&mut self.viewport_switch_keeps_command);
                let cancel_task = if context_changed && !keep_command {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                if context_changed {
                    self.tabs[i].scene.clear_preview_wire();
                }
                // Clear model-space selection before returning to paper space.
                self.tabs[i].scene.session.deselect_all();
                self.tabs[i].scene.session.active_viewport = None;
                // Grid/snap return to the paper sheet's own state.
                self.adopt_view_display(i);
                // Paper space has no UCS — drop the viewport's UCS.
                self.tabs[i].refresh_active_ucs();
                self.refresh_properties();
                // Back on the sheet, the walk follows the space it belongs to.
                self.walk_space_changed();
                self.command_line.push_output(crate::t!("PSPACE").as_ref());
                if context_changed {
                    self.sync_dyn_fields();
                }
                cancel_task
            }
            SpaceMsg::MspaceCommand => {
                let i = self.active_tab;
                if self.tabs[i].scene.session.current_layout == "Model" {
                    self.command_line.push_error(
                        crate::t!("MS is only available in paper space layouts.").as_ref(),
                    );
                    return Task::none();
                }
                if self.tabs[i].scene.session.active_viewport.is_some() {
                    // Already in MSPACE — nothing to do.
                    return Task::none();
                }
                match self.tabs[i].scene.first_user_viewport() {
                    Some(handle) => Task::done(Message::Space(SpaceMsg::EnterViewport(handle))),
                    None => {
                        self.command_line
                            .push_error(crate::t!("No viewport found in this layout.").as_ref());
                        Task::none()
                    }
                }
            }
            SpaceMsg::PspaceCommand => Task::done(Message::Space(SpaceMsg::ExitViewport)),
        }
    }
}
