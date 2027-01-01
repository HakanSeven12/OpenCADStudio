//! Recent-files list backing the Start page's Recent Documents panel. The list
//! itself lives in the consolidated app config (native `settings.json` or web
//! `localStorage`, in the "recent" section); this module mutates the in-memory
//! list, persists it via `save_config`, and evicts matching web OPFS copies.

use super::OpenCADStudio;
use std::path::{Path, PathBuf};
use crate::ui::messages::RecentMsg;

/// Bounds and default for how many recent files are kept.
pub(super) const RECENT_MIN: usize = 5;
pub(super) const RECENT_MAX: usize = 100;
pub(super) use ocs_prefs::config::RECENT_DEFAULT;

impl OpenCADStudio {
    /// Record a freshly opened file at the top of the recents list. Returns
    /// the background task that decodes its thumbnail.
    pub(super) fn push_recent(&mut self, path: PathBuf) -> iced::Task<crate::app::Message> {
        self.recent_thumbs.remove(&path);
        // A drawing opened without a dialog (Start page, command line, drop)
        // also decides where the next dialog starts (discussion #6517).
        #[cfg(not(target_arch = "wasm32"))]
        crate::config::remember_dialog_dir(&path);
        // A pinned file keeps its place; any other goes to the top of the
        // unpinned ones.
        if !self.recent.recent_files[..self.recent.recent_pinned].contains(&path) {
            self.recent.recent_files.retain(|r| r != &path);
            self.recent.recent_files.insert(self.recent.recent_pinned, path);
        }
        self.evict_recent();
        self.save_config();
        self.refresh_recent_thumbs()
    }

    /// Decode any not-yet-cached DWG preview thumbnails for the current
    /// recents on a background thread, delivering them via
    /// [`|v0| Message::Recent(RecentMsg::ThumbsLoaded(v0))`]. The synchronous version of this ran on
    /// the boot path and stalled the first frame for as long as it took to
    /// parse every recent DWG's preview — the Start page appeared seconds
    /// late. Cached per path (a `None` result is cached too); safe to call
    /// repeatedly.
    pub(super) fn refresh_recent_thumbs(&mut self) -> iced::Task<crate::app::Message> {
        #[cfg(target_arch = "wasm32")]
        if crate::io::host_bridge::is_embed_mode() {
            return iced::Task::none();
        }
        let missing: Vec<std::path::PathBuf> = self
            .recent.recent_files
            .iter()
            .filter(|p| !self.recent_thumbs.contains_key(*p))
            .cloned()
            .collect();
        if missing.is_empty() {
            return iced::Task::none();
        }
        #[cfg(target_arch = "wasm32")]
        {
            return iced::Task::perform(
                async move {
                    let mut thumbnails = Vec::with_capacity(missing.len());
                    for path in missing {
                        let handle = if let Some(name) = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                        {
                            crate::io::web_recent::read_thumbnail(&name)
                                .await
                                .ok()
                                .flatten()
                                .map(|thumbnail| {
                                    iced::widget::image::Handle::from_rgba(
                                        thumbnail.width,
                                        thumbnail.height,
                                        thumbnail.rgba,
                                    )
                                })
                        } else {
                            None
                        };
                        thumbnails.push((path, handle));
                    }
                    thumbnails
                },
                |v0| crate::app::Message::Recent(RecentMsg::ThumbsLoaded(v0)),
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (tx, rx) = iced::futures::channel::oneshot::channel();
            std::thread::spawn(move || {
                let thumbs: Vec<_> = missing
                    .into_iter()
                    .map(|p| {
                        let h = crate::io::thumbnail::read_handle(&p);
                        (p, h)
                    })
                    .collect();
                let _ = tx.send(thumbs);
            });
            iced::Task::perform(
                async move { rx.await.unwrap_or_default() },
                |v0| crate::app::Message::Recent(RecentMsg::ThumbsLoaded(v0)),
            )
        }
    }

    /// Drop a path from the recents list (manual removal from the Start page).
    pub(super) fn remove_recent(&mut self, path: &Path) {
        if let Some(i) = self.recent.recent_files.iter().position(|r| r == path) {
            self.recent.recent_files.remove(i);
            if i < self.recent.recent_pinned {
                self.recent.recent_pinned -= 1;
            }
        }
        self.recent_thumbs.remove(path);
        remove_cached_copies([path.to_path_buf()]);
        self.save_config();
    }

    /// Drop every unpinned file from the recents list; pinned ones stay.
    pub(super) fn clear_unpinned_recent(&mut self) {
        let cleared = self.recent.recent_files.split_off(self.recent.recent_pinned.min(self.recent.recent_files.len()));
        for path in &cleared {
            self.recent_thumbs.remove(path);
        }
        remove_cached_copies(cleared);
        self.save_config();
    }

    /// Set how many recent files are kept, trim the current list to fit, and
    /// persist both.
    pub(super) fn set_recent_limit(&mut self, limit: usize) {
        self.recent.recent_limit = limit.clamp(RECENT_MIN, RECENT_MAX);
        self.evict_recent();
        self.save_config();
    }

    /// Pin a recent file (it moves to the bottom of the pinned ones), or
    /// unpin it (it moves to the top of the unpinned ones), and persist.
    pub(super) fn toggle_recent_pin(&mut self, path: &Path) {
        let Some(i) = self.recent.recent_files.iter().position(|r| r == path) else {
            return;
        };
        let file = self.recent.recent_files.remove(i);
        if i < self.recent.recent_pinned {
            self.recent.recent_pinned -= 1;
            self.recent.recent_files.insert(self.recent.recent_pinned, file);
        } else {
            self.recent.recent_files.insert(self.recent.recent_pinned, file);
            self.recent.recent_pinned += 1;
        }
        self.save_config();
    }

    /// Drop the unpinned files past the limit; pinned files do not count.
    fn evict_recent(&mut self) {
        let keep = (self.recent.recent_pinned + self.recent.recent_limit).min(self.recent.recent_files.len());
        let evicted = self.recent.recent_files.split_off(keep);
        for path in &evicted {
            self.recent_thumbs.remove(path);
        }
        remove_cached_copies(evicted);
    }
}

fn remove_cached_copies(paths: impl IntoIterator<Item = PathBuf>) {
    #[cfg(not(target_arch = "wasm32"))]
    let _ = paths;

    #[cfg(target_arch = "wasm32")]
    if !crate::io::host_bridge::is_embed_mode() {
        for path in paths {
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            wasm_bindgen_futures::spawn_local(async move {
                let _ = crate::io::web_recent::remove(&name).await;
            });
        }
    } else {
        let _ = paths;
    }
}
