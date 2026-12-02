//! How the application handles `SpaceMouseMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::SpaceMouseMsg;

impl OpenCADStudio {
    pub(super) fn update_space_mouse(&mut self, msg: SpaceMouseMsg) -> Task<Message> {
        match msg {
            SpaceMouseMsg::Wake => self.on_spacemouse_wake(),
            SpaceMouseMsg::Frame(time) => {
                self.space_mouse.spacemouse
                    .frame(time.saturating_duration_since(self.lifecycle.start).as_secs_f64() * 1000.);
                Task::none()
            }
            SpaceMouseMsg::Focus(id, focused) => {
                #[cfg(not(target_arch = "wasm32"))]
                let float = {
                    if focused {
                        self.windows.focused_window = Some(id);
                    } else if self.windows.focused_window == Some(id) {
                        self.windows.focused_window = None;
                    }
                    // Moving between the app's own windows sends Unfocused then
                    // Focused, so they end up floating again.
                    crate::app::tool_windows::float_os_windows(
                        &self.windows.os_windows,
                        focused,
                        self.windows.focused_window,
                    )
                };
                #[cfg(target_arch = "wasm32")]
                let float = Task::none();
                if Some(id) == self.windows.main_window {
                    self.space_mouse.spacemouse_focused = focused;
                    if !focused {
                        self.release_pointer_navigation();
                    }
                }
                // Key tips close when the window loses focus, and an Alt
                // held while it left or arrived (Alt+Tab, window activation)
                // no longer counts as a lone tap.
                crate::ui::ribbon::keytip_note_focus_changed();
                if !focused && self.ribbon.keytips_active() {
                    return Task::batch([float, self.hide_keytips()]);
                }
                float
            }
            SpaceMouseMsg::Enabled(enabled) => {
                self.prefs.spacemouse.enabled = enabled;
                Task::none()
            }
            SpaceMouseMsg::Mode(mode) => {
                self.prefs.spacemouse.mode = mode;
                Task::none()
            }
            SpaceMouseMsg::PanSpeed(speed) => {
                self.prefs.spacemouse.pan_speed = speed.clamp(10, 300);
                Task::none()
            }
            SpaceMouseMsg::PanReversed(reversed) => {
                self.prefs.spacemouse.pan_reversed = reversed;
                Task::none()
            }
            SpaceMouseMsg::Pause => {
                self.space_mouse.spacemouse_paused = !self.space_mouse.spacemouse_paused;
                Task::none()
            }
            SpaceMouseMsg::Preferences => {
                self.open_spacemouse_preferences();
                Task::none()
            }
            SpaceMouseMsg::DriverSettings => self.open_spacemouse_driver_settings(),
            SpaceMouseMsg::Details => {
                self.space_mouse.spacemouse_details = !self.space_mouse.spacemouse_details;
                Task::none()
            }
        }
    }
}
