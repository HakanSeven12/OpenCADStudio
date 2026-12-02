//! How the application handles `OsWindowMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::OsWindowMsg;

impl OpenCADStudio {
    pub(super) fn update_os_window(&mut self, msg: OsWindowMsg) -> Task<Message> {
        match msg {
            OsWindowMsg::Closed(id) => {
                // Closing the main window exits; a window of its own (a tool
                // dialog or pallet) only goes away.
                if self.windows.main_window == Some(id) {
                    return self.exit_app();
                }
                #[cfg(not(target_arch = "wasm32"))]
                self.os_window_closed(id);
                Task::none()
            }

            // ── Layer panel messages ───────────────────────────────────────
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Return(id) => self.return_os_window(id),
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Key(id, key) => self.os_window_key(id, key),
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Resized(id, w, h) => {
                self.os_window_resized(id, w, h);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Moved(id, at) => {
                self.os_window_moved(id, at);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            OsWindowMsg::Scale(id, scale) => self.os_window_scale(id, scale),
            #[cfg(target_arch = "wasm32")]
            OsWindowMsg::Return(_)
            | OsWindowMsg::Key(..)
            | OsWindowMsg::Resized(..)
            | OsWindowMsg::Moved(..)
            | OsWindowMsg::Scale(..) => Task::none(),
        }
    }
}
