//! How the application handles `ShortcutMsg`, the messages of `crate::ui::window::shortcuts`.

use super::*;
use crate::ui::window::shortcuts::ShortcutMsg;

impl OpenCADStudio {
    pub(super) fn update_shortcut(&mut self, msg: ShortcutMsg) -> Task<Message> {
        match msg {
            ShortcutMsg::EditorFilter(value) => {
                self.shortcut_editor.shortcut_filter = value;
                Task::none()
            }
            ShortcutMsg::EditorCloseDiscard => {
                self.shortcut_editor.shortcut_close_confirm = false;
                self.close_active_modal();
                Task::none()
            }
            ShortcutMsg::EditorCloseKeep => {
                self.shortcut_editor.shortcut_close_confirm = false;
                Task::none()
            }
            ShortcutMsg::EditorInput { idx, field, value } => {
                use crate::ui::window::shortcuts::ShortcutField;
                if let Some(row) = self.shortcut_editor.shortcut_editor_rows.get_mut(idx) {
                    match field {
                        ShortcutField::Key => row.0 = value.to_uppercase(),
                        ShortcutField::Command => {
                            row.1 = value.to_uppercase();
                            // Typing opens this row's suggestion list.
                            self.shortcut_editor.shortcut_suggest = Some((idx, row.1.clone()));
                        }
                    }
                }
                // Typing never finishes the addition — only the draft row's
                // check button does, so no half-visible "ghost" row appears.
                Task::none()
            }
            ShortcutMsg::EditorSuggestionPick { idx, command } => {
                if let Some(row) = self.shortcut_editor.shortcut_editor_rows.get_mut(idx) {
                    row.1 = command;
                }
                self.shortcut_editor.shortcut_suggest = None;
                // The box keeps the caret where the typed prefix ended; put
                // it after the picked name (and keep the box focused after a
                // mouse pick) so typing continues at the end.
                let id = crate::ui::window::shortcuts::command_input_id(idx);
                Task::batch([
                    iced::widget::operation::focus(id.clone()),
                    iced::widget::operation::move_cursor_to_end(id),
                ])
            }
            ShortcutMsg::EditorSuggestionDismiss => {
                self.shortcut_editor.shortcut_suggest = None;
                Task::none()
            }
            ShortcutMsg::EditorAdd => {
                self.shortcut_editor.shortcut_suggest = None;
                if self.shortcut_editor.shortcut_pending_add {
                    // One draft at a time: re-arm its Key cell instead.
                    self.shortcut_editor.shortcut_capture_row = Some(0);
                } else {
                    // The draft row goes to the top of the list so it is
                    // visible without scrolling, with its Key cell armed.
                    self.shortcut_editor.shortcut_editor_rows
                        .insert(0, (String::new(), String::new()));
                    self.shortcut_editor.shortcut_pending_add = true;
                    self.shortcut_editor.shortcut_capture_row = Some(0);
                }
                Task::none()
            }
            ShortcutMsg::CaptureStart(idx) => {
                // Clicking the armed cell again cancels capture.
                self.shortcut_editor.shortcut_capture_row = match self.shortcut_editor.shortcut_capture_row {
                    Some(armed) if armed == idx => None,
                    _ => Some(idx),
                };
                Task::none()
            }
            ShortcutMsg::CaptureKey(raw) => {
                if let Some(idx) = self.shortcut_editor.shortcut_capture_row.take() {
                    let key = crate::app::shortcuts::normalize_key(&raw);
                    if !key.is_empty() && self.shortcut_editor.shortcut_editor_rows.get_mut(idx).is_some() {
                        self.shortcut_editor.shortcut_editor_rows[idx].0 = key;
                    }
                }
                Task::none()
            }
            ShortcutMsg::CaptureClear => {
                self.shortcut_editor.shortcut_capture_row = None;
                Task::none()
            }
            ShortcutMsg::CaptureCancel => {
                // Esc backs out of capture and abandons an unfinished draft.
                self.shortcut_editor.shortcut_capture_row = None;
                self.shortcut_editor.shortcut_suggest = None;
                if self.shortcut_editor.shortcut_pending_add {
                    self.shortcut_editor.shortcut_editor_rows.remove(0);
                    self.shortcut_editor.shortcut_pending_add = false;
                }
                Task::none()
            }
            ShortcutMsg::EditorRemove(idx) => {
                self.shortcut_editor.shortcut_suggest = None;
                if idx < self.shortcut_editor.shortcut_editor_rows.len() {
                    self.shortcut_editor.shortcut_editor_rows.remove(idx);
                }
                if idx == 0 {
                    // Removing the draft row is the ✕ cancel path.
                    self.shortcut_editor.shortcut_pending_add = false;
                }
                // Armed indices shift when a row above them disappears.
                self.shortcut_editor.shortcut_capture_row = match self.shortcut_editor.shortcut_capture_row {
                    Some(armed) if armed == idx => None,
                    Some(armed) if armed > idx => Some(armed - 1),
                    other => other,
                };
                Task::none()
            }
            ShortcutMsg::EditorApply => {
                self.finish_shortcut_editor();
                Task::none()
            }
            ShortcutMsg::EditorApplyExit => {
                self.finish_shortcut_editor();
                self.close_active_modal();
                Task::none()
            }
            ShortcutMsg::EditorDraftAccept => {
                // The check button: finish the addition (keep the row in the
                // working table) without applying it. Only complete drafts
                // can be accepted — the button is disabled otherwise.
                self.finish_pending_add();
                Task::none()
            }
            ShortcutMsg::EditorImport => Task::perform(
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
            ShortcutMsg::EditorImported(result) => {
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
            ShortcutMsg::EditorResetAsk => {
                self.shortcut_editor.shortcut_reset_confirm = true;
                Task::none()
            }
            ShortcutMsg::EditorResetDeny => {
                self.shortcut_editor.shortcut_reset_confirm = false;
                Task::none()
            }
            ShortcutMsg::EditorResetConfirm => {
                self.reset_shortcuts_to_defaults();
                self.command_line.push_info(
                    crate::tf!("{} shortcut(s) applied.", self.shortcut_editor.shortcut_bindings.len()).as_ref(),
                );
                Task::none()
            }
            ShortcutMsg::Pressed(key) => {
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
