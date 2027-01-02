//! How the application handles opening, importing, saving and recovering drawings, external references, undo and redo, images, PDF, recent files, scripts and file associations.

use super::*;
use ocs_model::media::image_source::DecodedImage;
use crate::modules::draw::draw::raster_image::ImageCommand;
use crate::ui::messages::AttachFileMsg;
use crate::ui::messages::DocumentFileMsg;
use crate::ui::messages::ExternalChangeMsg;
use crate::ui::messages::FileAssociationMsg;
use crate::ui::messages::FileImportMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::ImageMsg;
use crate::ui::messages::ModelExchangeMsg;
use crate::ui::messages::PdfMsg;
use crate::ui::messages::RecentMsg;
use crate::ui::messages::RecoveryMsg;
use crate::ui::messages::SaveMsg;
use crate::ui::messages::SaveWarningMsg;
use crate::ui::messages::ScriptMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::ThumbnailCaptureMsg;
use crate::ui::messages::UnsavedDialogMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
use crate::ui::window::xref_manager::XrefMsg;

// ── file_open ──
// How the application handles `FileOpenMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_file_open(&mut self, msg: FileOpenMsg) -> Task<Message> {
        match msg {
            FileOpenMsg::OpenFile => self.on_open_file(),
            FileOpenMsg::OpenPathPicked(None) => {
                // Without a dialog the file can still be named.
                self.report_missing_file_dialog();
                #[cfg(not(target_arch = "wasm32"))]
                if crate::sys::dialog_watch::last_failed() && self.tabs[self.active_tab].active_cmd.is_none() {
                    self.ask_drawing_to_open();
                }
                Task::none()
            }
            FileOpenMsg::OpenUrl(url) => crate::sys::open_url(&url, self.windows.main_window),
            FileOpenMsg::OpenRecent(path) => self.on_file_open_open_recent(path),
            FileOpenMsg::OpenExternal(path) => self.on_file_open_open_external(path),
            FileOpenMsg::OpenPathPicked(Some((path, size_bytes))) => self.on_file_open_open_path_picked(path, size_bytes),
            FileOpenMsg::OpenCancel => self.on_file_open_open_cancel(),
            FileOpenMsg::OpenFolder(path) => Self::on_file_open_open_folder(path),
        }
    }

    /// Open a path from the Start tab's recent-documents list (skips the
    /// file picker; the path is already known).
    fn on_file_open_open_recent(&mut self, path: std::path::PathBuf) -> Task<Message> {
        // Opened from the application menu, which closes.
        self.ribbon.close_app_menu();
        #[cfg(not(target_arch = "wasm32"))]
        {
            // Recents are read from disk every save → the path may be
            // stale. Skip silently if the file no longer exists; the
            // entry stays in the list so the user can clean it up.
            match std::fs::metadata(&path) {
                Ok(m) => self.update(Message::FileOpen(FileOpenMsg::OpenPathPicked(Some(
                    (path, m.len()),
                )))),
                Err(_) => {
                    self.command_line.push_error(
                        crate::tf!("Recent file no longer exists: {}", path.display())
                            .as_ref(),
                    );
                    self.stop_script_after_failed_open();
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
            Task::perform(
                crate::loader::open_recent_web(path, state),
                move |outcome| Message::Web(WebMsg::FileOpened(open_id, outcome)),
            )
        }
    }

    /// A second launch handed us a drawing to open (single instance). Queued
    /// behind any open already in flight — see `pending_opens`.
    fn on_file_open_open_external(&mut self, path: std::path::PathBuf) -> Task<Message> {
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
        if self.file_jobs.opening.is_some()
            || self.dialog_open(super::super::ModalKind::Recovery)
        {
            self.pending.pending_opens.push_back(path);
            raise
        } else if let Some(idx) = self.tab_showing(&path) {
            Task::batch([raise, self.update(Message::Tab(TabMsg::Switch(idx)))])
        } else {
            Task::batch([
                raise,
                self.update(Message::FileOpen(FileOpenMsg::OpenRecent(path))),
            ])
        }
    }

    /// File picker returned. `Some((path, size_in_bytes))` → start loading;
    /// `None` → user cancelled the dialog (no overlay shown).
    fn on_file_open_open_path_picked(
        &mut self,
        path: std::path::PathBuf,
        size_bytes: u64,
    ) -> Task<Message> {
        // A file of another type is no damaged drawing: say so, and
        // leave the current one open. An automation client gets the
        // reader's own refusal below.
        if !crate::io::opens_as_drawing(&path)
            && !crate::app::control::controlled_open_pending(self)
        {
            self.refuse_open_type(&path);
            self.stop_script_after_failed_open();
            return self.drain_pending_open();
        }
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
                self.stop_script_after_failed_open();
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
        #[cfg(not(target_arch = "wasm32"))]
        progress.defer_solids.store(
            self.solids_mesh_in_background(),
            std::sync::atomic::Ordering::Relaxed,
        );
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
        let model_bg = self.theme.default_bg_color.unwrap_or_else(|| {
            self.theme
                .model_space
                .resolve_model_bg(&self.theme.active_theme)
        });
        let paper_bg = self
            .theme
            .default_paper_bg_color
            .unwrap_or_else(|| self.theme.model_space.resolve_paper_bg());
        let view_backgrounds = (!self.lifecycle.headless).then_some((model_bg, paper_bg));
        let opened = move |result| {
            Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, result))
        };
        // RECOVER asked for this drawing: read past what is damaged.
        #[cfg(not(target_arch = "wasm32"))]
        if self.file_jobs.recover.take().as_ref() == Some(&path) {
            let read = crate::loader::recover_path_with_phase(
                path,
                progress,
                view_backgrounds,
                String::new(),
                None,
            );
            return Task::batch([sdi_close, Task::perform(read, opened)]);
        }
        Task::batch([
            sdi_close,
            Task::perform(
                crate::loader::open_path_with_phase(path, progress, view_backgrounds),
                opened,
            ),
        ])
    }

    /// User clicked Cancel on the loading overlay. The parser thread keeps
    /// running but its result is discarded.
    fn on_file_open_open_cancel(&mut self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        crate::io::cancel_active_parse_workers();
        #[cfg(target_arch = "wasm32")]
        let cancelled_id = self.file_jobs.opening.as_ref().map(|opening| opening.id);
        #[cfg(not(target_arch = "wasm32"))]
        if self.stop_sheet_publish() {
            return Task::none();
        }
        if let Some(p) = self.file_jobs.opening.take() {
            self.command_line
                .push_info(crate::tf!("Open cancelled: \"{}\"", p.name).as_ref());
            self.stop_script_after_failed_open();
        }
        // A cancelled recovered open keeps its snapshot (re-offered
        // next boot — it is the only copy); the remaining queued
        // snapshots can still be offered this session. Match on the
        // open's id so cancelling an unrelated open leaves a pending
        // restore marker alone.
        #[cfg(target_arch = "wasm32")]
        if cancelled_id.is_some_and(|id| {
            self.web
                .web_autosave_consumed
                .as_ref()
                .is_some_and(|(_, recorded)| *recorded == id)
        }) && self.web.web_autosave_consumed.take().is_some()
        {
            self.queue_next_web_autosave_prompt();
        }
        self.drain_pending_open()
    }

    /// Reveal one of the application's own folders in the system file manager.
    fn on_file_open_open_folder(path: String) -> Task<Message> {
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

// ── file_import ──
// How the application handles `FileImportMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_file_import(&mut self, msg: FileImportMsg) -> Task<Message> {
        match msg {
            FileImportMsg::InsertObjectResult(Ok(image)) => {
                use crate::command::CadCommand;
                let cmd =
                    crate::modules::draw::draw::raster_image::ImageCommand::new_embedded(image);
                let i = self.active_tab;
                self.command_line.push_info(&cmd.prompt());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
                Task::none()
            }
            FileImportMsg::InsertObjectResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line.push_error(&format!("INSERTOBJ: {e}"));
                }
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::DocxDropImport => self.choose_docx_drop(false),
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::DocxDropEmbed => self.choose_docx_drop(true),
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::DocxEmbedReady(id, generation, ticket, result) => self.on_file_import_docx_embed_ready(id, generation, ticket, result),
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::DocxImportPicked(id, generation, path) => {
                if self.import_target(id, generation) == Some(self.active_tab) {
                    if let Some(path) = path {
                        return self.start_docx_import(path);
                    }
                }
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::DocxImportReady(id, generation, ticket, result) => self.on_file_import_docx_import_ready(id, generation, ticket, result),
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::SpreadsheetDropTable => self.choose_spreadsheet_drop(false),
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::SpreadsheetDropEmbed => self.choose_spreadsheet_drop(true),
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::SpreadsheetTableReady(id, generation, ticket, result) => {
                self.finish_spreadsheet_table_drop(id, generation, ticket, result)
            }
            #[cfg(not(target_arch = "wasm32"))]
            FileImportMsg::SpreadsheetEmbedReady(id, generation, ticket, result) => self.on_file_import_spreadsheet_embed_ready(id, generation, ticket, result),
            FileImportMsg::AttOutSave(text, Some(path)) => {
                self.on_attout_save(text, path);
                Task::none()
            }
            FileImportMsg::MassPropSave(text, Some(path)) => {
                self.on_massprop_save(text, path);
                Task::none()
            }
            FileImportMsg::MassPropSave(_, None) => Task::none(),
            FileImportMsg::OleExportSave(native_bytes, csv_bytes, Some(path)) => {
                self.on_ole_export_save(native_bytes, csv_bytes, path);
                Task::none()
            }
            FileImportMsg::OleExportSave(_, _, None) => Task::none(),
            FileImportMsg::AlignmentPointFilePicked(None) => Task::none(),
            FileImportMsg::AlignmentPointFilePicked(Some(text)) => {
                use crate::command::CadCommand;
                let i = self.active_tab;
                let c = crate::modules::civil::point_alignment::AlignmentPointCommand::import(text);
                if let Some(menu) = c.intro() {
                    self.command_line.push_output(&menu);
                }
                self.command_line.push_info(&c.prompt());
                self.tabs[i].active_cmd = Some(Box::new(c));
                Task::none()
            }
            FileImportMsg::AttOutSave(_, None) | FileImportMsg::AttInPicked(None) => Task::none(),
            FileImportMsg::AttInPicked(Some(text)) => {
                self.on_attin_text(text);
                Task::none()
            }
            FileImportMsg::ModelImportFinished(tab_id, generation, path, format, result) => {
                self.finish_model_import(tab_id, generation, &path, format, result)
            }
            FileImportMsg::LandXmlImportFinished(tab_id, generation, path, result) => {
                self.finish_landxml_import(tab_id, generation, &path, result);
                Task::none()
            }
            FileImportMsg::LandXmlPicked(tab_id, generation, picked) => {
                if let Some((name, xml)) = picked {
                    let result = crate::app::commands::display::landxml_data(&xml);
                    self.finish_landxml_import(tab_id, generation, &name, result);
                }
                Task::none()
            }
            FileImportMsg::PictureImportFinished(
                tab_id,
                generation,
                path,
                format,
                prompt,
                read,
            ) => self.finish_picture_import(
                tab_id,
                generation,
                path.as_deref(),
                format,
                prompt,
                read,
            ),
            // Web CENTERLTYPEFILE: the picked .lin/.dnl file's text arrived —
            // load its linetypes, then record the setting under the file's
            // name (the native command reads the typed path inside
            // `set_centerline_setting` instead).
            #[cfg(target_arch = "wasm32")]
            FileImportMsg::CenterlineLinetypeFilePicked(Some((name, source))) => self.on_file_import_centerline_linetype_file_picked(name, source),
            #[cfg(target_arch = "wasm32")]
            FileImportMsg::CenterlineLinetypeFilePicked(None) => Task::none(),
            FileImportMsg::PageSetupImportFile(path) => self.on_page_setup_import_file(path),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_file_import_docx_embed_ready(
        &mut self,
        id: u64,
        generation: u64,
        ticket: crate::ui::window::import_dialogs::ReadTicket,
        result: Result<crate::io::ole_embed::EmbeddedImage, String>,
    ) -> Task<Message> {
        if self.dialogs.import_dialogs.docx_drop_read == Some(ticket.id) {
            self.dialogs.import_dialogs.docx_drop_read = None;
        }
        if self.import_target(id, generation) != Some(self.active_tab)
            || !self.window_read_current(ticket, crate::app::ModalKind::DocxDrop)
        {
            return Task::none();
        }
        self.update(Message::FileImport(FileImportMsg::InsertObjectResult(
            result,
        )))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_file_import_docx_import_ready(
        &mut self,
        id: u64,
        generation: u64,
        ticket: crate::ui::window::import_dialogs::ReadTicket,
        result: Result<(std::path::PathBuf, std::sync::Arc<Vec<u8>>), String>,
    ) -> Task<Message> {
        let from_drop = self.dialogs.import_dialogs.docx_drop_read == Some(ticket.id);
        if from_drop {
            self.dialogs.import_dialogs.docx_drop_read = None;
        }
        if self.import_target(id, generation) != Some(self.active_tab)
            || !self.window_read_current(ticket, crate::app::ModalKind::PdfImportFile)
        {
            return Task::none();
        }
        match result {
            Ok((path, bytes)) => {
                let task =
                    self.update(Message::Pdf(PdfMsg::ImportPickResult(Ok((path, bytes)))));
                if from_drop {
                    self.dialogs.import_dialogs.docx_drop_read =
                        Some(self.file_jobs.import_window_read);
                }
                task
            }
            Err(error) => {
                self.command_line
                    .push_error(&format!("DOCXIMPORT: {error}"));
                Task::none()
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn on_file_import_spreadsheet_embed_ready(
        &mut self,
        id: u64,
        generation: u64,
        ticket: crate::ui::window::import_dialogs::ReadTicket,
        result: Result<crate::io::ole_embed::EmbeddedImage, String>,
    ) -> Task<Message> {
        if self.dialogs.import_dialogs.spreadsheet_drop_read == Some(ticket.id) {
            self.dialogs.import_dialogs.spreadsheet_drop_read = None;
        }
        if self.import_target(id, generation) != Some(self.active_tab)
            || !self.window_read_current(ticket, crate::app::ModalKind::SpreadsheetDrop)
        {
            return Task::none();
        }
        self.update(Message::FileImport(FileImportMsg::InsertObjectResult(
            result,
        )))
    }

    /// Web CENTERLTYPEFILE: the picked .lin/.dnl file's name and text.
    /// `None` = cancelled.
    #[cfg(target_arch = "wasm32")]
    fn on_file_import_centerline_linetype_file_picked(
        &mut self,
        name: String,
        source: String,
    ) -> Task<Message> {
        let i = self.active_tab;
        crate::io::linetypes::populate_document_from_source(
            &mut self.tabs[i].scene.session.document,
            &source,
            None,
        );
        self.tabs[i]
            .scene
            .set_centerline_setting("CENTERLTYPEFILE", &name);
        self.tabs[i].dirty = true;
        Task::none()
    }
}

// ── document_file ──
// How the application handles `DocumentFileMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_document_file(&mut self, msg: DocumentFileMsg) -> Task<Message> {
        match msg {
            #[cfg(not(target_arch = "wasm32"))]
            DocumentFileMsg::FileHovered(win_id) => {
                self.windows.file_drop_hover_window = Some(win_id);
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            DocumentFileMsg::FilesHoveredLeft(win_id) => {
                if self.windows.file_drop_hover_window == Some(win_id) {
                    self.windows.file_drop_hover_window = None;
                }
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            DocumentFileMsg::FileDroppedOn(win_id, path) => self.on_document_file_file_dropped_on(win_id, path),
            DocumentFileMsg::FileDropped(path) => self.on_document_file_file_dropped(path),
            DocumentFileMsg::FileOpened(open_id, Ok(drawing)) => {
                if self.file_jobs.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
                    return Task::none();
                }
                let (name, path, doc, caches, ifccad_session) = *drawing;
                #[cfg(target_arch = "wasm32")]
                let loaded_name = name.clone();
                let task = self.on_file_opened(name, path, doc, caches, ifccad_session);
                self.ask_surface_detail();
                // Its clouds were drawn while the drawing loaded, before the
                // tab could take the end of their reads: draw them again.
                self.redraw_read_clouds(self.active_tab);
                #[cfg(target_arch = "wasm32")]
                if crate::io::host_bridge::is_embed_mode() {
                    crate::io::host_bridge::emit_loaded(&loaded_name);
                    let dirty = self.tabs.get(self.active_tab).is_some_and(|tab| tab.dirty);
                    crate::io::host_bridge::emit_dirty(dirty);
                }
                // DXEVAL: an open compares the drawing's extraction tables.
                let task = match self.evaluate_extraction_tables(
                    self.active_tab,
                    crate::app::commands::extraction_eval::EVENT_OPEN,
                    None,
                ) {
                    Some(prompt) => Task::batch([task, prompt]),
                    None => task,
                };
                // Web: raster files dropped while this open was in flight
                // registered after its caches were built — re-resolve any
                // image the (possibly new) drawing references by name.
                #[cfg(target_arch = "wasm32")]
                {
                    let names = crate::scene::model::image_model::registered_image_names();
                    if !names.is_empty() {
                        for tab in self.tabs.iter_mut() {
                            tab.scene.resolve_registered_image_names(&names);
                        }
                    }
                }
                // Images in (or dropped alongside) the opened drawing that
                // exceeded the decode budget refused with a note; surface
                // them now that the open has settled — the entities
                // themselves show the broken-reference placeholder.
                for note in crate::scene::model::image_model::take_decode_refusals() {
                    self.command_line.push_error(&note);
                }
                task
            }
            DocumentFileMsg::FileOpened(open_id, Err(e)) => {
                if self.file_jobs.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
                    return Task::none();
                }
                #[cfg(target_arch = "wasm32")]
                if crate::io::host_bridge::is_embed_mode() {
                    crate::io::host_bridge::emit_error("open_failed", &e.message);
                }
                // An automation open has nobody to answer the recovery
                // prompt, so it takes the recovery read straight away, as a
                // headless read does.
                let controlled = crate::app::control::controlled_open_pending(self);
                // An unattended script does not repair a drawing by itself,
                // nor does a sheet list, which would wait for the answer.
                #[cfg(not(target_arch = "wasm32"))]
                let asks = !self.lifecycle.headless && !self.opens_for_publish();
                #[cfg(target_arch = "wasm32")]
                let asks = !self.lifecycle.headless;
                if e.recovery_available && !asks && !controlled {
                    if let Some(opening) = self.file_jobs.opening.as_ref() {
                        let name = opening.name.clone();
                        self.command_line.push_error(
                            crate::tf!("\"{name}\" is damaged and was not opened. RECOVER opens it with what can be read.").as_ref(),
                        );
                    }
                } else if e.recovery_available {
                    if let Some(opening) = self.file_jobs.opening.as_mut() {
                        opening.recovery_error = Some(e.message);
                        opening.recovery_read_stats = e.read_stats.map(|stats| *stats);
                        if controlled {
                            return self.update(Message::Recovery(RecoveryMsg::Attempt));
                        }
                        self.active_modal = Some(super::super::ModalKind::RecoveryPrompt);
                        return Task::none();
                    }
                }
                self.stop_script_after_failed_open();
                // If the user cancelled, the overlay was already cleared and
                // we suppress the noise.
                let opening = self.file_jobs.opening.take();
                let other_type = opening
                    .as_ref()
                    .and_then(|opening| opening.source_path.clone())
                    .filter(|path| !crate::io::opens_as_drawing(path));
                if let Some(path) = other_type {
                    self.refuse_open_type(&path);
                } else if let Some(opening) = opening.filter(|_| e.message != "Cancelled") {
                    self.command_line
                        .push_error(crate::tf!("Open failed: {e}").as_ref());
                    let total_ms = opening.started.elapsed().as_millis() as u32;
                    let failure_phase = crate::io::open_phase_name(
                        opening
                            .state
                            .phase
                            .load(std::sync::atomic::Ordering::Acquire),
                    )
                    .to_string();
                    let mut report = crate::io::recovery::RecoveryReport::failed(crate::io::recovery::FailedOpen {
                        path: opening.source_path,
                        file_name: opening.name,
                        size_bytes: opening.size_bytes,
                        source_sha256: e.source_sha256,
                        read_stats: e.read_stats.map(|stats| *stats),
                        failure_phase,
                        error: e.message,
                        total_ms,
                    });
                    report.persist(&crate::BUILD_INFO);
                    self.file_jobs.recovery_report = Some(report);
                    // The report modal holds the open queue; an automation
                    // client already has the error and must be able to open
                    // the next drawing.
                    if !controlled && asks {
                        self.active_modal = Some(super::super::ModalKind::Recovery);
                        return Task::none();
                    }
                }
                // A drawing that fails to parse must not strand the ones queued
                // behind it.
                self.drain_pending_open()
            }
            DocumentFileMsg::ClearScene => self.on_document_file_clear_scene(),
            DocumentFileMsg::NewFromTemplate(Some(path)) => self.on_document_file_new_from_template(path),
            DocumentFileMsg::NewFromTemplate(None) => Task::none(),
        }
    }

    /// A file was dragged from the desktop and dropped on a specific OS window.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_document_file_file_dropped_on(
        &mut self,
        win_id: iced::window::Id,
        path: std::path::PathBuf,
    ) -> Task<Message> {
        self.windows.file_drop_hover_window = None;
        // If dropped onto a detached document window, make that drawing
        // active first so PDF/image/SVG/DOCX drops attach into it.
        if let Some(tab_id) = self.doc_window_tab_id(win_id) {
            if let Some(idx) = self.tabs.iter().position(|tab| tab.id == tab_id) {
                if idx != self.active_tab {
                    let _ = self.activate_tab_focus(idx);
                }
            }
        }
        self.update(Message::DocumentFile(DocumentFileMsg::FileDropped(path)))
    }

    /// A file was dragged from the desktop and dropped on the window (#344).
    fn on_document_file_file_dropped(&mut self, path: std::path::PathBuf) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.windows.file_drop_hover_window = None;
        }
        crate::servers::allow_chosen(&path);
        // Desktop drag & drop (#344): accept the formats the Open
        // dialog accepts — a drop has no picker filter, so anything
        // else reports instead of failing silently in the parser.
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        #[cfg(not(target_arch = "wasm32"))]
        if ext == "pdf"
            && self
                .tabs
                .get(self.active_tab)
                .is_some_and(|tab| !tab.is_start)
        {
            return self.open_pdf_import_file(&path.to_string_lossy());
        }
        if ext == "scr" {
            return self.dispatch_command(&format!("SCRIPT \"{}\"", path.display()));
        }
        // A dropped LISP file loads as `(load "…")` does (#4882); the
        // LISP string takes forward slashes, so no backslash escapes.
        if matches!(ext.as_str(), "lsp" | "lisp") {
            let file = path.to_string_lossy().replace('\\', "/").replace('"', "\\\"");
            return self.dispatch_command(&format!("(load \"{file}\")"));
        }
        if matches!(ext.as_str(), "svg" | "svgz") {
            return self.dispatch_command(&format!("_SVGINFILE {}", path.display()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if ext == "docx"
            && self
                .tabs
                .get(self.active_tab)
                .is_some_and(|tab| !tab.is_start)
        {
            return self.offer_docx_drop(path);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(ext.as_str(), "xlsx" | "xlsm" | "xlsb" | "xls" | "ods")
            && self
                .tabs
                .get(self.active_tab)
                .is_some_and(|tab| !tab.is_start)
        {
            return self.offer_spreadsheet_drop(path);
        }
        // A picture is attached as IMAGEATTACH attaches it.
        if matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "webp" | "gif" | "jp2"
        ) || (cfg!(not(target_arch = "wasm32")) && ext == "ecw") {
            return self.read_image_for_attach(path);
        }
        if !matches!(ext.as_str(), "dwg" | "dxf" | "bak" | "sv$")
            && ocs_save::external_format(&ext).is_none()
        {
            self.refuse_open_type(&path);
            return Task::none();
        }
        // A load or recovery report owns the open slot; queue another
        // drop until that state is acknowledged.
        if self.file_jobs.opening.is_some()
            || self.dialog_open(super::super::ModalKind::Recovery)
        {
            self.pending.pending_opens.push_back(path);
            Task::none()
        } else if let Some(idx) = self.tab_showing(&path) {
            self.update(Message::Tab(TabMsg::Switch(idx)))
        } else {
            self.update(Message::FileOpen(FileOpenMsg::OpenRecent(path)))
        }
    }

    /// Drop every entity from the active drawing.
    fn on_document_file_clear_scene(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i]
            .ifccad_session
            .as_ref()
            .is_some_and(ocs_save::IfccadSession::has_native_context)
        {
            self.command_line.push_info(
                crate::t!("This drawing has retained IFCCAD content. Create a new drawing instead.").as_ref(),
            );
            return Task::none();
        }
        self.push_undo_snapshot(i, "CLEAR");
        // Undo brings the marks of plugins back with their objects.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let marks = &self.tabs[i].scene.session.visibility.reference_only;
            let marked: Vec<document::Handle> = marks.handles().iter().copied().collect();
            for handle in marked {
                self.record_reference_designation_before_pending(i, handle, true);
            }
        }
        self.tabs[i].scene.reset_to_new_drawing();
        self.tabs[i].note_drawing_cleared();
        *self.tabs[i].properties = PropertiesPanel::empty();
        let doc_layers = self.tabs[i].scene.session.document.layers.clone();
        let vp_info = self.tabs[i].scene.viewport_list();
        self.tabs[i]
            .layers
            .sync_with_viewports(&doc_layers, vp_info);
        self.command_line
            .push_output(crate::t!("Scene cleared. Standard linetypes loaded.").as_ref());
        self.tabs[i].current_path = None;
        self.tabs[i].dirty = true;
        self.sync_ribbon_layers();
        Task::none()
    }

    /// NEW: the picked template a new drawing starts from (`None` = cancelled).
    fn on_document_file_new_from_template(&mut self, path: std::path::PathBuf) -> Task<Message> {
        self.start_page.start_templates = None;
        let task = self.update(Message::Tab(TabMsg::New));
        let idx = self.active_tab;
        match self.apply_template(&path.to_string_lossy()) {
            Ok(_) => {
                self.tabs[idx].dirty = false;
                self.refresh_layer_panel();
                self.sync_ribbon_styles();
            }
            Err(error) => self
                .command_line
                .push_error(error["error"].as_str().unwrap_or("template")),
        }
        task
    }
}

// ── save ──
// How the application handles `SaveMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_save(&mut self, msg: SaveMsg) -> Task<Message> {
        match msg {
            SaveMsg::File => self.on_save_file(),
            SaveMsg::As => {
                if self.lifecycle.read_only {
                    self.command_line.push_error(
                        crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
                    );
                    return Task::none();
                }
                let i = self.active_tab;
                self.save_dialog.save_dialog_for_unsaved = false;
                self.open_save_dialog_window(i)
            }
            SaveMsg::DialogIfccadCbor(binary) => {
                use document::ifccad::IfccadEncoding;
                self.save_dialog.ifccad_storage.encoding = if binary {
                    IfccadEncoding::Cbor
                } else {
                    IfccadEncoding::Json
                };
                Task::none()
            }
            SaveMsg::DialogIfccadCompression(enabled) => {
                self.save_dialog.ifccad_storage.compressed = enabled;
                Task::none()
            }
            SaveMsg::DialogFormatChanged(fmt) => {
                let (ext, _) = crate::io::parse_save_format(&fmt);
                let stem = std::path::Path::new(&self.save_dialog.save_dialog_filename)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "drawing".to_string());
                self.save_dialog.save_dialog_filename = format!("{stem}.{ext}");
                self.save_dialog.save_dialog_format = fmt;
                self.refresh_save_preview(self.active_tab)
            }
            SaveMsg::DialogPreviewReady(request, result) => {
                self.finish_save_preview(request, result)
            }
            SaveMsg::DialogToggleWarnings => {
                self.save_dialog.preview.expanded = !self.save_dialog.preview.expanded;
                Task::none()
            }
            SaveMsg::DialogFilenameChanged(name) => {
                self.save_dialog.save_dialog_filename = name;
                Task::none()
            }
            SaveMsg::DialogConfirm => {
                let i = self.active_tab;
                let preview = &self.save_dialog.preview;
                if preview.owner != Some(self.preview_owner(i)) {
                    return self.refresh_save_preview(i);
                }
                if preview.pending || preview.error.is_some() {
                    return Task::none();
                }
                self.save_dialog.preview.confirmed = true;
                self.on_save_dialog_confirm()
            }
            SaveMsg::DialogCancel => self.close_save_dialog_window(),
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::DialogPathPicked(picked) => self.on_save_dialog_path_picked(picked),
            #[cfg(target_arch = "wasm32")]
            SaveMsg::DialogPathPicked(_) => Task::none(),
            SaveMsg::TimeChanged(minutes) => {
                self.prefs.savetime_min = minutes.max(0);
                self.persist_settings_if_changed();
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::Finished(outcome) => {
                let task = self.on_save_finished(outcome);
                if self.lifecycle.terminating && self.file_jobs.active_save_jobs.is_empty() {
                    return self.leave_keeping_recovery();
                }
                task
            }
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::FileInUseRetry => self.on_save_file_in_use_retry(),
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::FileInUseSaveAs => self.on_save_file_in_use_save_as(),
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::FileInUseCancel => {
                self.close_active_modal();
                Task::none()
            }
        }
    }
}

// ── save_warning ──
// How the application handles `SaveWarningMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_save_warning(&mut self, msg: SaveWarningMsg) -> Task<Message> {
        match msg {
            SaveWarningMsg::AecDropSameVersion => self.on_aec_drop_same_version(),
            SaveWarningMsg::AecDropProceed => self.on_aec_drop_proceed(),
            SaveWarningMsg::AecDropBack => {
                self.active_modal = Some(crate::app::ModalKind::SaveDialog);
                Task::none()
            }
            SaveWarningMsg::ConversionLossProceed => self.on_conversion_loss_proceed(),
            SaveWarningMsg::IfccadAlphaProceed => self.on_ifccad_alpha_proceed(),
            SaveWarningMsg::ConversionLossBack => {
                self.active_modal = None;
                self.pending.pending_conversion_save = None;
                self.save_warnings.conversion_losses.clear();
                Task::none()
            }
        }
    }
}

// ── recovery ──
// How the application handles `RecoveryMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_recovery(&mut self, msg: RecoveryMsg) -> Task<Message> {
        match msg {
            RecoveryMsg::Close => {
                self.close_active_modal();
                self.drain_pending_open()
            }
            // Drawing Recovery (#5064): the window stays open for the rest.
            RecoveryMsg::CopyOpen(path) => self.on_recovery_copy_open(path),
            RecoveryMsg::CopyDelete(path) => self.on_recovery_copy_delete(path),
            RecoveryMsg::Attempt => self.on_recovery_attempt(),
            RecoveryMsg::Decline => {
                let declined = self.file_jobs.opening.take();
                self.close_active_modal();
                if let Some(opening) = declined {
                    self.command_line
                        .push_info(crate::tf!("Recovery cancelled: \"{}\"", opening.name).as_ref());
                    self.stop_script_after_failed_open();
                }
                self.drain_pending_open()
            }
            RecoveryMsg::SaveAs => self.on_recovery_save_as(),
            RecoveryMsg::ShowLog => self.on_recovery_show_log(),
        }
    }

    /// Drawing Recovery: open this recovery copy in a tab of its own.
    fn on_recovery_copy_open(&mut self, path: std::path::PathBuf) -> Task<Message> {
        // A drawing opened again leaves the list; a copy stays, to
        // be deleted once its work is saved.
        self.file_jobs.recovery_drawings.retain(|drawing| *drawing != path);
        if self.file_jobs.recovery_copies.is_empty()
            && self.file_jobs.recovery_drawings.is_empty()
        {
            self.close_active_modal();
        }
        if self.file_jobs.opening.is_some() {
            self.pending.pending_opens.push_back(path);
            Task::none()
        } else {
            self.update(Message::FileOpen(FileOpenMsg::OpenRecent(path)))
        }
    }

    /// Drawing Recovery: delete this recovery copy.
    fn on_recovery_copy_delete(&mut self, path: std::path::PathBuf) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = std::fs::remove_file(&path) {
            self.command_line
                .push_error(&format!("{}: {error}", path.display()));
            return Task::none();
        }
        self.file_jobs.recovery_copies.retain(|copy| *copy != path);
        if self.file_jobs.recovery_copies.is_empty()
            && self.file_jobs.recovery_drawings.is_empty()
        {
            self.close_active_modal();
        }
        Task::none()
    }

    fn on_recovery_attempt(&mut self) -> Task<Message> {
        let open_id = self.next_open_id();
        let Some(opening) = self.file_jobs.opening.as_mut() else {
            self.close_active_modal();
            return Task::none();
        };
        let model_bg = self.theme.default_bg_color.unwrap_or_else(|| {
            self.theme
                .model_space
                .resolve_model_bg(&self.theme.active_theme)
        });
        let paper_bg = self
            .theme
            .default_paper_bg_color
            .unwrap_or_else(|| self.theme.model_space.resolve_paper_bg());
        #[cfg(not(target_arch = "wasm32"))]
        let view_backgrounds = (!self.lifecycle.headless).then_some((model_bg, paper_bg));
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = opening.source_path.clone() {
            let current_fingerprint =
                crate::io::edit_lock::FileFingerprint::capture(&path).ok();
            if current_fingerprint.as_ref() != opening.fingerprint.as_ref() {
                let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
                    super::super::OPEN_PHASE_READING,
                ));
                opening.id = open_id;
                opening.state = progress.clone();
                opening.started = Instant::now();
                opening.recovery_error = None;
                opening.recovery_read_stats = None;
                opening.fingerprint = current_fingerprint;
                opening.size_bytes = std::fs::metadata(&path)
                    .map(|metadata| metadata.len())
                    .unwrap_or(0);
                self.close_active_modal();
                return Task::perform(
                    crate::loader::open_path_with_phase(path, progress, view_backgrounds),
                    move |result| {
                        Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, result))
                    },
                );
            }
        }
        let Some(initial_error) = opening.recovery_error.take() else {
            self.close_active_modal();
            return Task::none();
        };
        let initial_stats = opening.recovery_read_stats.take();
        let Some(path) = opening.source_path.clone() else {
            // Nothing on disk to read again: the open fails with the
            // strict read's error.
            self.file_jobs.opening = None;
            let e = initial_error;
            self.command_line
                .push_error(crate::tf!("Open failed: {e}").as_ref());
            self.close_active_modal();
            self.stop_script_after_failed_open();
            return self.drain_pending_open();
        };
        let progress = std::sync::Arc::new(crate::io::OpenProgressState::new(
            super::super::OPEN_PHASE_READING,
        ));
        opening.id = open_id;
        opening.state = progress.clone();
        opening.started = Instant::now();
        #[cfg(target_arch = "wasm32")]
        let recovery_bytes = opening.recovery_bytes.take();
        self.close_active_modal();
        #[cfg(not(target_arch = "wasm32"))]
        {
            Task::perform(
                crate::loader::recover_path_with_phase(
                    path,
                    progress,
                    view_backgrounds,
                    initial_error,
                    initial_stats,
                ),
                move |result| {
                    Message::DocumentFile(DocumentFileMsg::FileOpened(open_id, result))
                },
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (model_bg, paper_bg);
            let Some(bytes) = recovery_bytes else {
                self.file_jobs.opening = None;
                return self.drain_pending_open();
            };
            Task::perform(
                crate::loader::recover_web_bytes(
                    path.to_string_lossy().into_owned(),
                    bytes,
                    progress,
                    initial_error,
                    initial_stats,
                ),
                move |outcome| Message::Web(WebMsg::FileOpened(open_id, outcome)),
            )
        }
    }

    fn on_recovery_save_as(&mut self) -> Task<Message> {
        if !self.pending.pending_opens.is_empty() {
            self.close_active_modal();
            return self.drain_pending_open();
        }
        let Some(tab_id) = self
            .file_jobs
            .recovery_report
            .as_ref()
            .and_then(|report| report.tab_id)
        else {
            self.close_active_modal();
            return Task::none();
        };
        let Some(i) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            self.close_active_modal();
            return Task::none();
        };
        self.close_active_modal();
        self.active_tab = i;
        self.open_save_dialog_window(i)
    }

    fn on_recovery_show_log(&mut self) -> Task<Message> {
        let Some(report) = self.file_jobs.recovery_report.as_ref() else {
            return Task::none();
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = &report.log_path {
                if let Err(error) = crate::sys::reveal_in_file_manager(path) {
                    self.command_line.push_error(
                        crate::tf!("Could not show recovery log: {error}").as_ref(),
                    );
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let name = report.suggested_download_name();
            let body = report.log_text(&crate::BUILD_INFO);
            crate::sys::download_bytes(&name, body.as_bytes());
        }
        Task::none()
    }
}

// ── unsaved_dialog ──
// How the application handles `UnsavedDialogMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_unsaved_dialog(&mut self, msg: UnsavedDialogMsg) -> Task<Message> {
        match msg {
            // ── Unsaved-changes dialog ────────────────────────────────────
            UnsavedDialogMsg::Cancel => {
                self.pending.pending_close = None;
                self.pending.pending_tab_closes.clear();
                self.pending.quit_list = Default::default();
                self.close_unsaved_dialog_window()
            }
            // At quit the dialog is the list of drawings; Save and Don't
            // Save (S, N, automation) answer for all of them at once.
            UnsavedDialogMsg::Discard if self.quit_list_shown() => {
                self.quit_list_tick_all(false);
                self.apply_quit_list()
            }
            UnsavedDialogMsg::Save if self.quit_list_shown() => {
                self.quit_list_tick_all(true);
                self.apply_quit_list()
            }
            UnsavedDialogMsg::Discard => self.on_unsaved_dialog_discard(),
            UnsavedDialogMsg::Save => self.on_unsaved_dialog_save(),
            UnsavedDialogMsg::Pick(tab_id, save) => {
                if !self.pending.quit_list.applying {
                    if save {
                        self.pending.quit_list.unticked.remove(&tab_id);
                    } else {
                        self.pending.quit_list.unticked.insert(tab_id);
                    }
                }
                Task::none()
            }
            UnsavedDialogMsg::SaveAll => {
                self.quit_list_tick_all(true);
                Task::none()
            }
            UnsavedDialogMsg::DiscardAll => {
                self.quit_list_tick_all(false);
                Task::none()
            }
            UnsavedDialogMsg::Apply if self.quit_list_shown() => self.apply_quit_list(),
            UnsavedDialogMsg::Apply => self.on_unsaved_dialog_save(),
        }
    }
}

// ── external_change ──
// How the application handles `ExternalChangeMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_external_change(&mut self, msg: ExternalChangeMsg) -> Task<Message> {
        match msg {
            #[cfg(not(target_arch = "wasm32"))]
            ExternalChangeMsg::Reload => self.on_external_change_reload(),
            #[cfg(not(target_arch = "wasm32"))]
            ExternalChangeMsg::SaveAs => self.on_external_change_save_as(),
            #[cfg(not(target_arch = "wasm32"))]
            ExternalChangeMsg::Overwrite => self.on_external_change_overwrite(),
            #[cfg(not(target_arch = "wasm32"))]
            ExternalChangeMsg::Cancel => {
                self.close_active_modal();
                Task::none()
            }
        }
    }
}

// ── file_association ──
// How the application handles `FileAssociationMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_file_association(&mut self, msg: FileAssociationMsg) -> Task<Message> {
        match msg {
            FileAssociationMsg::Yes => {
                self.prefs.file_assoc_enabled = true;
                self.mark_assoc_prompted();
                self.close_active_modal();
                // set_default_app registers the handler first, then makes us the
                // default — boot no longer does this automatically.
                Task::perform(crate::io::file_association::set_default_app(), |v0| {
                    Message::FileAssociation(FileAssociationMsg::AssocResult(v0))
                })
            }
            FileAssociationMsg::No => {
                self.prefs.file_assoc_enabled = false;
                self.mark_assoc_prompted();
                self.close_active_modal();
                Task::none()
            }
            FileAssociationMsg::AssocResult(result) => {
                match result {
                    Ok(msg) => self.command_line.push_info(&msg),
                    Err(err) => self
                        .command_line
                        .push_error(crate::tf!("Could not set default app: {err}").as_ref()),
                }
                Task::none()
            }
        }
    }
}

// ── recent ──
// How the application handles `RecentMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_recent(&mut self, msg: RecentMsg) -> Task<Message> {
        match msg {
            RecentMsg::Remove(path) => {
                self.remove_recent(&path);
                Task::none()
            }
            RecentMsg::ClearUnpinned => {
                self.clear_unpinned_recent();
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

// ── thumbnail_capture ──
// How the application handles `ThumbnailCaptureMsg`, the messages of `crate::ui::messages`.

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

// ── model_exchange ──
// How the application handles `ModelExchangeMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_model_exchange(&mut self, msg: ModelExchangeMsg) -> Task<Message> {
        match msg {
            ModelExchangeMsg::StlExport => self.on_model_exchange_stl_export(),
            ModelExchangeMsg::StlExportPath(Some(path)) => self.on_stl_export_path_some(path),
            ModelExchangeMsg::StlExportPath(None) => Task::none(),
            ModelExchangeMsg::StlExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("STLOUT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("STLOUT: {error}").as_ref()),
                }
                Task::none()
            }
            // ── STEP AP214 export ─────────────────────────────────────────
            ModelExchangeMsg::StepExport => self.on_model_exchange_step_export(),
            // ── FBX export ────────────────────────────────────────────────
            ModelExchangeMsg::FbxExport => self.on_model_exchange_fbx_export(),
            ModelExchangeMsg::FbxExportPath(Some(path)) => self.on_fbx_export_path_some(path),
            ModelExchangeMsg::FbxExportPath(None) => Task::none(),
            ModelExchangeMsg::FbxExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("FBXEXPORT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("FBXEXPORT: {error}").as_ref()),
                }
                Task::none()
            }
            ModelExchangeMsg::StepExportPath(Some(path)) => self.on_step_export_path_some(path),
            ModelExchangeMsg::StepExportPath(None) => Task::none(),
            ModelExchangeMsg::StepExportFinished(path, result) => {
                match result {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("STEPOUT: exported to \"{}\"", path.display()).as_ref(),
                    ),
                    Err(error) => self
                        .command_line
                        .push_error(crate::tf!("STEPOUT: {error}").as_ref()),
                }
                Task::none()
            }
            // ── OBJ import ────────────────────────────────────────────────
            #[cfg(not(target_arch = "wasm32"))]
            ModelExchangeMsg::ObjImport => Self::on_model_exchange_obj_import(),
            // Web: the browser picker hands back a handle whose bytes must be
            // read directly — the name-only `PathBuf` it maps to cannot be
            // opened — so pick, read, and parse in one step and feed the
            // shared finished handler. A cancelled picker stays silent.
            #[cfg(target_arch = "wasm32")]
            ModelExchangeMsg::ObjImport => self.on_model_exchange_obj_import(),
            ModelExchangeMsg::ObjImportPath(Some(path)) => self.on_obj_import_path_some(path),
            ModelExchangeMsg::ObjImportPath(None) => Task::none(),
            ModelExchangeMsg::ObjImportFinished(tab_id, path, result) => self.on_model_exchange_obj_import_finished(tab_id, path, result),
        }
    }

    /// Trigger STL export: collect meshes and show save dialog.
    fn on_model_exchange_stl_export(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].scene.models.meshes.is_empty() {
            self.command_line
                .push_error(crate::t!("STLOUT: no 3D mesh data in this drawing.").as_ref());
            return Task::none();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Task::perform(
                async {
                    crate::sys::file_dialog()
                        .set_title(crate::t!("Export STL").as_ref())
                        .set_file_name("export.stl")
                        .add_filter(crate::t!("STL Files").as_ref(), &["stl"])
                        .add_filter(crate::t!("All Files").as_ref(), &["*"])
                        .save_file()
                        .await
                        .map(|h| crate::sys::handle_path(&h))
                },
                |v0| Message::ModelExchange(ModelExchangeMsg::StlExportPath(v0)),
            )
        }
        // Web: rfd's save dialog shows no UI, so skip straight to a
        // virtual path — the browser download supplies the file name.
        #[cfg(target_arch = "wasm32")]
        {
            let stem = self.tabs[i]
                .current_path
                .as_deref()
                .and_then(|p: &std::path::Path| p.file_stem())
                .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "drawing".into());
            Task::perform(crate::io::stl::pick_stl_path_owned(stem), |v0| {
                Message::ModelExchange(ModelExchangeMsg::StlExportPath(v0))
            })
        }
    }

    /// Trigger STEP AP214 export: show save dialog.
    fn on_model_exchange_step_export(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].scene.models.meshes.is_empty() {
            self.command_line.push_error(
                crate::t!("STEPOUT: no 3D mesh data in this drawing.").as_ref(),
            );
            return Task::none();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Task::perform(
                async {
                    crate::sys::file_dialog()
                        .set_title(crate::t!("Export STEP AP214").as_ref())
                        .set_file_name("export.step")
                        .add_filter(crate::t!("STEP Files").as_ref(), &["step", "stp"])
                        .add_filter(crate::t!("All Files").as_ref(), &["*"])
                        .save_file()
                        .await
                        .map(|h| crate::sys::handle_path(&h))
                },
                |v0| Message::ModelExchange(ModelExchangeMsg::StepExportPath(v0)),
            )
        }
        // Web: rfd's save dialog shows no UI, so skip straight to a
        // virtual path — the browser download supplies the file name.
        #[cfg(target_arch = "wasm32")]
        {
            let stem = self.tabs[i]
                .current_path
                .as_deref()
                .and_then(|p: &std::path::Path| p.file_stem())
                .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "drawing".into());
            Task::perform(crate::io::step::pick_step_path_owned(stem), |v0| {
                Message::ModelExchange(ModelExchangeMsg::StepExportPath(v0))
            })
        }
    }

    /// Trigger FBX export: show save dialog.
    fn on_model_exchange_fbx_export(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].scene.models.meshes.is_empty() {
            self.command_line.push_error(
                crate::t!("FBXEXPORT: no 3D mesh data in this drawing.").as_ref(),
            );
            return Task::none();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Task::perform(
                async {
                    crate::sys::file_dialog()
                        .set_title(crate::t!("Export FBX").as_ref())
                        .set_file_name("export.fbx")
                        .add_filter(crate::t!("FBX Files").as_ref(), &["fbx"])
                        .add_filter(crate::t!("All Files").as_ref(), &["*"])
                        .save_file()
                        .await
                        .map(|h| crate::sys::handle_path(&h))
                },
                |v0| Message::ModelExchange(ModelExchangeMsg::FbxExportPath(v0)),
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            let stem = self.tabs[i]
                .current_path
                .as_deref()
                .and_then(|p: &std::path::Path| p.file_stem())
                .map(|s: &std::ffi::OsStr| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "drawing".into());
            Task::perform(crate::io::fbx::pick_fbx_path_owned(stem), |v0| {
                Message::ModelExchange(ModelExchangeMsg::FbxExportPath(v0))
            })
        }
    }

    /// Trigger OBJ import: show open-file dialog.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_model_exchange_obj_import() -> Task<Message> {
        Task::perform(
            async {
                crate::sys::file_dialog()
                    .set_title(crate::t!("Import OBJ Mesh").as_ref())
                    .add_filter(crate::t!("Wavefront OBJ").as_ref(), &["obj", "OBJ"])
                    .add_filter("glTF", &["gltf", "glb", "GLTF", "GLB"])
                    .add_filter(crate::t!("All Files").as_ref(), &["*"])
                    .pick_file()
                    .await
                    .map(|h| crate::sys::handle_path(&h))
            },
            |v0| Message::ModelExchange(ModelExchangeMsg::ObjImportPath(v0)),
        )
    }

    /// Trigger OBJ import: show open-file dialog.
    #[cfg(target_arch = "wasm32")]
    fn on_model_exchange_obj_import(&mut self) -> Task<Message> {
        let tab_id = self.tabs[self.active_tab].id;
        Task::perform(
            async move {
                let handle = crate::sys::file_dialog()
                    .set_title(crate::t!("Import OBJ Mesh").as_ref())
                    .add_filter(crate::t!("Wavefront OBJ").as_ref(), &["obj", "OBJ"])
                    .add_filter("glTF", &["gltf", "glb", "GLTF", "GLB"])
                    .add_filter(crate::t!("All Files").as_ref(), &["*"])
                    .pick_file()
                    .await?;
                let path = crate::sys::handle_path(&handle);
                let bytes = handle.read().await;
                let result = crate::io::obj::parse_mesh_file(&path, &bytes, None, None)
                    .ok_or_else(|| "no usable geometry in file".to_string());
                Some((tab_id, path, result))
            },
            |picked| match picked {
                Some((tab_id, path, result)) => Message::ModelExchange(
                    ModelExchangeMsg::ObjImportFinished(tab_id, path, result),
                ),
                None => Message::Noop,
            },
        )
    }

    fn on_model_exchange_obj_import_finished(
        &mut self,
        tab_id: u64,
        path: std::path::PathBuf,
        result: Result<Vec<document::entities::mesh::Mesh>, String>,
    ) -> Task<Message> {
        match result {
            Err(error) => self
                .command_line
                .push_error(crate::tf!("IMPORTOBJ: {error}").as_ref()),
            Ok(meshes) => {
                let Some(i) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
                    self.command_line.push_info(
                        crate::t!("IMPORTOBJ: target drawing was closed.").as_ref(),
                    );
                    return Task::none();
                };
                let file_stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "obj_mesh".into());
                self.push_undo_snapshot(i, "IMPORTOBJ");
                let count = meshes
                    .into_iter()
                    .map(|mesh| {
                        self.tabs[i]
                            .scene
                            .add_entity(document::EntityType::Mesh(Box::new(mesh)))
                    })
                    .filter(|handle| !handle.is_null())
                    .count();
                if count > 0 {
                    self.tabs[i].dirty = true;
                    self.command_line.push_output(
                        crate::tf!("IMPORTOBJ: imported \"{file_stem}\" as mesh.").as_ref(),
                    );
                }
            }
        }
        Task::none()
    }
}

// ── script ──
// How the application handles `ScriptMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_script(&mut self, msg: ScriptMsg) -> Task<Message> {
        match msg {
            ScriptMsg::Line(line) => self.feed_script_line(&line),
            ScriptMsg::Pump => self.pump_script(),
            // Web SCRIPT: the picked .scr file arrived — run it through the
            // same runner the native path feeds.
            #[cfg(target_arch = "wasm32")]
            ScriptMsg::FilePicked(Some((name, text))) => self.run_script(&name, &text),
            #[cfg(target_arch = "wasm32")]
            ScriptMsg::FilePicked(None) => Task::none(),
        }
    }
}

// ── history ──
// How the application handles `HistoryMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_history(&mut self, msg: HistoryMsg) -> Task<Message> {
        match msg {
            HistoryMsg::Undo => {
                if self.table_edit_ui.table_cell_editor.is_some() {
                    self.mtext_undo();
                    return Task::none();
                }
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                // Mid-command Ctrl+Z: a drawing command steps itself back
                // (PLINE pops the last vertex) instead of the document undo
                // swallowing the whole in-progress object.
                let i = self.active_tab;
                let step = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|c| c.on_undo_step());
                if let Some(r) = step {
                    return self.apply_cmd_result(r);
                }
                self.undo_active_tab();
                Task::none()
            }
            HistoryMsg::Redo => {
                if self.table_edit_ui.table_cell_editor.is_some() {
                    self.mtext_redo();
                    return Task::none();
                }
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.redo_active_tab();
                Task::none()
            }
            HistoryMsg::UndoMany(steps) => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.ribbon.close_dropdown();
                self.undo_steps(steps);
                Task::none()
            }
            HistoryMsg::RedoMany(steps) => {
                if self.mtext_editor.is_some() {
                    self.mtext_cancel();
                }
                self.ribbon.close_dropdown();
                self.redo_steps(steps);
                Task::none()
            }
        }
    }
}

// ── image ──
// How the application handles `ImageMsg`, the messages of `crate::ui::messages`.

pub(in crate::app) const IMAGE_ATTACH_TASK: &str = "IMAGEATTACH";
pub(in crate::app) const IMAGE_EMBED_TASK: &str = "IMAGEEMBED";

#[cfg(not(target_arch = "wasm32"))]
fn read_embedded_image_file(
    path: &std::path::Path,
) -> Result<crate::io::ole_embed::EmbeddedImage, String> {
    crate::io::ole_embed::EmbeddedImage::from_file(path)
}

impl OpenCADStudio {
    fn start_image_attach_command(
        &mut self,
        i: usize,
        cmd: ImageCommand,
        path: &std::path::Path,
        (pw, ph): (u32, u32),
    ) {
        use crate::command::CadCommand;
        let path_str = path.to_string_lossy().into_owned();
        let short = std::path::Path::new(&path_str)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&path_str)
            .to_string();
        self.command_line
            .push_output(crate::tf!("IMAGE  \"{short}\": {pw}×{ph} px").as_ref());
        self.command_line.push_info(&cmd.prompt());
        self.tabs[i].active_cmd = Some(Box::new(cmd));
    }

    fn start_image_embed_command(
        &mut self,
        i: usize,
        image: crate::io::ole_embed::EmbeddedImage,
    ) {
        use crate::command::CadCommand;
        self.command_line.push_output(
            crate::tf!(
                "IMAGEEMBED  \"{name}\": {w}×{h} px (embedded)",
                name = image.name.as_str(),
                w = image.pixel_width,
                h = image.pixel_height,
            )
            .as_ref(),
        );
        let cmd = ImageCommand::new_embedded(image);
        self.command_line.push_info(&cmd.prompt());
        self.tabs[i].active_cmd = Some(Box::new(cmd));
    }

    /// Decode an image file and measure its pixel size off the UI thread, then
    /// start `ImageCommand` on the drawing where the operation started.
    pub(in crate::app) fn read_image_for_attach(&mut self, path: std::path::PathBuf) -> Task<Message> {
        self.read_image_for_attach_with(path, crate::io::read_image_file)
    }

    /// [`Self::read_image_for_attach`] with an injectable reader for tests.
    pub(in crate::app) fn read_image_for_attach_with(
        &mut self,
        path: std::path::PathBuf,
        reader: fn(std::path::PathBuf) -> Result<(std::path::PathBuf, DecodedImage), String>,
    ) -> Task<Message> {
        crate::servers::allow_chosen(&path);
        let tab = &self.tabs[self.active_tab];
        let (tab_id, generation) = (tab.id, tab.document_generation);
        self.file_jobs.pending_image_reads += 1;
        self.command_line.push_info(&format!(
            "Reading {}…",
            crate::entities::underlay::display_path(&path.to_string_lossy())
        ));
        crate::app::update::background_task(
            IMAGE_ATTACH_TASK,
            move || reader(path),
            move |result| Message::Image(ImageMsg::AttachRead(tab_id, generation, result)),
        )
    }

    fn finish_image_attach_read(
        &mut self,
        tab_id: u64,
        generation: u64,
        result: Result<(std::path::PathBuf, DecodedImage), String>,
    ) -> Task<Message> {
        self.file_jobs.pending_image_reads =
            self.file_jobs.pending_image_reads.saturating_sub(1);
        let Some(i) = self
            .tabs
            .iter()
            .position(|tab| tab.id == tab_id && tab.document_generation == generation)
        else {
            return Task::none();
        };
        match result {
            Ok((path, picture)) => {
                let size = (picture.source_width, picture.source_height);
                let cmd = ImageCommand::unpacked(path.to_string_lossy().into_owned(), picture);
                self.start_image_attach_command(i, cmd, &path, size);
            }
            Err(e) if e != "Cancelled" => {
                self.command_line
                    .push_error(crate::tf!("IMAGE: {e}").as_ref());
            }
            Err(_) => {}
        }
        Task::none()
    }

    /// Read and encode an embedded image file off the UI thread, then start
    /// `ImageCommand::new_embedded` on the drawing where the operation started.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn read_embedded_image(&mut self, path: std::path::PathBuf) -> Task<Message> {
        self.read_embedded_image_with(path, read_embedded_image_file)
    }

    /// [`Self::read_embedded_image`] with an injectable reader for tests.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn read_embedded_image_with(
        &mut self,
        path: std::path::PathBuf,
        reader: fn(&std::path::Path) -> Result<crate::io::ole_embed::EmbeddedImage, String>,
    ) -> Task<Message> {
        let tab = &self.tabs[self.active_tab];
        let (tab_id, generation) = (tab.id, tab.document_generation);
        self.file_jobs.pending_image_reads += 1;
        self.command_line.push_info(&format!(
            "Reading {}…",
            crate::entities::underlay::display_path(&path.to_string_lossy())
        ));
        crate::app::update::background_task(
            IMAGE_EMBED_TASK,
            move || reader(&path),
            move |result| Message::Image(ImageMsg::EmbedRead(tab_id, generation, result)),
        )
    }

    fn finish_embedded_image_read(
        &mut self,
        tab_id: u64,
        generation: u64,
        result: Result<crate::io::ole_embed::EmbeddedImage, String>,
    ) -> Task<Message> {
        self.file_jobs.pending_image_reads =
            self.file_jobs.pending_image_reads.saturating_sub(1);
        let Some(i) = self
            .tabs
            .iter()
            .position(|tab| tab.id == tab_id && tab.document_generation == generation)
        else {
            return Task::none();
        };
        match result {
            Ok(image) => self.start_image_embed_command(i, image),
            Err(e) if e != "Cancelled" => {
                self.command_line
                    .push_error(crate::tf!("IMAGEEMBED: {e}").as_ref());
            }
            Err(_) => {}
        }
        Task::none()
    }

    pub(super) fn update_image(&mut self, msg: ImageMsg) -> Task<Message> {
        match msg {
            ImageMsg::Pick => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(crate::io::pick_image_path(), |v0| {
                        Message::Image(ImageMsg::PathPicked(v0))
                    })
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(crate::io::pick_image_file(), |v0| {
                        Message::Image(ImageMsg::PickResult(v0))
                    })
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            ImageMsg::PathPicked(Ok(path)) => self.read_image_for_attach(path),
            #[cfg(not(target_arch = "wasm32"))]
            ImageMsg::PathPicked(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("IMAGE: {e}").as_ref());
                }
                Task::none()
            }
            ImageMsg::AttachRead(tab_id, generation, result) => {
                self.finish_image_attach_read(tab_id, generation, result)
            }
            ImageMsg::PickResult(Ok((path, pw, ph))) => {
                let i = self.active_tab;
                let cmd = ImageCommand::new(path.to_string_lossy().into_owned(), pw, ph);
                self.start_image_attach_command(i, cmd, &path, (pw, ph));
                Task::none()
            }
            ImageMsg::PickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("IMAGE: {e}").as_ref());
                }
                Task::none()
            }
            ImageMsg::EmbedPick => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    Task::perform(crate::io::pick_embedded_image_path(), |v0| {
                        Message::Image(ImageMsg::EmbedPathPicked(v0))
                    })
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Task::perform(crate::io::pick_embedded_image_file(), |v0| {
                        Message::Image(ImageMsg::EmbedPickResult(v0))
                    })
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            ImageMsg::EmbedPathPicked(Ok(path)) => self.read_embedded_image(path),
            #[cfg(not(target_arch = "wasm32"))]
            ImageMsg::EmbedPathPicked(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("IMAGEEMBED: {e}").as_ref());
                }
                Task::none()
            }
            ImageMsg::EmbedRead(tab_id, generation, result) => {
                self.finish_embedded_image_read(tab_id, generation, result)
            }
            ImageMsg::BindRead(read) => self.finish_image_bind(read),
            ImageMsg::EmbedPickResult(Ok(image)) => {
                let i = self.active_tab;
                self.start_image_embed_command(i, image);
                Task::none()
            }
            ImageMsg::EmbedPickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("IMAGEEMBED: {e}").as_ref());
                }
                Task::none()
            }
        }
    }
}

// ── pdf ──
// How the application handles `PdfMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_pdf(&mut self, msg: PdfMsg) -> Task<Message> {
        match msg {
            PdfMsg::AttachPick => Task::perform(
                async {
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select PDF Underlay").as_ref())
                        .add_filter(crate::t!("PDF Files").as_ref(), &["pdf", "PDF"])
                        .pick_file()
                        .await;

                    match handle {
                        Some(h) => {
                            let path = crate::sys::handle_path(&h);
                            let bytes = std::sync::Arc::new(h.read().await);
                            Ok((path, bytes))
                        }
                        None => Err("Cancelled".to_string()),
                    }
                },
                |v0| Message::Pdf(PdfMsg::AttachPickResult(v0)),
            ),
            PdfMsg::AttachPickResult(Ok((path, bytes))) => {
                let path_str = path.to_string_lossy().into_owned();
                crate::scene::model::pdf_raster::register_source(&path_str, bytes);
                // Pages, placement and path type are chosen in the Attach
                // dialog; the definition is created with the underlay.
                self.open_pdf_attach_dialog(&path_str)
            }
            PdfMsg::ImportPick => Task::perform(
                async {
                    // A file named by automation comes back without the picker.
                    if let Some(path) = crate::sys::take_pdf_import_pick() {
                        return std::fs::read(&path)
                            .map(|bytes| (path, std::sync::Arc::new(bytes)))
                            .map_err(|e| e.to_string());
                    }
                    let handle = crate::sys::file_dialog()
                        .set_title(crate::t!("Select PDF File").as_ref())
                        .add_filter(crate::t!("PDF Files").as_ref(), &["pdf", "PDF"])
                        .pick_file()
                        .await;
                    match handle {
                        Some(h) => {
                            let path = crate::sys::handle_path(&h);
                            let bytes = std::sync::Arc::new(h.read().await);
                            Ok((path, bytes))
                        }
                        None => Err("Cancelled".to_string()),
                    }
                },
                |v0| Message::Pdf(PdfMsg::ImportPickResult(v0)),
            ),
            PdfMsg::ImportPickResult(Ok((path, bytes))) => {
                let path_str = path.to_string_lossy().into_owned();
                crate::scene::model::pdf_raster::register_source(&path_str, bytes);
                self.open_pdf_import_file(&path_str)
            }
            PdfMsg::ImportPickResult(Err(_)) => Task::none(),
            PdfMsg::AttachPickResult(Err(e)) => {
                if e != "Cancelled" {
                    self.command_line
                        .push_error(crate::tf!("PDFATTACH: {e}").as_ref());
                }

                Task::none()
            }
        }
    }
}

// ── xref ──
// How the application handles `XrefMsg`, the messages of `crate::ui::window::xref_manager`.

impl OpenCADStudio {
    pub(super) fn update_xref(&mut self, msg: XrefMsg) -> Task<Message> {
        let selected = self.xref_ui.xref_manager.selected.len();
        let filtering = matches!(msg, XrefMsg::FilterChanged(_));
        let Some(msg) = self.xref_ui.edit(msg) else {
            let scroll = if filtering {
                iced::widget::operation::scroll_to(
                    crate::ui::window::xref_manager::list_id(),
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: 0.0 },
                )
            } else {
                Task::none()
            };
            // Folding or filtering can hide a selected row.
            if self.xref_ui.xref_manager.selected.len() < selected {
                self.highlight_selected_references();
                return Task::batch([scroll, self.select_ifc_reference_details()]);
            }
            return scroll;
        };
        match msg {
            XrefMsg::ManagerMenuPick(picked) => {
                let _ = self.xref_ui.edit(XrefMsg::ManagerDismissMenus);
                self.update(*picked)
            }
            XrefMsg::ManagerRefresh => {
                self.refresh_xref_manager();
                Task::none()
            }
            XrefMsg::NameReleased(id) => self.on_xref_name_released(id),
            XrefMsg::RenameStart(id) => self.on_xref_rename_start(id),
            XrefMsg::RenameApply(id) => self.on_xref_rename_apply(id),
            XrefMsg::DetailCopy(value) => iced::clipboard::write(value).discard(),
            XrefMsg::DetailOpenLocation(location) => self.on_xref_detail_open_location(location),
            XrefMsg::ManagerSelect(id) => self.on_xref_manager_select(id),
            XrefMsg::ManagerListScrolled(view) => {
                self.xref_ui.xref_manager.list_view = Some(view);
                Task::none()
            }
            XrefMsg::IfcInspectSelection => self.select_ifc_reference_details(),
            XrefMsg::IfcInspect(row) => self.inspect_ifc_reference(row),
            XrefMsg::IfcMethodChoice(row, method) => self.choose_ifc_reference_method(row, method),
            XrefMsg::IfcReviewReady {
                tab_id,
                document_generation,
                generation,
                row,
                result,
            } => self.on_xref_ifc_review_ready(tab_id, document_generation, generation, row, result),
            #[cfg(not(target_arch = "wasm32"))]
            XrefMsg::IfcWorkReady(id) => self.finish_ifc_work(id),
            XrefMsg::IfcApplyMethod(row) => self.apply_ifc_reference_method(row),
            XrefMsg::IfcShowAffected(row, repair) => self.show_ifc_affected_dimensions(row, repair),
            XrefMsg::HelpOpen => {
                self.active_modal = Some(super::super::ModalKind::XrefHelp);
                Task::none()
            }
            XrefMsg::PathPick => Self::on_xref_path_pick(),
            XrefMsg::PathPickResult(Ok(path)) => {
                // Select New Path applies the picked file to the single
                // direct anchor entry (menu gates the rest).
                let i = self.active_tab;
                let anchor = self.xref_ui.xref_manager.anchor.and_then(|a| {
                    self.xref_ui
                        .xref_manager
                        .entries
                        .get(a)
                        .filter(|_| !self.xref_ui.xref_manager.nested.contains(&a))
                        .map(|e| (e.key, e.kind))
                });
                let Some((key, kind)) = anchor else {
                    return Task::none();
                };
                self.select_new_reference_path(i, key, kind, &path);
                Task::none()
            }
            XrefMsg::PathPickResult(Err(e)) => self.on_xref_path_pick_result(e),
            XrefMsg::ManagerReloadAll => self.on_xref_manager_reload_all(),
            XrefMsg::ManagerOp(op) => self.on_xref_manager_op(op),
            XrefMsg::RowDrawOrder(id, front) => {
                self.xref_row_draw_order(&id, front);
                Task::none()
            }
            XrefMsg::ToggleRowType(id) => self.on_xref_toggle_row_type(id),
            XrefMsg::RowOp(id, op) => self.on_xref_row_op(id, op),
            XrefMsg::RowPathPick(id) => {
                self.xref_ui.xref_manager.right_click_select(&id);
                self.xref_ui.xref_manager.row_flyout = Default::default();
                self.update(Message::Xref(XrefMsg::PathPick))
            }
            XrefMsg::RowFindReplacePrompt(id) => self.on_xref_row_find_replace_prompt(id),
            XrefMsg::FindReplacePrompt => self.on_xref_find_replace_prompt(),
            XrefMsg::FadeSlide(amount) => {
                let sign = if self.ribbon.xref_fade < 0 { -1 } else { 1 };
                self.ribbon.xref_fade = sign * amount as i32;
                Task::none()
            }
            XrefMsg::FadeCommit => {
                self.set_xref_fade(self.ribbon.xref_fade);
                Task::none()
            }
            // The text goes to Find and Replace, which lists where it occurs.
            XrefMsg::FadeToggle => {
                let fade = self.display_options.xref;
                self.set_xref_fade(if fade == 0 { 70 } else { -fade });
                Task::none()
            }
            // `XrefUi::edit` applied the rest; attaching goes through
            // `update_xref_attach`.
            _ => Task::none(),
        }
    }

    fn on_xref_name_released(
        &mut self,
        id: crate::ui::window::xref_manager::XrefRowId,
    ) -> Task<Message> {
        self.xref_ui.xref_manager.keys_active = false;
        if self.xref_ui.xref_manager.name_double_click(&id, self.cursor_pos) {
            return self.update_xref(XrefMsg::RenameStart(id));
        }
        Task::none()
    }

    fn on_xref_ifc_review_ready(
        &mut self,
        tab_id: u64,
        document_generation: u64,
        generation: u64,
        row: crate::ui::window::xref_manager::XrefRowId,
        result: Box<Result<crate::io::xref::ifc_slice::method_review::MethodReview, String>>,
    ) -> Task<Message> {
        self.finish_ifc_reference_review(
            tab_id,
            document_generation,
            generation,
            row,
            *result,
        )
    }

    /// Result of the Select New Path picker.
    fn on_xref_path_pick_result(&mut self, e: String) -> Task<Message> {
        if e != "Cancelled" {
            self.command_line
                .push_error(crate::tf!("XREF: {e}").as_ref());
        }
        Task::none()
    }

    /// Selection-scoped palette operation (detach/unload/reload/overlay/pathtype).
    fn on_xref_manager_op(
        &mut self,
        op: crate::ui::window::xref_manager::XrefPaletteOp,
    ) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        if op == crate::ui::window::xref_manager::XrefPaletteOp::Reload {
            if let Some(task) = self.start_ifc_menu_reload() {
                return task;
            }
        }
        self.xref_manager_op(op);
        Task::none()
    }

    /// Prefill the command line for Find & Replace across references
    /// (`XREF Path Find <old> <new>`); the CLI parses and runs it.
    fn on_xref_find_replace_prompt(&mut self) -> Task<Message> {
        // No fields in the panel: prefill the command line so the
        // existing `XREF Path Find <old> <new>` parsing runs it.
        self.command_line.input = "XREF Path Find ".to_string();
        self.command_line.reset_autocomplete();
        self.command_line.cancel_history_navigation();
        self.focus_cmd_input()
    }

    fn on_xref_rename_start(
        &mut self,
        id: crate::ui::window::xref_manager::XrefRowId,
    ) -> Task<Message> {
        use crate::ui::window::xref_manager::{can_rename, SelectExtend, RENAME_INPUT};
        let manager = &mut self.xref_ui.xref_manager;
        if manager.source_tab_id != Some(self.tabs[self.active_tab].id) {
            return Task::none();
        }
        let Some(index) = manager.row_index(&id) else {
            return Task::none();
        };
        let entry = &manager.entries[index];
        if !can_rename(entry.kind, entry.parent_key.is_some())
            || !manager.display_rows().iter().any(|r| r.index == index)
        {
            return Task::none();
        }
        let name = entry.name.clone();
        manager.click_select(&id, SelectExtend::Single);
        manager.show_preview = false;
        manager.keys_active = false;
        manager.rename = Some((id, name));
        self.highlight_selected_references();
        let input = iced::widget::Id::new(RENAME_INPUT);
        iced::widget::operation::focus(input.clone())
            .chain(iced::widget::operation::select_all(input))
    }

    fn on_xref_rename_apply(
        &mut self,
        id: crate::ui::window::xref_manager::XrefRowId,
    ) -> Task<Message> {
        let i = self.active_tab;
        let manager = &self.xref_ui.xref_manager;
        let Some((target, draft)) = &manager.rename else {
            return Task::none();
        };
        if *target != id || manager.source_tab_id != Some(self.tabs[i].id) {
            return Task::none();
        }
        let Some(index) = manager.row_index(&id) else {
            return Task::none();
        };
        let entry = &manager.entries[index];
        if manager.anchor != Some(index)
            || !crate::ui::window::xref_manager::can_rename(
                entry.kind,
                entry.parent_key.is_some(),
            )
        {
            return Task::none();
        }
        let draft = draft.trim();
        if draft == entry.name {
            self.xref_ui.xref_manager.rename = None;
            return Task::none();
        }
        let new_name = draft.to_owned();
        let drawing = entry.kind == crate::io::xref_model::RefKind::DwgXref;
        self.push_undo_snapshot(i, "XREF-RENAME");
        match crate::io::xref::rename_reference(
            &mut self.tabs[i].scene.session.document,
            id.key,
            &new_name,
        ) {
            Ok(()) => {
                if drawing {
                    self.tabs[i].scene.bump_geometry();
                    self.refresh_layer_panel();
                    self.refresh_properties();
                }
                self.tabs[i].dirty = true;
                self.xref_ui.xref_manager.rename = None;
                self.refresh_xref_manager();
                self.highlight_selected_references();
            }
            Err(error) => {
                self.discard_last_undo_entry(i);
                self.command_line.push_error(&error);
            }
        }
        Task::none()
    }

    /// The resolved location, including for a relative Saved Path.
    fn on_xref_detail_open_location(&mut self, location: String) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            // Use the scanner's resolved path even for the Saved Path cell.
            // A stored relative path may be relative to a nested owner.
            let result = std::path::absolute(location)
                .and_then(|path| std::fs::metadata(&path).map(|_| path))
                .map_err(|error| error.to_string())
                .and_then(|path| crate::sys::reveal_in_file_manager(&path));
            if let Err(error) = result {
                self.command_line.push_error(
                    crate::tf!("Could not open file location: {error}").as_ref(),
                );
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = location;
        Task::none()
    }

    /// Toggle one palette row (stable row id) in the multi-selection set.
    fn on_xref_manager_select(
        &mut self,
        id: crate::ui::window::xref_manager::XrefRowId,
    ) -> Task<Message> {
        use crate::ui::window::xref_manager::SelectExtend;
        // Normal GUI list behavior off the globally tracked
        // modifiers (same source as the layer list): plain click
        // selects one row, Ctrl/Cmd toggles, Shift extends a range.
        let extend = if self.keys.ctrl_down {
            SelectExtend::Toggle
        } else if self.keys.shift_down {
            SelectExtend::Range
        } else {
            SelectExtend::Single
        };
        self.xref_ui.xref_manager.click_select(&id, extend);
        self.xref_ui.xref_manager.keys_active = true;
        self.highlight_selected_references();
        self.select_ifc_reference_details()
    }

    /// Open the file picker for Select New Path (anchor entry).
    fn on_xref_path_pick() -> Task<Message> {
        Task::perform(
            async {
                let handle = crate::sys::file_dialog()
                    .set_title(crate::t!("Select New Path").as_ref())
                    .pick_file()
                    .await;
                match handle {
                    Some(h) => Ok(crate::sys::handle_path(&h)),
                    None => Err("Cancelled".to_string()),
                }
            },
            |v0| Message::Xref(XrefMsg::PathPickResult(v0)),
        )
    }

    /// Select New Path: store the picked file on the reference and show it. A
    /// drawing is read at once, in the same undo step, since until then the
    /// old one stays on screen and in a plot. An unloaded one stays unloaded.
    fn select_new_reference_path(
        &mut self,
        i: usize,
        key: u64,
        kind: crate::io::xref_model::RefKind,
        path: &std::path::Path,
    ) {
        use crate::io::xref_model::RefKind;

        self.push_undo_snapshot(i, "XREF-PATH");
        let files = self.tabs[i].reference_files();
        let stored = crate::io::xref::set_ref_path(
            &mut self.tabs[i].scene.session.document,
            key,
            &path.to_string_lossy(),
        );
        match stored {
            Ok(name) => {
                self.tabs[i].mark_moved_references(&files);
                if kind == RefKind::DwgXref
                    && !crate::io::xref::ifc_slice::is_ifc(path)
                    && !self.tabs[i].xref_unloaded.contains(&key)
                {
                    let host = self.tabs[i].current_path.clone();
                    self.reload_rows(i, &[(key, name, kind, false)], host.as_deref());
                } else {
                    self.command_line.push_output(
                        crate::tf!("XREF: Path set for \"{}\" — Reload to apply.", name).as_ref(),
                    );
                }
                if kind == RefKind::Image {
                    self.post_image_ref_op(i);
                } else {
                    self.post_ref_op(i);
                }
            }
            Err(msg) => self.command_line.push_error(msg.as_str()),
        }
        self.refresh_xref_manager();
    }

    /// Reload every direct reference (toolbar Reload All).
    fn on_xref_manager_reload_all(&mut self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        return self.dispatch_command("XRELOAD");
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.reload_file_refs(self.active_tab);
            if let Some(task) = self.start_ifc_reload(None, Vec::new()) {
                return task;
            }
            self.xref_manager_reload_all();
            Task::none()
        }
    }

    fn on_xref_toggle_row_type(
        &mut self,
        id: crate::ui::window::xref_manager::XrefRowId,
    ) -> Task<Message> {
        use crate::io::xref_model::{RefKind, RefType};
        use crate::ui::window::xref_manager::{SelectExtend, XrefPaletteOp};
        let manager = &mut self.xref_ui.xref_manager;
        if cfg!(target_arch = "wasm32")
            || manager.source_tab_id != Some(self.tabs[self.active_tab].id)
        {
            return Task::none();
        }
        let Some(entry) = manager.row_index(&id).and_then(|i| manager.entries.get(i))
        else {
            return Task::none();
        };
        if entry.parent_key.is_some() || entry.kind != RefKind::DwgXref {
            return Task::none();
        }
        let next = match entry.ref_type {
            RefType::Attach => RefType::Overlay,
            RefType::Overlay => RefType::Attach,
        };
        manager.click_select(&id, SelectExtend::Single);
        self.xref_manager_op(XrefPaletteOp::SetRefType(next));
        Task::none()
    }

    /// Row-scoped palette operation: selects the row by stable id, then
    /// applies the operation to it.
    fn on_xref_row_op(
        &mut self,
        id: crate::ui::window::xref_manager::XrefRowId,
        op: crate::ui::window::xref_manager::XrefPaletteOp,
    ) -> Task<Message> {
        // Open is not a palette op — it navigates to the file.
        if op == crate::ui::window::xref_manager::XrefPaletteOp::Open {
            self.xref_ui.xref_manager.right_click_select(&id);
            self.xref_ui.xref_manager.row_flyout = Default::default();
            if let Some(index) = self.xref_ui.xref_manager.row_index(&id) {
                if let Some(entry) = self.xref_ui.xref_manager.entries.get(index) {
                    if let Some(found) = entry.found_at.clone() {
                        let is_dwg = found.to_ascii_lowercase().ends_with(".dwg")
                            || found.to_ascii_lowercase().ends_with(".dxf");
                        #[cfg(not(target_arch = "wasm32"))]
                        if !is_dwg
                            && !crate::modules::insert::xattach::is_reference_document(
                                std::path::Path::new(&found),
                            )
                        {
                            self.command_line.push_error(
                                crate::tf!(
                                    "XOPEN: \"{}\" is not opened: it is not an image, PDF or other reference file, and it can be a program.",
                                    found
                                )
                                .as_ref(),
                            );
                            return Task::none();
                        }
                        self.command_line.push_output(
                            crate::tf!("XOPEN: opening \"{}\".", found).as_ref(),
                        );
                        if is_dwg {
                            return self.update(Message::FileOpen(
                                FileOpenMsg::OpenRecent(std::path::PathBuf::from(found)),
                            ));
                        } else {
                            #[cfg(not(target_arch = "wasm32"))]
                            return crate::sys::open_local_path(
                                std::path::Path::new(&found),
                                self.windows.main_window,
                            );
                        }
                    } else {
                        self.command_line.push_error(
                            crate::t!("File not found — check the saved path.").as_ref(),
                        );
                    }
                }
            }
            return Task::none();
        }
        // Attach prompts the file dialog to pick a drawing to attach.
        if matches!(op, crate::ui::window::xref_manager::XrefPaletteOp::Attach) {
            self.xref_ui.xref_manager.right_click_select(&id);
            self.xref_ui.xref_manager.row_flyout = Default::default();
            self.command_line.push_output(crate::t!("XATTACH").as_ref());
            return self.update(Message::AttachFile(AttachFileMsg::XAttachPick));
        }
        // Row-scoped op: select the row first, then run the op.
        self.xref_ui.xref_manager.right_click_select(&id);
        self.xref_ui.xref_manager.row_flyout = Default::default();
        #[cfg(not(target_arch = "wasm32"))]
        if op == crate::ui::window::xref_manager::XrefPaletteOp::Reload {
            if let Some(task) = self.start_ifc_menu_reload() {
                return task;
            }
        }
        self.xref_manager_op(op);
        Task::none()
    }

    /// Prefill the command line for Find & Replace for a specific row id.
    fn on_xref_row_find_replace_prompt(
        &mut self,
        id: crate::ui::window::xref_manager::XrefRowId,
    ) -> Task<Message> {
        self.xref_ui.xref_manager.right_click_select(&id);
        self.xref_ui.xref_manager.row_flyout = Default::default();
        let prefill = if let Some(index) = self.xref_ui.xref_manager.row_index(&id) {
            self.xref_ui.xref_manager.entries.get(index).map_or_else(
                || "XREF Path Find ".to_string(),
                |entry| {
                    let saved = &entry.saved_path;
                    if let Some(parent) = std::path::Path::new(saved)
                        .parent()
                        .and_then(|p| p.to_str())
                    {
                        if !parent.is_empty() {
                            format!("XREF Path Find \"{}\" ", parent)
                        } else {
                            "XREF Path Find ".to_string()
                        }
                    } else {
                        "XREF Path Find ".to_string()
                    }
                },
            )
        } else {
            "XREF Path Find ".to_string()
        };
        self.command_line.input = prefill;
        self.command_line.reset_autocomplete();
        self.command_line.cancel_history_navigation();
        self.command_line.push_info(
            crate::t!("Specify replacement path: XREF Path Find <old> <new>").as_ref(),
        );
        self.focus_cmd_input()
    }
}

// ── quit_list ──
// The list of open drawings shown when the application quits.

impl OpenCADStudio {
    /// The unsaved dialog shows the list of drawings: a quit is pending in
    /// the desktop editor (the web editor keeps one question per drawing).
    pub(in crate::app) fn quit_list_shown(&self) -> bool {
        cfg!(not(target_arch = "wasm32"))
            && matches!(self.pending.pending_close, Some(crate::app::PendingClose::Quit))
    }

    /// The list's lines: only drawings with unsaved changes (plus any drawing
    /// actively saving or saved during this quit flow).
    pub(in crate::app) fn quit_list_lines(&self) -> Vec<crate::ui::window::close_drawings::Line> {
        use crate::ui::window::close_drawings::{Line, State};
        let list = &self.pending.quit_list;
        self.tabs
            .iter()
            .filter_map(|tab| {
                if tab.is_start || tab.block_test.is_some() {
                    return None;
                }
                #[cfg(not(target_arch = "wasm32"))]
                let saving = self.file_jobs.active_save_jobs.contains_key(&tab.id)
                    && !self.autosave_is_running(tab.id);
                #[cfg(target_arch = "wasm32")]
                let saving = false;
                if !tab.dirty && !saving && !list.saved.contains(&tab.id) {
                    return None;
                }
                let save = !list.unticked.contains(&tab.id);
                let state = if saving {
                    State::Saving
                } else if !tab.dirty {
                    State::Saved
                } else if list.failed.contains(&tab.id) {
                    State::Failed { save }
                } else {
                    State::Unsaved { save }
                };
                Some(Line {
                    id: tab.id,
                    name: tab.tab_display_name(),
                    folder: tab
                        .current_path
                        .as_deref()
                        .and_then(|p| p.parent())
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    state,
                })
            })
            .collect()
    }

    pub(in crate::app) fn quit_list_tick_all(&mut self, save: bool) {
        if self.pending.quit_list.applying {
            return;
        }
        self.pending.quit_list.unticked = if save {
            Default::default()
        } else {
            self.tabs
                .iter()
                .filter(|tab| tab.dirty && tab.block_test.is_none())
                .map(|tab| tab.id)
                .collect()
        };
    }

    /// Apply: save the ticked drawings one after the other, then quit.
    pub(in crate::app) fn apply_quit_list(&mut self) -> Task<Message> {
        self.pending.quit_list.applying = true;
        self.pending.quit_list.failed.clear();
        self.continue_quit_list()
    }

    /// The next step of Apply: save the next ticked drawing, or quit when
    /// none is left. A drawing that has a file is saved with the list still
    /// on screen (its line shows Saving); a new drawing first asks for a name.
    pub(in crate::app) fn continue_quit_list(&mut self) -> Task<Message> {
        let Some(idx) = self.next_unsaved_at_quit() else {
            self.pending.pending_close = None;
            self.pending.quit_list = Default::default();
            return Task::batch([self.close_unsaved_dialog_window(), self.exit_app()]);
        };
        let tab_id = self.tabs[idx].id;
        self.pending.quit_list.current = Some(tab_id);
        self.pending.pending_close = Some(crate::app::PendingClose::Quit);
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.tabs[idx].recovery_save_as_required {
                if let Some(path) = self.tabs[idx].current_path.clone() {
                    let version = self.tabs[idx].scene.session.document.version;
                    self.prepare_native_save(idx);
                    return self.queue_native_save(
                        idx,
                        crate::app::NativeSave {
                            path,
                            version,
                            purpose: crate::app::SavePurpose::Manual,
                            continuation: crate::app::SaveContinuation::Quit,
                            set_current_path: false,
                            check_external_change: true,
                        },
                    );
                }
            }
            self.active_tab = idx;
            self.save_dialog.save_dialog_for_unsaved = true;
            let close = self.close_unsaved_dialog_window();
            let save = self.save_with_default_format(idx);
            Task::batch([close, save])
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.on_unsaved_dialog_save()
        }
    }
}
