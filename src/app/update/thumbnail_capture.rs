//! How the application handles `ThumbnailCaptureMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ThumbnailCaptureMsg;

impl OpenCADStudio {
    pub(super) fn update_thumbnail_capture(&mut self, msg: ThumbnailCaptureMsg) -> Task<Message> {
        match msg {
            ThumbnailCaptureMsg::Frame => self.on_thumbnail_capture_frame(),
            ThumbnailCaptureMsg::Finished => {
                self.thumbnail_capture_clean = false;
                Task::none()
            }
        }
    }
}
