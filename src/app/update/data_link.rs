//! How the application handles `DataLinkMsg`, the messages of `crate::ui::window::annotation_data`.

use super::*;
use crate::ui::window::annotation_data::DataLinkMsg;

impl OpenCADStudio {
    pub(super) fn update_data_link(&mut self, msg: DataLinkMsg) -> Task<Message> {
        match msg {
            DataLinkMsg::ManagerOpen => {
                let from_table = self.active_modal == Some(super::super::ModalKind::InsertTable);
                self.open_data_link_manager(from_table);
                Task::none()
            }
            DataLinkMsg::New => self.on_data_link_new(),
            DataLinkMsg::Select(handle) => self.on_data_link_select(handle),
            DataLinkMsg::Edit => self.on_data_link_edit(),
            DataLinkMsg::EditCancel => {
                self.data_links.data_link_manager.editing = false;
                self.data_links.data_link_manager.editing_handle = None;
                self.data_links.data_link_manager.status.clear();
                Task::none()
            }
            DataLinkMsg::Field(field) => self.on_data_link_field(field),
            DataLinkMsg::Browse => self.on_data_link_browse(),
            DataLinkMsg::BrowseResult(path) => self.on_data_link_browse_result(path),
            DataLinkMsg::Save => self.on_data_link_save(),
            DataLinkMsg::Delete => self.on_data_link_delete(),
            DataLinkMsg::Insert => self.on_data_link_insert(),
            DataLinkMsg::Close => self.on_data_link_close(),
            // Web DATALINK: the picked .csv's bytes arrived — register them
            // as the link's in-session source, then run the same table-insert
            // path the native typed-path command feeds.
            #[cfg(target_arch = "wasm32")]
            DataLinkMsg::CsvPicked(picked) => self.on_datalink_csv_picked(picked),
            DataLinkMsg::CsvRead(read, result) => self.finish_data_link_csv_read(&read, result),
        }
    }
}
