//! How the application handles `ShortcutsPanelMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::ShortcutsPanelMsg;

impl OpenCADStudio {
    pub(super) fn update_shortcuts_panel(&mut self, msg: ShortcutsPanelMsg) -> Task<Message> {
        match msg {
            ShortcutsPanelMsg::ShortcutsFileRead(path, rows) => {
                self.finish_shortcuts_import(&path, rows);
                Task::none()
            }
            // ── Keyboard Shortcuts Panel ──────────────────────────────────────
            ShortcutsPanelMsg::Open => {
                let mut rows: Vec<(String, String)> = self
                    .shortcut_editor.shortcut_bindings
                    .iter()
                    .map(|(key, command)| (key.clone(), command.clone()))
                    .collect();
                rows.sort_by(|a, b| a.0.cmp(&b.0));
                self.shortcut_editor.shortcut_editor_rows = rows;
                self.shortcut_editor.shortcut_filter.clear();
                self.shortcut_editor.shortcut_capture_row = None;
                self.shortcut_editor.shortcut_pending_add = false;
                self.shortcut_editor.shortcut_suggest = None;
                self.shortcut_editor.shortcut_reset_confirm = false;
                self.shortcut_editor.shortcut_close_confirm = false;
                self.active_modal = Some(super::super::ModalKind::Shortcuts);
                Task::none()
            }
            ShortcutsPanelMsg::Close => {
                if !self.shortcut_editor.shortcut_close_confirm && self.shortcut_editor_dirty() {
                    self.shortcut_editor.shortcut_close_confirm = true;
                    return Task::none();
                }
                self.shortcut_editor.shortcut_close_confirm = false;
                self.close_active_modal();
                Task::none()
            }
            ShortcutsPanelMsg::KeyListExport(aliases) => {
                let (header, rows, name) = if aliases {
                    (
                        [crate::t!("Alias"), crate::t!("Command")],
                        &self.alias_editor.alias_editor_rows,
                        "aliases",
                    )
                } else {
                    (
                        [crate::t!("Key"), crate::t!("Command")],
                        &self.shortcut_editor.shortcut_editor_rows,
                        "shortcuts",
                    )
                };
                let table: Vec<Vec<String>> =
                    std::iter::once(header.map(|h| h.into_owned()).to_vec())
                        .chain(rows.iter().map(|(a, b)| vec![a.clone(), b.clone()]))
                        .collect();
                #[cfg(target_arch = "wasm32")]
                {
                    // The web build downloads it as a workbook.
                    let path = std::path::PathBuf::from(format!("{name}.xlsx"));
                    return Task::done(Message::ShortcutsPanel(ShortcutsPanelMsg::KeyListExportTo(Some(path), table)));
                }
                #[cfg(not(target_arch = "wasm32"))]
                Task::perform(
                    async move {
                        let path = crate::sys::file_dialog()
                            .set_file_name(format!("{name}.xlsx"))
                            .add_filter("Excel (*.xlsx)", &["xlsx"])
                            .add_filter("CSV (*.csv)", &["csv"])
                            .add_filter("Text (*.txt)", &["txt"])
                            .save_file()
                            .await
                            .map(|handle| crate::sys::handle_path(&handle));
                        (path, table)
                    },
                    |(path, table)| Message::ShortcutsPanel(ShortcutsPanelMsg::KeyListExportTo(path, table)),
                )
            }
            ShortcutsPanelMsg::KeyListExportTo(path, table) => {
                if let Some(path) = path {
                    match crate::app::annotation_data::write_extraction_file(&path, &table) {
                        Ok(()) => self
                            .command_line
                            .push_info(crate::tf!("Exported: {}", path.display()).as_ref()),
                        Err(error) => self.command_line.push_error(&error),
                    }
                }
                Task::none()
            }
        }
    }
}
