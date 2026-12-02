//! How the application handles `UpdateMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::UpdateMsg;

impl OpenCADStudio {
    pub(super) fn update_app_update(&mut self, msg: UpdateMsg) -> Task<Message> {
        match msg {
            // ── Page Setup ────────────────────────────────────────────────
            UpdateMsg::CheckResult(latest) => {
                let Some(info) = latest else {
                    return Task::none();
                };
                self.lifecycle.update_notice_version = Some(info.version);
                self.lifecycle.update_notice_body = Some(info.body);
                self.pending.pending_startup_modals
                    .push_back(super::super::ModalKind::UpdateNotice);
                Task::none()
            }
            UpdateMsg::CheckManual(latest) => {
                let Some(info) = latest else {
                    self.command_line.push_output(&crate::tr!(
                        "view",
                        "no-newer-release",
                        version = env!("OCS_APP_VERSION")
                    ));
                    return Task::none();
                };
                self.lifecycle.update_notice_version = Some(info.version);
                self.lifecycle.update_notice_body = Some(info.body);
                self.active_modal = Some(super::super::ModalKind::UpdateNotice);
                self.reset_modal_geometry();
                Task::none()
            }
            UpdateMsg::NoticeClose => {
                self.close_active_modal();
                Task::none()
            }
            UpdateMsg::NoticeOpenRelease => {
                let open =
                    crate::sys::open_url(crate::io::update_check::DOWNLOAD_PAGE, self.windows.main_window);
                self.close_active_modal();
                open
            }
        }
    }
}
