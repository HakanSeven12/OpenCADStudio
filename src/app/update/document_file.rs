//! How the application handles `DocumentFileMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::RecoveryMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::ImageMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::DocumentFileMsg;

impl OpenCADStudio {
    pub(super) fn update_document_file(&mut self, msg: DocumentFileMsg) -> Task<Message> {
        match msg {
            DocumentFileMsg::FileDropped(path) => {
                // Desktop drag & drop (#344): accept the formats the Open
                // dialog accepts — a drop has no picker filter, so anything
                // else reports instead of failing silently in the parser.
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                #[cfg(not(target_arch = "wasm32"))]
                if ext == "pdf"
                    && self.tabs.get(self.active_tab).is_some_and(|tab| !tab.is_start)
                {
                    return self.open_pdf_import_file(&path.to_string_lossy());
                }
                if ext == "scr" {
                    return self.dispatch_command(&format!("SCRIPT \"{}\"", path.display()));
                }
                if matches!(ext.as_str(), "svg" | "svgz") {
                    return self.dispatch_command(&format!("_SVGINFILE {}", path.display()));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if ext == "docx" && self.tabs.get(self.active_tab).is_some_and(|tab| !tab.is_start) {
                    return self.offer_docx_drop(path);
                }
                // A picture is attached as IMAGEATTACH attaches it.
                if matches!(
                    ext.as_str(),
                    "png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "webp" | "gif"
                ) {
                    return self.update(Message::Image(ImageMsg::PickResult(crate::io::image_file_size(path))));
                }
                if !matches!(ext.as_str(), "dwg" | "dxf" | "bak" | "sv$")
                    && ocs_save::external_format(&ext).is_none()
                {
                    self.command_line.push_error(
                        crate::tf!("Unsupported file type: {}", path.display()).as_ref(),
                    );
                    return Task::none();
                }
                // A load or recovery report owns the open slot; queue another
                // drop until that state is acknowledged.
                if self.file_jobs.opening.is_some() || self.dialog_open(super::super::ModalKind::Recovery) {
                    self.pending.pending_opens.push_back(path);
                    Task::none()
                } else if let Some(idx) = self.tab_showing(&path) {
                    self.update(Message::Tab(TabMsg::Switch(idx)))
                } else {
                    self.update(Message::FileOpen(FileOpenMsg::OpenRecent(path)))
                }
            }
            DocumentFileMsg::FileOpened(open_id, Ok((name, path, doc, caches, ifccad_session))) => {
                if self.file_jobs.opening.as_ref().map(|opening| opening.id) != Some(open_id) {
                    return Task::none();
                }
                #[cfg(target_arch = "wasm32")]
                let loaded_name = name.clone();
                let task = self.on_file_opened(name, path, doc, caches, ifccad_session);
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
                if e.recovery_available {
                    if let Some(opening) = self.file_jobs.opening.as_mut() {
                        opening.recovery_error = Some(e.message);
                        opening.recovery_read_stats = e.read_stats;
                        if controlled {
                            return self.update(Message::Recovery(RecoveryMsg::Attempt));
                        }
                        self.active_modal = Some(super::super::ModalKind::RecoveryPrompt);
                        return Task::none();
                    }
                }
                // If the user cancelled, the overlay was already cleared and
                // we suppress the noise.
                let opening = self.file_jobs.opening.take();
                if let Some(opening) = opening.filter(|_| e.message != "Cancelled") {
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
                    let mut report = crate::io::recovery::RecoveryReport::failed(
                        opening.source_path,
                        opening.name,
                        opening.size_bytes,
                        e.source_sha256,
                        e.read_stats,
                        failure_phase,
                        e.message,
                        total_ms,
                    );
                    report.persist(&crate::BUILD_INFO);
                    self.file_jobs.recovery_report = Some(report);
                    // The report modal holds the open queue; an automation
                    // client already has the error and must be able to open
                    // the next drawing.
                    if !controlled {
                        self.active_modal = Some(super::super::ModalKind::Recovery);
                        return Task::none();
                    }
                }
                // A drawing that fails to parse must not strand the ones queued
                // behind it.
                self.drain_pending_open()
            }
            DocumentFileMsg::ClearScene => {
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
            DocumentFileMsg::NewFromTemplate(Some(path)) => {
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
            DocumentFileMsg::NewFromTemplate(None) => Task::none(),
        }
    }
}
