//! Convert a Word document in a temporary LibreOffice profile, then open it
//! in the same page and placement dialog as PDFIMPORT.

use std::path::PathBuf;
use std::sync::Arc;

use super::{Message, OpenCADStudio};
use crate::io::office::{convert_docx_to_pdf, soffice};
use iced::Task;
use crate::ui::messages::FileImportMsg;

inventory::submit!(crate::command::CommandRegistration {
    names: &["DOCXIMPORT"]
});

const MISSING_LIBREOFFICE: &str = "DOCX import requires LibreOffice Writer (soffice).";

impl OpenCADStudio {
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
            move |result| Message::FileImport(FileImportMsg::DocxImportReady(id, generation, ticket, result)),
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
    #[ignore = "requires LibreOffice Writer"]
    fn docx_import_converts_a_word_file_into_a_pdf() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let docx = temp.path().join("drawing title.v2.docx");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&docx).unwrap());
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
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let task = app.update_root(Message::FileDropped(docx.clone()));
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
}
