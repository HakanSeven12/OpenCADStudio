//! How the application handles `RecentMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::RecentMsg;

impl OpenCADStudio {
    pub(super) fn update_recent(&mut self, msg: RecentMsg) -> Task<Message> {
        match msg {
            RecentMsg::Remove(path) => {
                self.remove_recent(&path);
                Task::none()
            }
            RecentMsg::TogglePin(path) => {
                self.toggle_recent_pin(&path);
                Task::none()
            }
            RecentMsg::LimitInput(s) => {
                // Keep only digits while typing; applied on Enter (SetRecentLimit).
                self.recent.recent_limit_input = s.chars().filter(|c| c.is_ascii_digit()).collect();
                Task::none()
            }
            RecentMsg::ThumbsLoaded(thumbs) => {
                for (path, handle) in thumbs {
                    self.recent_thumbs.insert(path, handle);
                }
                Task::none()
            }
        }
    }
}
