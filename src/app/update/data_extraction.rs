//! How the application handles `DataExtractionMsg`, the messages of `crate::ui::window::annotation_data`.

use super::*;
use crate::ui::window::annotation_data::DataExtractionMsg;

impl OpenCADStudio {
    pub(super) fn update_data_extraction(&mut self, msg: DataExtractionMsg) -> Task<Message> {
        match msg {
            DataExtractionMsg::Open => {
                self.open_data_extraction();
                Task::none()
            }
            DataExtractionMsg::Field(field) => self.on_data_extraction_field(field),
            DataExtractionMsg::Back => {
                self.data_links.data_extraction.back();
                Task::none()
            }
            DataExtractionMsg::Next => self.on_data_extraction_next(),
            DataExtractionMsg::BrowseSettings => self.on_data_extraction_browse_settings(),
            DataExtractionMsg::BrowseSettingsResult(path) => {
                self.on_data_extraction_browse_settings_result(path)
            }
            DataExtractionMsg::AddDrawings => self.on_data_extraction_add_drawings(),
            DataExtractionMsg::AddDrawingsResult(Ok(paths)) => {
                self.on_data_extraction_add_drawings_result(paths)
            }
            DataExtractionMsg::AddDrawingsResult(Err(error)) => {
                self.data_links.data_extraction.error = error;
                Task::none()
            }
            DataExtractionMsg::AddFolder => self.on_data_extraction_add_folder(),
            DataExtractionMsg::AddFolderResult(path) => {
                self.on_data_extraction_add_folder_result(path)
            }
            DataExtractionMsg::ClearSources => {
                self.data_links.data_extraction.source_files.clear();
                Task::none()
            }
            DataExtractionMsg::BrowseOutput => self.on_data_extraction_browse_output(),
            DataExtractionMsg::BrowseOutputResult(path) => {
                self.on_data_extraction_browse_output_result(path)
            }
            DataExtractionMsg::Finish => self.on_data_extraction_finish(),
            DataExtractionMsg::SaveDrawing => self.on_data_extraction_save_drawing(),
            DataExtractionMsg::SaveDrawingResult(path) => {
                self.on_data_extraction_save_drawing_result(path)
            }
            DataExtractionMsg::Save(csv) => {
                let csv_clone = csv.clone();
                Task::perform(
                    async move {
                        let path = crate::sys::file_dialog()
                            .set_title(crate::t!("Save Data Extraction").as_ref())
                            .set_file_name("extraction.csv")
                            .add_filter(crate::t!("CSV").as_ref(), &["csv"])
                            .add_filter(crate::t!("All Files").as_ref(), &["*"])
                            .save_file()
                            .await
                            .map(|h| crate::sys::handle_path(&h));
                        (csv_clone, path)
                    },
                    |(csv, path)| Message::DataExtraction(DataExtractionMsg::SaveResult(csv, path)),
                )
            }
            DataExtractionMsg::SaveResult(csv, Some(path)) => {
                let fname = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                // The browser has no writable path behind the picked name:
                // the CSV leaves as a download instead of an fs::write.
                #[cfg(target_arch = "wasm32")]
                let write_result: Result<(), String> = {
                    crate::sys::download_bytes(&fname, csv.as_bytes());
                    Ok(())
                };
                #[cfg(not(target_arch = "wasm32"))]
                let write_result = std::fs::write(&path, csv.as_bytes()).map_err(|e| e.to_string());
                match write_result {
                    Ok(()) => {
                        let rows = csv.lines().count().saturating_sub(1);
                        self.command_line.push_output(
                            crate::tf!("DATAEXTRACTION  {rows} rows → \"{fname}\"").as_ref(),
                        );
                    }
                    Err(e) => self
                        .command_line
                        .push_error(crate::tf!("DATAEXTRACTION: write failed: {e}").as_ref()),
                }
                Task::none()
            }
            DataExtractionMsg::SaveResult(_, None) => Task::none(),
            DataExtractionMsg::ExtractionOutdated(choice) => self.on_extraction_outdated(choice),
        }
    }
}
