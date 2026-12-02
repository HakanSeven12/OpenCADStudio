//! How the application handles `FileImportMsg`, the messages of `crate::ui::messages`.

use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::PdfMsg;
use crate::ui::messages::FileImportMsg;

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
            FileImportMsg::DocxEmbedReady(id, generation, ticket, result) => {
                if self.dialogs.import_dialogs.docx_drop_read == Some(ticket.id) {
                    self.dialogs.import_dialogs.docx_drop_read = None;
                }
                if self.import_target(id, generation) != Some(self.active_tab)
                    || !self.window_read_current(ticket, crate::app::ModalKind::DocxDrop)
                {
                    return Task::none();
                }
                self.update(Message::FileImport(FileImportMsg::InsertObjectResult(result)))
            }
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
            FileImportMsg::DocxImportReady(id, generation, ticket, result) => {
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
                        let task = self.update(Message::Pdf(PdfMsg::ImportPickResult(Ok((path, bytes)))));
                        if from_drop {
                            self.dialogs.import_dialogs.docx_drop_read = Some(self.file_jobs.import_window_read);
                        }
                        task
                    }
                    Err(error) => {
                        self.command_line.push_error(&format!("DOCXIMPORT: {error}"));
                        Task::none()
                    }
                }
            }
            FileImportMsg::AttOutSave(text, Some(path)) => {
                self.on_attout_save(text, path);
                Task::none()
            }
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
            FileImportMsg::PictureImportFinished(tab_id, generation, path, format, prompt, read) => self
                .finish_picture_import(tab_id, generation, path.as_deref(), format, prompt, read),
            // Web CENTERLTYPEFILE: the picked .lin/.dnl file's text arrived —
            // load its linetypes, then record the setting under the file's
            // name (the native command reads the typed path inside
            // `set_centerline_setting` instead).
            #[cfg(target_arch = "wasm32")]
            FileImportMsg::CenterlineLinetypeFilePicked(Some((name, source))) => {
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
            #[cfg(target_arch = "wasm32")]
            FileImportMsg::CenterlineLinetypeFilePicked(None) => Task::none(),
            FileImportMsg::PageSetupImportFile(path) => self.on_page_setup_import_file(path),
        }
    }
}
