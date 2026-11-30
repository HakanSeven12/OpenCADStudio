//! Convert a Word document in a temporary LibreOffice profile, then open it
//! in the same page and placement dialog as PDFIMPORT.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use super::{Message, OpenCADStudio};
use iced::Task;

inventory::submit!(crate::command::CommandRegistration {
    names: &["DOCXIMPORT"]
});

const MISSING_LIBREOFFICE: &str = "DOCX import requires LibreOffice Writer (soffice).";

fn soffice() -> Option<&'static Path> {
    static EXECUTABLE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXECUTABLE
        .get_or_init(|| {
            let names: &[&str] = if cfg!(windows) {
                &["soffice.com", "soffice.exe"]
            } else {
                &["soffice"]
            };
            let from_path = std::env::var_os("PATH")
                .into_iter()
                .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
                .flat_map(|dir| names.iter().map(move |name| dir.join(name)));
            let mut installed = Vec::new();
            #[cfg(target_os = "macos")]
            {
                installed.push(PathBuf::from(
                    "/Applications/LibreOffice.app/Contents/MacOS/soffice",
                ));
                if let Some(home) = std::env::var_os("HOME") {
                    installed.push(
                        PathBuf::from(home)
                            .join("Applications/LibreOffice.app/Contents/MacOS/soffice"),
                    );
                }
            }
            #[cfg(target_os = "windows")]
            for root in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
                if let Some(dir) = std::env::var_os(root) {
                    installed.extend(names.iter().map(|name| {
                        PathBuf::from(&dir)
                            .join("LibreOffice")
                            .join("program")
                            .join(name)
                    }));
                }
            }
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            installed.push(PathBuf::from("/usr/bin/soffice"));
            from_path.chain(installed).find(|path| path.is_file())
        })
        .as_deref()
}

pub(crate) fn menu_label() -> &'static str {
    if soffice().is_some() {
        "Word Import (DOCX)"
    } else {
        "Word Import (LibreOffice required)"
    }
}

fn convert(executable: &Path, path: &Path) -> Result<Vec<u8>, String> {
    let source = path.canonicalize().map_err(|err| err.to_string())?;
    if !source.is_file() {
        return Err("Select a DOCX file.".into());
    }
    let temp = tempfile::tempdir().map_err(|err| err.to_string())?;
    let profile = url::Url::from_directory_path(temp.path().join("profile"))
        .map_err(|_| "Cannot create the temporary LibreOffice profile.")?;
    let mut child = Command::new(executable)
        .arg(format!("-env:UserInstallation={profile}"))
        .args(["--headless", "--convert-to", "pdf", "--outdir"])
        .arg(temp.path())
        .arg(&source)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| err.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(format!("LibreOffice exited with {status}.")),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match result {
                    Err(err) => err.to_string(),
                    _ => "LibreOffice conversion timed out.".into(),
                });
            }
        }
    }
    let stem = source.file_stem().ok_or("The DOCX has no file name.")?;
    let mut output = temp.path().join(stem);
    output.set_extension("pdf");
    let bytes = std::fs::read(output)
        .map_err(|err| format!("LibreOffice did not produce a readable PDF ({err})."))?;
    if !bytes.starts_with(b"%PDF-") {
        return Err("LibreOffice did not produce a valid PDF.".into());
    }
    Ok(bytes)
}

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
            move |path| Message::DocxImportPicked(id, generation, path),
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
            move || convert(executable, &path).map(|bytes| (path, Arc::new(bytes))),
            move |result| Message::DocxImportReady(id, generation, ticket, result),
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
        assert!(convert(&temp.path().join("missing-soffice"), &docx).is_err());
    }

    #[test]
    #[ignore = "requires LibreOffice Writer"]
    fn docx_import_converts_a_word_file_into_a_pdf() {
        use std::io::Write;
        let temp = tempfile::tempdir().unwrap();
        let docx = temp.path().join("drawing.docx");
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
        assert_eq!(app.pdf_import_file.as_ref().unwrap().path, path);
        assert_eq!(crate::scene::model::pdf_raster::page_count(path), Some(1));
        let content = crate::scene::model::pdf_vector::page_content(path, "1").unwrap();
        assert!(content
            .texts
            .iter()
            .any(|text| text.text.contains("Drawing title")));
    }
}
