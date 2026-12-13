//! Convert a Word document in a temporary LibreOffice profile, then open it
//! in the same page and placement dialog as PDFIMPORT.

use std::path::PathBuf;
use std::sync::Arc;

use super::{Message, OpenCADStudio};
use crate::io::office::{convert_docx_to_pdf, soffice};
use crate::ui::messages::FileImportMsg;
use iced::Task;

inventory::submit!(crate::command::CommandRegistration {
    names: &["DOCXIMPORT"]
});

const MISSING_LIBREOFFICE: &str = "DOCX import requires LibreOffice Writer (soffice).";

impl OpenCADStudio {
    pub(in crate::app) fn offer_docx_drop(&mut self, path: PathBuf) -> Task<Message> {
        let tab = &self.tabs[self.active_tab];
        self.dialogs.import_dialogs.docx_drop_queue.push_back(
            crate::ui::window::import_dialogs::DocxDropState {
                tab_id: tab.id,
                generation: tab.document_generation,
                path,
            },
        );
        Task::none()
    }

    pub(in crate::app) fn present_next_docx_drop(&mut self) -> bool {
        use crate::app::ModalKind;
        let queue = &mut self.dialogs.import_dialogs.docx_drop_queue;
        if queue.is_empty() {
            return false;
        }
        queue.retain(|drop| {
            self.tabs
                .iter()
                .any(|tab| tab.id == drop.tab_id && tab.document_generation == drop.generation)
        });
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return false;
        };
        if tab.active_cmd.is_some()
            || self.active_modal.is_some()
            || self.dialog_open(ModalKind::DocxDrop)
            || self.dialog_open(ModalKind::SpreadsheetDrop)
            || self.dialog_open(ModalKind::PdfImportFile)
            || self.dialog_open(ModalKind::PdfPassword)
            || self.dialogs.import_dialogs.docx_drop_read == Some(self.file_jobs.import_window_read)
            || self.dialogs.import_dialogs.spreadsheet_drop_read
                == Some(self.file_jobs.import_window_read)
        {
            return false;
        }
        let queue = &mut self.dialogs.import_dialogs.docx_drop_queue;
        let Some(drop) = queue.iter().position(|drop| drop.tab_id == tab.id) else {
            return false;
        };
        self.dialogs.import_dialogs.docx_drop = queue.remove(drop);
        self.reset_modal_geometry();
        self.active_modal = Some(ModalKind::DocxDrop);
        true
    }

    pub(in crate::app) fn choose_docx_drop(&mut self, embed: bool) -> Task<Message> {
        use crate::app::ModalKind;
        if !self.enter_tool(ModalKind::DocxDrop) {
            return Task::none();
        }
        let pending = self.dialogs.import_dialogs.docx_drop.take();
        self.close_active_modal();
        let Some(crate::ui::window::import_dialogs::DocxDropState {
            tab_id: id,
            generation,
            path,
        }) = pending
        else {
            return Task::none();
        };
        if self.import_target(id, generation) != Some(self.active_tab) {
            return Task::none();
        }
        if !embed {
            if soffice().is_none() {
                return Task::none();
            }
            let task = self.start_docx_import(path);
            self.dialogs.import_dialogs.docx_drop_read = Some(self.file_jobs.import_window_read);
            return task;
        }
        let mut ticket = self.start_window_read(ModalKind::DocxDrop);
        // An accepted choice closes the tool while the file is being read.
        ticket.from_window = false;
        self.dialogs.import_dialogs.docx_drop_read = Some(ticket.id);
        crate::app::update::background_task(
            "INSERTOBJ",
            move || crate::io::ole_embed::EmbeddedImage::from_document(&path),
            move |result| {
                Message::FileImport(FileImportMsg::DocxEmbedReady(
                    id, generation, ticket, result,
                ))
            },
        )
    }

    pub(in crate::app) fn pick_docx_import(&mut self) -> Task<Message> {
        if soffice().is_none() {
            self.command_line.push_error(MISSING_LIBREOFFICE);
            return Task::none();
        }
        let Some(tab) = self.tabs.get(self.active_tab).filter(|tab| !tab.is_start) else {
            self.command_line
                .push_error("Open a drawing before importing a DOCX file.");
            return Task::none();
        };
        let (id, generation) = (tab.id, tab.document_generation);
        Task::perform(
            async {
                crate::sys::file_dialog()
                    .set_title("Select Word Document")
                    .add_filter("Word documents", &["docx"])
                    .pick_file()
                    .await
                    .map(|handle| crate::sys::handle_path(&handle))
            },
            move |path| Message::FileImport(FileImportMsg::DocxImportPicked(id, generation, path)),
        )
    }

    pub(in crate::app) fn start_docx_import(&mut self, path: PathBuf) -> Task<Message> {
        let Some(executable) = soffice() else {
            self.command_line.push_error(MISSING_LIBREOFFICE);
            return Task::none();
        };
        let tab = &self.tabs[self.active_tab];
        let (id, generation) = (tab.id, tab.document_generation);
        let ticket = self.start_window_read(crate::app::ModalKind::PdfImportFile);
        self.command_line
            .push_info(&format!("Converting {}…", path.display()));
        crate::app::update::background_task(
            "DOCXIMPORT",
            move || convert_docx_to_pdf(executable, &path).map(|bytes| (path, Arc::new(bytes))),
            move |result| {
                Message::FileImport(FileImportMsg::DocxImportReady(
                    id, generation, ticket, result,
                ))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docx_import_reports_an_unavailable_converter() {
        let temp = tempfile::tempdir().unwrap();
        let docx = temp.path().join("drawing.docx");
        std::fs::write(&docx, []).unwrap();
        assert!(convert_docx_to_pdf(&temp.path().join("missing-soffice"), &docx).is_err());
    }

    #[test]
    fn docx_import_queues_drops_during_a_command_and_escape_skips_only_one() {
        use crate::ui::command_line::CommandLineMsg;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update_root(Message::Command("LINE".into()));
        assert!(app.tabs[app.active_tab].active_cmd.is_some());
        let _ = app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileDropped("first.docx".into())));
        let _ = app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileDropped("second.docx".into())));
        assert!(!app.dialog_open(crate::app::ModalKind::DocxDrop));

        let escape = Message::CommandLine(CommandLineMsg::Escape);
        let _ = app.update_root(escape.clone());
        assert_eq!(
            app.dialogs.import_dialogs.docx_drop.as_ref().unwrap().path,
            PathBuf::from("first.docx")
        );
        let _ = app.update_root(escape.clone());
        assert_eq!(
            app.dialogs.import_dialogs.docx_drop.as_ref().unwrap().path,
            PathBuf::from("second.docx")
        );
        let _ = app.update_root(escape);
        assert!(!app.dialog_open(crate::app::ModalKind::DocxDrop));
    }

    fn write_test_docx(docx: &std::path::Path) {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(docx).unwrap());
        for (name, xml) in [
            (
                "[Content_Types].xml",
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#,
            ),
            (
                "word/document.xml",
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Drawing title</w:t></w:r></w:p></w:body></w:document>"#,
            ),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    #[ignore = "requires LibreOffice Writer"]
    fn docx_import_converts_a_word_file_into_a_pdf() {
        let temp = tempfile::tempdir().unwrap();
        let docx = temp.path().join("drawing title.v2.docx");
        write_test_docx(&docx);
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileDropped(docx.clone())));
        assert!(app.dialog_open(crate::app::ModalKind::DocxDrop));
        let task = app.update_root(Message::FileImport(FileImportMsg::DocxDropImport));
        app.drive_headless_task(task)
            .expect("convert the dropped DOCX");
        assert!(app.dialog_open(crate::app::ModalKind::PdfImportFile));
        let path = docx.to_str().unwrap();
        assert_eq!(app.pdf_dialogs.pdf_import_file.as_ref().unwrap().path, path);
        assert_eq!(crate::scene::model::pdf_raster::page_count(path), Some(1));
        let content = crate::scene::model::pdf_vector::page_content(path, "1").unwrap();
        assert!(content
            .texts
            .iter()
            .any(|text| text.text.contains("Drawing title")));
    }

    #[test]
    #[ignore = "requires LibreOffice Writer for the page preview"]
    fn docx_import_can_embed_the_original_with_a_page_preview_for_plotting() {
        use crate::command::StepInput;
        use glam::DVec3;

        let folder = tempfile::tempdir().unwrap();
        let docx = folder.path().join("Antet draft.docx");
        write_test_docx(&docx);
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update_root(Message::DocumentFile(crate::ui::messages::DocumentFileMsg::FileDropped(docx.clone())));
        let task = app.update_root(Message::CommandLine(
            crate::ui::command_line::CommandLineMsg::Finalize,
        ));
        app.drive_headless_task(task).unwrap();
        let _ = app.feed_command(StepInput::Point(DVec3::ZERO));
        let _ = app.feed_command(StepInput::Point(DVec3::new(210.0, 0.0, 0.0)));

        let scene = &app.tabs[app.active_tab].scene;
        let ole = scene
            .session
            .document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Ole2Frame(ole) => Some(ole),
                _ => None,
            })
            .expect("the placed OLE document");
        let file = crate::io::ole_embed::packaged_file(ole).unwrap();
        assert_eq!(file.bytes, std::fs::read(&docx).unwrap());
        assert!(
            scene
                .paper_plot_images()
                .iter()
                .any(|entry| entry.image.file_path == "OLE2FRAME"
                    && entry.image.height > entry.image.width),
            "the plot uses the portrait page preview"
        );
    }
}
