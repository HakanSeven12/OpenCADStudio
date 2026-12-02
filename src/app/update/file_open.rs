//! How the application handles `FileOpenMsg`, the messages of `crate::ui::messages`.

use super::*;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::DocumentFileMsg;

impl OpenCADStudio {
    pub(super) fn update_file_open(&mut self, msg: FileOpenMsg) -> Task<Message> {
        match msg {
            FileOpenMsg::OpenFile => self.on_open_file(),
            FileOpenMsg::OpenPathPicked(None) => Task::none(),
            FileOpenMsg::OpenUrl(url) => crate::sys::open_url(&url, self.windows.main_window),
            FileOpenMsg::OpenRecent(path) => {
                // Opened from the application menu, which closes.
                self.ribbon.close_app_menu();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // Recents are read from disk every save → the path may be
                    // stale. Skip silently if the file no longer exists; the
                    // entry stays in the list so the user can clean it up.
                    match std::fs::metadata(&path) {
                        Ok(m) => self.update(Message::FileOpen(FileOpenMsg::OpenPathPicked(Some((path, m.len()))))),
                        Err(_) => {
                            self.command_line.push_error(
                                crate::tf!("Recent file no longer exists: {}", path.display())
                                    .as_ref(),
                            );
                            Task::none()
                        }
                    }
                }

                #[cfg(target_arch = "wasm32")]
                {
                    if let Some(idx) = self.tab_showing(&path) {
                        return self.update(Message::Tab(TabMsg::Switch(idx)));
                    }
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    // The start page stays clickable under the open overlay,
                    // so a recent can race an in-flight open and clobber it
                    // (its WebFileOpened then fails the id check and the
                    // bytes are lost) — refuse like on_open_file does.
                    if self.file_jobs.opening.is_some() {
                        self.command_line
                            .push_info(crate::t!("An open is already in progress.").as_ref());
                        return Task::none();
                    }
                    let state = std::sync::Arc::new(crate::io::OpenProgressState::new(
                        crate::app::OPEN_PHASE_READING,
                    ));
                    let open_id = self.next_open_id();
                    self.file_jobs.opening = Some(crate::app::OpenProgress {
                        id: open_id,
                        name,
                        source_path: Some(path.clone()),
                        size_bytes: 0,
                        state: state.clone(),
                        started: Instant::now(),
                        recovery_error: None,
                        recovery_read_stats: None,
                        recovery_bytes: None,
                    });
                    Task::perform(crate::loader::open_recent_web(path, state), move |outcome| {
                        Message::Web(WebMsg::FileOpened(open_id, outcome))
                    })
                }
            }
            FileOpenMsg::OpenExternal(path) => {
                // A second launch forwarded this drawing. Route it through
                // `OpenRecent` so the redirect and a cold start share one path:
                // it stats the file and reports a missing one visibly, instead
                // of a boot that appears to do nothing.
                //
                // Raising is best-effort and cannot be made reliable from here.
                // `gain_focus` reaches winit's `focus_window`, which on Wayland
                // has an empty body — it is `request_user_attention` that walks
                // the xdg-activation path, and it mints its token without a seat
                // serial, which a compositor may refuse to honour. So expect an
                // attention mark rather than a raise on Wayland; X11 does raise.
                // A real raise needs the activation token from the launching
                // process, and neither iced 0.14 nor winit 0.30 can apply one to
                // an existing window.
                let raise = match self.windows.main_window {
                    Some(id) => Task::batch([
                        iced::window::gain_focus(id),
                        iced::window::request_user_attention(
                            id,
                            Some(iced::window::UserAttention::Critical),
                        ),
                    ]),
                    None => Task::none(),
                };
                if self.file_jobs.opening.is_some() || self.dialog_open(super::super::ModalKind::Recovery) {
                    self.pending.pending_opens.push_back(path);
                    raise
                } else if let Some(idx) = self.tab_showing(&path) {
                    Task::batch([raise, self.update(Message::Tab(TabMsg::Switch(idx)))])
                } else {
                    Task::batch([raise, self.update(Message::FileOpen(FileOpenMsg::OpenRecent(path)))])
                }
            }
            FileOpenMsg::OpenPathPicked(Some((path, size_bytes))) => {
                // SDI 1: one drawing at a time, so the current one closes first.
                let i = self.active_tab;
                let sdi_close = if self.sdi && !self.tabs[i].is_start {
                    if self.tabs[i].dirty {
                        self.command_line.push_error(
                            crate::tf!(
                                "SDI: save or close \"{}\" before opening another drawing.",
                                self.tabs[i].tab_title
                            )
                            .as_ref(),
                        );
                        return Task::none();
                    }
                    self.on_tab_close(i)
                } else {
                    Task::none()
                };
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "unknown".into());
                let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
                    super::super::OPEN_PHASE_READING,
                ));
                let open_id = self.next_open_id();
                self.file_jobs.opening = Some(super::super::OpenProgress {
                    id: open_id,
                    name: name.clone(),
                    source_path: Some(path.clone()),
                    size_bytes,
                    state: progress.clone(),
                    started: Instant::now(),
                    recovery_error: None,
                    recovery_read_stats: None,
                    #[cfg(target_arch = "wasm32")]
                    recovery_bytes: None,
                    #[cfg(not(target_arch = "wasm32"))]
                    fingerprint: crate::io::edit_lock::FileFingerprint::capture(&path).ok(),
                });
                let size_label = format_size(size_bytes);
                self.command_line
                    .push_info(crate::tf!("Opening \"{name}\" ({size_label})…").as_ref());
                let model_bg = self
                    .theme.default_bg_color
                    .unwrap_or_else(|| self.theme.model_space.resolve_model_bg(&self.theme.active_theme));
                Task::batch([
                    sdi_close,
                    Task::perform(
                        crate::loader::open_path_with_phase(path, progress, model_bg),
                        move |result| Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, result)),
                    ),
                ])
            }
            FileOpenMsg::OpenCancel => {
                #[cfg(target_arch = "wasm32")]
                crate::io::cancel_active_parse_workers();
                #[cfg(target_arch = "wasm32")]
                let cancelled_id = self.file_jobs.opening.as_ref().map(|opening| opening.id);
                if let Some(p) = self.file_jobs.opening.take() {
                    self.command_line
                        .push_info(crate::tf!("Open cancelled: \"{}\"", p.name).as_ref());
                }
                // A cancelled recovered open keeps its snapshot (re-offered
                // next boot — it is the only copy); the remaining queued
                // snapshots can still be offered this session. Match on the
                // open's id so cancelling an unrelated open leaves a pending
                // restore marker alone.
                #[cfg(target_arch = "wasm32")]
                if cancelled_id.is_some_and(|id| {
                    self.web.web_autosave_consumed
                        .as_ref()
                        .is_some_and(|(_, recorded)| *recorded == id)
                }) && self.web.web_autosave_consumed.take().is_some()
                {
                    self.queue_next_web_autosave_prompt();
                }
                self.drain_pending_open()
            }
            FileOpenMsg::OpenFolder(path) => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    // The fonts folder exists only once something is put in it.
                    let _ = std::fs::create_dir_all(&path);
                    crate::sys::open_local_path(std::path::Path::new(&path), None)
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = path;
                    Task::none()
                }
            }
        }
    }
}
