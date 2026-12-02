//! How the application handles `BackgroundMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::BackgroundMsg;

impl OpenCADStudio {
    pub(super) fn update_background(&mut self, msg: BackgroundMsg) -> Task<Message> {
        match msg {
            BackgroundMsg::GraphFileRead(read) => self.finish_graph_file_read(*read),
            BackgroundMsg::GraphLoadRead(tab_id, generation, read) => {
                self.finish_control_graph_load(tab_id, generation, read)
            }
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundMsg::OleEditPoll => self.poll_ole_edits(),
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundMsg::OleEditRendered(tab, handle, result) => {
                self.on_ole_edit_rendered(tab, handle, result)
            }
            #[cfg(target_arch = "wasm32")]
            BackgroundMsg::OleEditPoll | BackgroundMsg::OleEditRendered(..) => Task::none(),
            BackgroundMsg::InteractionIndexReady {
                document_generation,
                model_space,
                tab_id,
                epoch,
                source,
                wires,
                index,
                build_ms,
            } => {
                if self.interaction_index.active_interaction_index == Some((tab_id, epoch, source)) {
                    self.interaction_index.active_interaction_index = None;
                }
                let installed = self
                    .tabs
                    .iter()
                    .position(|tab| {
                        tab.id == tab_id && tab.document_generation == document_generation
                    })
                    .is_some_and(|i| {
                        self.tabs[i]
                            .scene
                            .install_prepared_interaction_index_for_space(
                                epoch, source, wires, index, model_space,
                            )
                    });
                if crate::perf::enabled() {
                    crate::perf_record!(
                        "[perf] interaction-index-bg {:>7.1}ms installed={installed}",
                        build_ms,
                    );
                }
                while let Some((
                    queued_tab,
                    queued_epoch,
                    queued_source,
                    queued_wires,
                    screen_height,
                )) = self.interaction_index.queued_interaction_indices.pop_front()
                {
                    let Some(i) = self.tabs.iter().position(|tab| tab.id == queued_tab) else {
                        continue;
                    };
                    if self.tabs[i].scene.epochs.geometry_epoch != queued_epoch
                        || queued_wires.as_ptr() as usize != queued_source
                    {
                        continue;
                    }
                    let Some(wires) = queued_wires.upgrade() else {
                        continue;
                    };
                    if let Some(task) = self.prepare_interaction_index_task(i, wires, screen_height)
                    {
                        return task;
                    }
                }
                Task::none()
            }
            BackgroundMsg::BackgroundIoFinished(result, reopen_plot) => {
                // Same reporting as a foreground plot, so a background preview
                // opens its Plot Preview window too.
                self.report_plot_result(result, reopen_plot);
                Task::none()
            }
            BackgroundMsg::BackgroundTaskFailed { context, detail } => {
                self.command_line
                    .push_error(crate::tf!("{context} failed: {detail}").as_ref());
                if context == crate::app::commands::GEOMETRY_CLEANUP_SCAN_TASK {
                    self.geometry_cleanup_stop_scan();
                }
                Task::none()
            }
            BackgroundMsg::UnderlayRastersDrawn(tab_id, generation, done) => {
                self.finish_underlay_reseed(tab_id, generation, *done);
                Task::none()
            }
            BackgroundMsg::PointCloudRead(done) => {
                self.finish_point_cloud_display_read(&done);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            BackgroundMsg::EmbedImageRead(tab_id, generation, read) => {
                self.finish_control_embed_image(tab_id, generation, *read);
                Task::none()
            }

            // ── Print to system printer ───────────────────────────────────────
        }
    }
}
