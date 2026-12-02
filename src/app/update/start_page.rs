//! How the application handles `StartPageMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::StartPageMsg;

impl OpenCADStudio {
    pub(super) fn update_start_page(&mut self, msg: StartPageMsg) -> Task<Message> {
        match msg {
            StartPageMsg::StartSectionSelect(section) => {
                self.start_page.start_section = section;
                self.save_config();
                Task::none()
            }
            StartPageMsg::Limit(limit) => {
                self.set_recent_limit(limit);
                // Resync the input box to the clamped, applied value.
                self.recent.recent_limit_input = self.recent.recent_limit.to_string();
                Task::none()
            }
            StartPageMsg::View(view) => {
                self.recent.recent_view = view;
                self.save_config();
                Task::none()
            }
            StartPageMsg::StartTemplates(open) => {
                self.start_page.start_templates = open.then(|| self.template_folder_files());
                if self.start_page.start_templates.as_ref().is_some_and(Vec::is_empty) {
                    // No folder of templates: ask for one the usual way.
                    self.start_page.start_templates = None;
                    return self.dispatch_command("NEW");
                }
                Task::none()
            }
            StartPageMsg::PatronsFetched(Ok(names)) => {
                // Merge the hand-maintained supporters and rank everyone by
                // amount (also sorts the web list, which arrives unsorted).
                self.start_feeds.patrons = crate::patreon::merge_manual(names);
                Task::none()
            }
            // No token / offline: still show any hand-maintained supporters
            // (Start page shows a "Support on Patreon" prompt when empty).
            StartPageMsg::PatronsFetched(Err(_)) => {
                self.start_feeds.patrons = crate::patreon::merge_manual(Vec::new());
                Task::none()
            }
            StartPageMsg::VideosFetched(Ok(videos)) => {
                self.start_feeds.videos_loading = false;
                self.set_videos(videos);
                Task::none()
            }
            // Offline / markup change: keep whatever the on-disk cache seeded.
            StartPageMsg::VideosFetched(Err(_)) => {
                self.start_feeds.videos_loading = false;
                Task::none()
            }
            StartPageMsg::DiscussionsFetched(Ok(discussions)) => {
                self.start_feeds.discussions_loading = false;
                self.start_feeds.discussions = discussions;
                Task::none()
            }
            // Offline: keep the native cache (web leaves the panel empty).
            StartPageMsg::DiscussionsFetched(Err(_)) => {
                self.start_feeds.discussions_loading = false;
                Task::none()
            }
        }
    }
}
