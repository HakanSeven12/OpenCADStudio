//! How the application handles `StyleImportMsg`, the messages of `crate::ui::style::style_manager`.

use super::*;
use crate::ui::style::style_manager::StyleImportMsg;

impl OpenCADStudio {
    pub(super) fn update_style_imports(&mut self, msg: StyleImportMsg) -> Task<Message> {
        match msg {
            StyleImportMsg::Pick(kind) => self.style_import_pick(kind),
            StyleImportMsg::File(kind, path) => self.style_import_file(kind, path),
            StyleImportMsg::Loaded(kind, result) => self.style_import_loaded(kind, result),
            StyleImportMsg::Toggle(name) => {
                self.style_import_toggle(&name);
                Task::none()
            }
            StyleImportMsg::Apply => {
                self.style_import_apply();
                Task::none()
            }
            StyleImportMsg::Confirm(overwrite) => {
                self.style_import_confirm(overwrite);
                Task::none()
            }
            StyleImportMsg::Cancel => {
                self.style_import_cancel();
                Task::none()
            }
        }
    }
}
