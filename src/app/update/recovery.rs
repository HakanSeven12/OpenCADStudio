//! How the application handles `RecoveryMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::RecoveryMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::DocumentFileMsg;

impl OpenCADStudio {
    pub(super) fn update_recovery(&mut self, msg: RecoveryMsg) -> Task<Message> {
        match msg {
            RecoveryMsg::Close => {
                self.close_active_modal();
                self.drain_pending_open()
            }
            RecoveryMsg::Attempt => {
                let open_id = self.next_open_id();
                let Some(opening) = self.file_jobs.opening.as_mut() else {
                    self.close_active_modal();
                    return Task::none();
                };
                let model_bg = self
                    .theme.default_bg_color
                    .unwrap_or_else(|| self.theme.model_space.resolve_model_bg(&self.theme.active_theme));
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(path) = opening.source_path.clone() {
                    let current_fingerprint =
                        crate::io::edit_lock::FileFingerprint::capture(&path).ok();
                    if current_fingerprint.as_ref() != opening.fingerprint.as_ref() {
                        let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
                            super::super::OPEN_PHASE_READING,
                        ));
                        opening.id = open_id;
                        opening.state = progress.clone();
                        opening.started = Instant::now();
                        opening.recovery_error = None;
                        opening.recovery_read_stats = None;
                        opening.fingerprint = current_fingerprint;
                        opening.size_bytes = std::fs::metadata(&path)
                            .map(|metadata| metadata.len())
                            .unwrap_or(0);
                        self.close_active_modal();
                        return Task::perform(
                            crate::loader::open_path_with_phase(path, progress, model_bg),
                            move |result| Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, result)),
                        );
                    }
                }
                let Some(initial_error) = opening.recovery_error.take() else {
                    self.close_active_modal();
                    return Task::none();
                };
                let initial_stats = opening.recovery_read_stats.take();
                let Some(path) = opening.source_path.clone() else {
                    // Nothing on disk to read again: the open fails with the
                    // strict read's error.
                    self.file_jobs.opening = None;
                    let e = initial_error;
                    self.command_line
                        .push_error(crate::tf!("Open failed: {e}").as_ref());
                    self.close_active_modal();
                    return self.drain_pending_open();
                };
                let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
                    super::super::OPEN_PHASE_READING,
                ));
                opening.id = open_id;
                opening.state = progress.clone();
                opening.started = Instant::now();
                #[cfg(target_arch = "wasm32")]
                let recovery_bytes = opening.recovery_bytes.take();
                self.close_active_modal();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(
                        crate::loader::recover_path_with_phase(
                            path,
                            progress,
                            model_bg,
                            initial_error,
                            initial_stats,
                        ),
                        move |result| Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, result)),
                    )
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = model_bg;
                    let Some(bytes) = recovery_bytes else {
                        self.file_jobs.opening = None;
                        return self.drain_pending_open();
                    };
                    Task::perform(
                        crate::loader::recover_web_bytes(
                            path.to_string_lossy().into_owned(),
                            bytes,
                            progress,
                            initial_error,
                            initial_stats,
                        ),
                        move |outcome| Message::Web(WebMsg::FileOpened(open_id, outcome)),
                    )
                }
            }
            RecoveryMsg::Decline => {
                let declined = self.file_jobs.opening.take();
                self.close_active_modal();
                if let Some(opening) = declined {
                    self.command_line
                        .push_info(crate::tf!("Recovery cancelled: \"{}\"", opening.name).as_ref());
                }
                self.drain_pending_open()
            }
            RecoveryMsg::SaveAs => {
                if !self.pending.pending_opens.is_empty() {
                    self.close_active_modal();
                    return self.drain_pending_open();
                }
                let Some(tab_id) = self
                    .file_jobs.recovery_report
                    .as_ref()
                    .and_then(|report| report.tab_id)
                else {
                    self.close_active_modal();
                    return Task::none();
                };
                let Some(i) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
                    self.close_active_modal();
                    return Task::none();
                };
                self.close_active_modal();
                self.active_tab = i;
                self.open_save_dialog_window(i)
            }
            RecoveryMsg::ShowLog => {
                let Some(report) = self.file_jobs.recovery_report.as_ref() else {
                    return Task::none();
                };
                #[cfg(not(target_arch = "wasm32"))]
                {
                    if let Some(path) = &report.log_path {
                        if let Err(error) = crate::sys::reveal_in_file_manager(path) {
                            self.command_line.push_error(
                                crate::tf!("Could not show recovery log: {error}").as_ref(),
                            );
                        }
                    }
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let name = report.suggested_download_name();
                    let body = report.log_text(&crate::BUILD_INFO);
                    crate::sys::download_bytes(&name, body.as_bytes());
                }
                Task::none()
            }
        }
    }
}
