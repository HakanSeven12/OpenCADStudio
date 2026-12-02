//! How the application handles `GestureMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::GestureMsg;

impl OpenCADStudio {
    pub(super) fn update_gesture(&mut self, msg: GestureMsg) -> Task<Message> {
        match msg {
            GestureMsg::TrackpadPinch(magnification) => self.on_pinch_zoom(magnification),
            GestureMsg::Touch(event) => self.on_touch(event),
        }
    }
}
