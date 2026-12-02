//! How the application handles `WebMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::WebMsg;
use crate::ui::messages::PlatformMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::DocumentFileMsg;

impl OpenCADStudio {
    pub(super) fn update_web(&mut self, msg: WebMsg) -> Task<Message> {
        match msg {
            // Web: a per-script font arrived. The same bytes feed drawing text,
            // the UI renderer, and the navigation-cube label atlas.
            WebMsg::FontLoaded(script, res) => {
                match res {
                    Ok(bytes) => {
                        crate::scene::text::web_font::insert(script, Some(bytes));
                        crate::scene::text::ttf_glyph::clear_fallback_cache();
                        for tab in self.tabs.iter_mut() {
                            tab.scene.invalidate_text_geometry_dependencies();
                        }
                        return Task::done(Message::Platform(PlatformMsg::ApplyWebFont(script)));
                    }
                    Err(e) => {
                        crate::scene::text::web_font::insert(script, None);
                        self.command_line
                            .push_error(crate::tf!("Font load failed ({script:?}): {e}").as_ref());
                    }
                }
                Task::none()
            }
            WebMsg::UiFontLoaded(script, result) => {
                if let Err(error) = result {
                    self.command_line
                        .push_error(crate::tf!("Font load failed ({script:?}): {error}").as_ref());
                    return Task::none();
                }
                if script == crate::scene::text::web_font::primary_script() {
                    let family = iced::font::Family::name(script.family());
                    return iced::font::set_defaults(iced::Font::with_family(family), 16.0);
                }
                Task::none()
            }
            WebMsg::FieldPaste => {
                // The MText / inline-TEXT editors have their own web paste
                // paths — don't double-feed them.
                if self.mtext_editor.is_some() || self.text_inline.is_some() {
                    return self.on_paste_shortcut();
                }
                #[cfg(target_arch = "wasm32")]
                return Task::perform(
                    crate::sys::read_clipboard_text(),
                    |v0| Message::Web(WebMsg::FieldPasteText(v0)),
                );
                #[cfg(not(target_arch = "wasm32"))]
                Task::none()
            }
            WebMsg::FieldPasteText(text) => {
                #[cfg(target_arch = "wasm32")]
                if let Some(t) = &text {
                    crate::sys::synthesize_typing(t);
                }
                let _ = text;
                Task::none()
            }
            WebMsg::FieldCopy => {
                // Walk the widget tree for the focused text input's visible
                // text. iced calls `text_input` then `focusable` back-to-back
                // on the same widget, so remembering the last text seen pairs
                // it with the focus check. (An empty field reports its
                // placeholder — that's iced's "visible text" contract.)
                use iced::advanced::widget::operation::{Focusable, Outcome, TextInput};
                use iced::advanced::widget::{Id, Operation};
                #[derive(Default)]
                struct FocusedText {
                    last_text: Option<String>,
                    found: Option<String>,
                }
                impl Operation<Option<String>> for FocusedText {
                    fn text_input(
                        &mut self,
                        _id: Option<&Id>,
                        _bounds: iced::Rectangle,
                        state: &mut dyn TextInput,
                    ) {
                        self.last_text = Some(state.text().to_owned());
                    }
                    fn focusable(
                        &mut self,
                        _id: Option<&Id>,
                        _bounds: iced::Rectangle,
                        state: &mut dyn Focusable,
                    ) {
                        let text = self.last_text.take();
                        if state.is_focused() && self.found.is_none() {
                            self.found = text;
                        }
                    }
                    fn traverse(
                        &mut self,
                        operate: &mut dyn FnMut(&mut dyn Operation<Option<String>>),
                    ) {
                        operate(self);
                    }
                    fn finish(&self) -> Outcome<Option<String>> {
                        Outcome::Some(self.found.clone())
                    }
                }
                iced::advanced::widget::operate(FocusedText::default())
                    .map(|v0| Message::Web(WebMsg::FieldCopyText(v0)))
            }
            WebMsg::FieldCopyText(text) => {
                #[cfg(target_arch = "wasm32")]
                if let Some(t) = &text {
                    if !t.is_empty() {
                        crate::sys::write_clipboard_text(t);
                    }
                }
                let _ = text;
                Task::none()
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::FileDropped(name, bytes, restore_key, cache_recent) => {
                // A dropped IFC supplies or replaces a reference source.
                // It is not an editable CAD drawing to open in another tab.
                if crate::io::xref::ifc_slice::is_ifc(std::path::Path::new(&name)) {
                    crate::io::xref::register_source(&name, std::sync::Arc::new(bytes));
                    self.command_line.push_info(&crate::tr!(
                        "ifc2plan",
                        "web-source-registered",
                        name = name
                    ));
                    return Task::none();
                }
                // Bytes are already in hand (no picker round-trip), so this is
                // `on_open_file`'s web branch with the real name and size on
                // the overlay from the start. An open already in flight must
                // not be clobbered (its bytes are gone once dequeued), so the
                // entry goes back to the queue for the next poll tick.
                if self.file_jobs.opening.is_some() {
                    // A full queue rejects the bytes here; io-side console
                    // warning only (the drop path has no user-facing
                    // surface for rejections by design — see QUEUE_CAP).
                    let _ = match restore_key {
                        Some(key) => crate::io::web_drop::enqueue_restore(name, bytes, key),
                        None if cache_recent => crate::io::web_drop::enqueue_open(name, bytes),
                        None => crate::io::web_drop::enqueue_open_uncached(name, bytes),
                    };
                    return Task::none();
                }
                let state = std::sync::Arc::new(crate::io::OpenProgressState::new(
                    crate::app::OPEN_PHASE_READING,
                ));
                let open_id = self.next_open_id();
                // Identity, not display name: only this exact open may delete
                // the snapshot the restore came from.
                if let Some(key) = restore_key {
                    self.web.web_autosave_consumed = Some((key, open_id));
                }
                self.file_jobs.opening = Some(crate::app::OpenProgress {
                    id: open_id,
                    name: name.clone(),
                    source_path: Some(std::path::PathBuf::from(&name)),
                    size_bytes: bytes.len() as u64,
                    state: state.clone(),
                    started: Instant::now(),
                    recovery_error: None,
                    recovery_read_stats: None,
                    recovery_bytes: None,
                });
                Task::perform(
                    crate::loader::open_dropped(name, bytes, state, cache_recent),
                    move |outcome| Message::Web(WebMsg::FileOpened(open_id, outcome)),
                )
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::FileOpened(open_id, mut outcome) => {
                if self.file_jobs.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
                    return Task::none();
                }
                // A crash-recovery open settling here: success deletes its
                // OPFS snapshot (the only copy, kept until now); a parse
                // failure keeps it for the next boot. Either way the next
                // queued snapshot can be offered again.
                if self
                    .web.web_autosave_consumed
                    .as_ref()
                    .is_some_and(|(_, recorded)| *recorded == open_id)
                {
                    if outcome.result.is_ok() {
                        self.web_autosave_opened(&outcome.name);
                    } else {
                        self.web.web_autosave_consumed = None;
                        self.queue_next_web_autosave_prompt();
                    }
                }
                // A browser tab has a few GB of memory at most; a very large
                // drawing that fails here usually opens in the desktop app.
                const WEB_LARGE_DRAWING: u64 = 150 * 1024 * 1024;
                if outcome.result.is_err() && outcome.size_bytes > WEB_LARGE_DRAWING {
                    self.command_line.push_info(
                        crate::tf!(
                            "This drawing is {} MB, more than the browser version handles reliably. Open it in the desktop app.",
                            outcome.size_bytes / (1024 * 1024)
                        )
                        .as_ref(),
                    );
                }
                if let Some(opening) = self.file_jobs.opening.as_mut() {
                    opening.name = outcome.name.clone();
                    opening.source_path = Some(std::path::PathBuf::from(&outcome.name));
                    if outcome.size_bytes > 0 || opening.size_bytes == 0 {
                        opening.size_bytes = outcome.size_bytes;
                    }
                    opening.recovery_bytes = outcome.recovery_bytes.take();
                }
                if let Some(bytes) = outcome
                    .cache_bytes
                    .take()
                    .filter(|_| !crate::io::host_bridge::is_embed_mode())
                {
                    let name = outcome.name.clone();
                    return Task::perform(
                        async move {
                            let result =
                                crate::io::web_recent::store_open(&name, bytes, open_id).await;
                            (outcome, result)
                        },
                        move |(outcome, result)| Message::Web(WebMsg::FileCached(open_id, outcome, result)),
                    );
                }
                let recent_task = if outcome.record_recent && outcome.result.is_ok() {
                    self.push_recent(std::path::PathBuf::from(&outcome.name))
                } else {
                    Task::none()
                };
                let opened_task = self.update(Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, outcome.result)));
                Task::batch([recent_task, opened_task])
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::FileCached(open_id, outcome, cache_result) => {
                if self.file_jobs.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
                    return Task::none();
                }
                let recent_task = match cache_result {
                    Ok(()) => self.push_recent(std::path::PathBuf::from(&outcome.name)),
                    Err(error) => {
                        self.command_line.push_error(
                            crate::tf!(
                                "Opened drawing, but recent copy could not be stored: {error}"
                            )
                            .as_ref(),
                        );
                        Task::none()
                    }
                };
                let opened_task = self.update(Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, outcome.result)));
                Task::batch([recent_task, opened_task])
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::RecentStored(result) => match result {
                Ok(path) => self.push_recent(path),
                Err(error) => {
                    self.command_line.push_error(
                        crate::tf!("Saved download, but recent copy could not be stored: {error}")
                            .as_ref(),
                    );
                    Task::none()
                }
            },
            // The `?file=` boot deep link settled. Queued bytes are drained by
            // the control poll's drop queue like any drop — nothing to say
            // until that open starts (or its parse error surfaces there).
            #[cfg(target_arch = "wasm32")]
            WebMsg::LinkSettled(outcome) => {
                use crate::io::web_link::LinkOutcome;
                match outcome {
                    LinkOutcome::Queued => {}
                    LinkOutcome::Info(text) => self.command_line.push_info(&text),
                    LinkOutcome::Error(text) => self.command_line.push_error(&text),
                }
                Task::none()
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosavesScanned(result) => self.on_web_autosaves_scanned(result),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveRestore => self.on_web_autosave_restore(),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveRestoreAll => self.on_web_autosave_restore_all(),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveDiscard => self.on_web_autosave_discard(),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveDefer => self.on_web_autosave_defer(),
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveBytes(name, key, result) => {
                self.on_web_autosave_bytes(name, key, result)
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::AutosaveSnapshotFinished(result) => self.on_web_autosave_finished(result),
            // Web WBLOCK completion: the download is the only artifact of
            // the save — fire it even if the source tab was closed while
            // serialization ran — then reuse the WblockWriteFinished
            // bookkeeping for the command-line report.
            #[cfg(target_arch = "wasm32")]
            WebMsg::WblockSerialized {
                block_name,
                path,
                filename,
                result,
            } => {
                if let Ok(bytes) = &result {
                    crate::sys::download_bytes(&filename, bytes);
                }
                self.update(Message::Wblock(WblockMsg::WriteFinished(
                    block_name,
                    path,
                    result.map(|_| ()),
                )))
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveScreenshot {
                tab_id,
                filename,
                ext,
                version,
                bounds,
                screenshot,
            } => self.on_web_save_screenshot(tab_id, filename, ext, version, bounds, screenshot),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveSerialized {
                tab_id,
                filename,
                autosave_key,
                version,
                geometry_epoch,
                edit_revision,
                camera_generation,
                result,
            } => self.on_web_save_serialized(
                tab_id,
                filename,
                autosave_key,
                version,
                geometry_epoch,
                edit_revision,
                camera_generation,
                result,
            ),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveHandlePicked {
                tab_id,
                filename,
                ext,
                version,
                picked,
            } => self.on_web_save_handle_picked(tab_id, filename, ext, version, picked),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveWritten {
                tab_id,
                filename,
                autosave_key,
                version,
                geometry_epoch,
                edit_revision,
                camera_generation,
                result,
                bytes,
            } => self.on_web_save_written(
                tab_id,
                filename,
                autosave_key,
                version,
                geometry_epoch,
                edit_revision,
                camera_generation,
                result,
                bytes,
            ),
            #[cfg(target_arch = "wasm32")]
            WebMsg::SaveallSerialized { skipped, results } => {
                self.on_web_saveall_serialized(skipped, results)
            }
            #[cfg(target_arch = "wasm32")]
            WebMsg::ArchiveSerialized {
                cmd,
                zip_name,
                filename,
                deps,
                skipped,
                warnings,
                result,
            } => self.on_web_archive_serialized(
                cmd, zip_name, filename, deps, skipped, warnings, result,
            ),
        }
    }
}
