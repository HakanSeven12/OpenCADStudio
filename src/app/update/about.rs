//! How the application handles `AboutMsg`, the messages of `crate::ui::window::about`.

use super::*;
use crate::ui::window::about::AboutMsg;

impl OpenCADStudio {
    pub(super) fn update_about(&mut self, msg: AboutMsg) -> Task<Message> {
        match msg {
            AboutMsg::Open => {
                self.active_modal = Some(super::super::ModalKind::About);
                Task::none()
            }
            AboutMsg::GpuWarningOpen => {
                self.active_modal = Some(super::super::ModalKind::GpuWarning);
                Task::none()
            }
            AboutMsg::GpuWarningSilence => {
                self.prefs.gpu_warning_silenced = self.gpu.gpu_status.identity().unwrap_or_default();
                self.close_active_modal();
                Task::none()
            }
            AboutMsg::CopyInfo => {
                let info = crate::ui::window::about::report(&crate::BUILD_INFO);
                crate::sys::clipboard_write(info)
            }
            AboutMsg::DonationPromptDonate => {
                self.close_active_modal();
                self.dispatch_families("DONATE", self.active_tab)
                    .unwrap_or_else(Task::none)
            }
        }
    }
}
