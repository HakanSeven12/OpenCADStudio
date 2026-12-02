//! How the application handles `PdfMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::PdfMsg;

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
