//! How the application handles `WindowMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::WindowMsg;

impl OpenCADStudio {
    pub(super) fn update_window(&mut self, msg: WindowMsg) -> Task<Message> {
        match msg {
            WindowMsg::RetryWindowView(window_id) => {
                self.lifecycle.failed_views
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .retain(|failed| *failed != window_id);
                Task::none()
            }
            WindowMsg::CloseRequested(id) => {
                if self.windows.main_window == Some(id) {
                    // A plain quit after a cancelled Restart quits only.
                    #[cfg(not(target_arch = "wasm32"))]
                    super::super::RESTART_AFTER_EXIT.store(false, std::sync::atomic::Ordering::Relaxed);
                    return self.request_quit_with_block_edits();
                }
                #[cfg(not(target_arch = "wasm32"))]
                return self.os_window_close_requested(id);
                #[cfg(target_arch = "wasm32")]
                Task::none()
            }
            // The ribbon knows the window's width from the start, not only
            // after the first resize.
            WindowMsg::Opened(id, w, h) => {
                if Some(id) == self.windows.main_window {
                    let resized = self.update(Message::Window(WindowMsg::Resized(w, h)));
                    // The drawn maximize button answers as the system's own,
                    // for the Snap Layouts flyout.
                    #[cfg(target_os = "windows")]
                    if self.draws_title_bar() {
                        use iced::window::raw_window_handle::RawWindowHandle;
                        let snap = iced::window::run(id, |window| {
                            if let Ok(handle) = window.window_handle() {
                                if let RawWindowHandle::Win32(handle) = handle.as_raw() {
                                    // Without it the app draws the edges
                                    // and the button stays its own.
                                    if !crate::ui::title_bar::windows::install(handle.hwnd.get()) {
                                        log::warn!("title bar: subclassing the main window failed");
                                    }
                                }
                            }
                        })
                        .discard();
                        return Task::batch([resized, snap]);
                    }
                    return resized;
                }
                Task::none()
            }
            WindowMsg::Resized(w, h) => {
                self.vp_size = ((w - 440.0).max(200.0), h);
                self.win_size = (w, h);
                self.ribbon.set_window_size((w, h));
                // A resize may have maximized or restored the window (a
                // double click, a snap, the system menu): the title bar's
                // maximize button follows.
                match self.windows.main_window {
                    Some(id) if self.draws_title_bar() => {
                        iced::window::is_maximized(id).map(|max| {
                            Message::TitleBar(crate::ui::title_bar::TitleBarMsg::Maximized(max))
                        })
                    }
                    _ => Task::none(),
                }
            }
        }
    }
}
