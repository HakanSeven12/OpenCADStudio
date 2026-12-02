//! How the application handles `PerfMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::PerfMsg;

impl OpenCADStudio {
    pub(super) fn update_perf(&mut self, msg: PerfMsg) -> Task<Message> {
        match msg {
            PerfMsg::Copy => {
                let text = crate::perf::snapshot_text();
                if text.is_empty() {
                    Task::none()
                } else {
                    crate::sys::clipboard_write(text)
                }
            }
            PerfMsg::Clear => {
                crate::perf::clear();
                Task::none()
            }
        }
    }
}
