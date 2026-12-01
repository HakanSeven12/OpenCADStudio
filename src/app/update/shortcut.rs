//! How the application handles `ShortcutMsg`, the messages of `crate::ui::window::shortcuts`.

use super::*;
use crate::ui::window::shortcuts::ShortcutMsg;

impl OpenCADStudio {
    pub(super) fn update_shortcut(&mut self, msg: ShortcutMsg) -> Task<Message> {
        use crate::ui::window::shortcuts::ShortcutEffect;
        match self.shortcut_editor.update(msg) {
            ShortcutEffect::None => Task::none(),
            ShortcutEffect::FocusCommand(idx) => {
                // The box keeps the caret where the typed prefix ended; put
                // it after the picked name (and keep the box focused after a
                // mouse pick) so typing continues at the end.
                let id = crate::ui::window::shortcuts::command_input_id(idx);
                Task::batch([
                    iced::widget::operation::focus(id.clone()),
                    iced::widget::operation::move_cursor_to_end(id),
                ])
            }
            ShortcutEffect::Close => {
                self.close_active_modal();
                Task::none()
            }
            ShortcutEffect::Apply { close } => {
                self.finish_shortcut_editor();
                if close {
                    self.close_active_modal();
                }
                Task::none()
            }
            ShortcutEffect::FinishDraft => {
                // The check button: finish the addition (keep the row in the
                // working table) without applying it.
                self.finish_pending_add();
                Task::none()
            }
            ShortcutEffect::PickImport => Task::perform(
                async {
                    let handle = rfd::AsyncFileDialog::new()
                        .add_filter(
                            crate::t!("Shortcut lists (*.xlsx, *.csv, *.txt)").as_ref(),
                            &["xlsx", "csv", "txt"],
                        )
                        .pick_file()
                        .await?;
                    #[cfg(not(target_arch = "wasm32"))]
                    let bytes = std::fs::read(handle.path()).map_err(|e| e.to_string());
                    #[cfg(target_arch = "wasm32")]
                    let bytes: Result<Vec<u8>, String> = Ok(handle.read().await);
                    Some(bytes)
                },
                |v0| Message::Shortcut(ShortcutMsg::EditorImported(v0)),
            ),
            ShortcutEffect::Imported(result) => {
                // A picker can finish after the modal was dismissed.
                if self.dialog_open(super::super::ModalKind::Shortcuts) {
                    match result {
                        Some(Ok(bytes)) => self.import_shortcut_rows(&bytes),
                        Some(Err(e)) => self.command_line.push_error(
                            crate::tf!("Shortcuts: cannot read the file: {e}").as_ref(),
                        ),
                        None => {}
                    }
                }
                Task::none()
            }
            ShortcutEffect::ResetToDefaults => {
                self.reset_shortcuts_to_defaults();
                self.command_line.push_info(
                    crate::tf!("{} shortcut(s) applied.", self.shortcut_editor.shortcut_bindings.len()).as_ref(),
                );
                Task::none()
            }
            ShortcutEffect::Pressed(key) => {
                if key == "SPACE" && self.cycle_lasso_mode() {
                    return Task::none();
                }
                if key == "ESCAPE" && self.cancel_layer_manager_edit() {
                    return Task::none();
                }
                if self.mtext_navigation_key(&key) {
                    return Task::none();
                }
                if let Some(task) = self.mtext_editing_key(&key) {
                    return task;
                }
                if self.table_cell_line_break(&key) {
                    return Task::none();
                }
                if let Some(task) = self.layer_manager_key(&key) {
                    return task;
                }
                if let Some(task) = self.xref_manager_key(&key) {
                    return task;
                }
                if let Some(task) = self.quick_calc_shortcut(&key) {
                    return task;
                }
                self.run_shortcut(&key)
            }
        }
    }
}
