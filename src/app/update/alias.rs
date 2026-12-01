//! How the application handles `AliasMsg`, the messages of `crate::ui::window::alias_editor`.

use super::*;
use crate::ui::window::alias_editor::AliasMsg;

impl OpenCADStudio {
    pub(super) fn update_alias(&mut self, msg: AliasMsg) -> Task<Message> {
        match msg {
            AliasMsg::EditorOpen => {
                // Seed the working buffer from the current table, sorted by alias
                // so the list is stable and diffable.
                let mut rows: Vec<(String, String)> = self
                    .command_aliases
                    .iter()
                    .map(|(a, c)| (a.clone(), c.clone()))
                    .collect();
                rows.sort_by(|a, b| a.0.cmp(&b.0));
                self.alias_editor.alias_editor_rows = rows;
                self.alias_editor.alias_import_report.clear();
                self.alias_editor.alias_pending_add = false;
                self.alias_editor.alias_reset_confirm = false;
                self.alias_editor.alias_close_confirm = false;
                self.active_modal = Some(super::super::ModalKind::Aliases);
                Task::none()
            }
            AliasMsg::EditorInput { idx, field, value } => {
                use crate::ui::window::alias_editor::AliasField;
                // Aliases and commands are stored uppercase; uppercasing as the
                // user types keeps display and the committed table consistent.
                let value = value.to_uppercase();
                if let Some(rowdata) = self.alias_editor.alias_editor_rows.get_mut(idx) {
                    match field {
                        AliasField::Alias => rowdata.0 = value,
                        AliasField::Command => rowdata.1 = value,
                    }
                }
                // Typing never finishes the addition — only the draft row's
                // check button does, so no half-visible "ghost" row appears.
                Task::none()
            }
            AliasMsg::EditorImport => Task::perform(
                async {
                    let handle = rfd::AsyncFileDialog::new()
                        .add_filter(crate::t!("Command aliases (*.pgp)").as_ref(), &["pgp"])
                        .add_filter("Excel (*.xlsx)", &["xlsx"])
                        .pick_file()
                        .await?;
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        Some(std::fs::read(handle.path()).map_err(|e| e.to_string()))
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        Some(Ok(handle.read().await))
                    }
                },
                |v0| Message::Alias(AliasMsg::EditorImported(v0)),
            ),
            AliasMsg::EditorImported(result) => {
                // A picker can finish after the modal was dismissed.
                if self.active_modal == Some(super::super::ModalKind::Aliases) {
                    match result {
                        Some(Ok(bytes)) => self.import_alias_pgp(&bytes),
                        Some(Err(error)) => self.command_line.push_error(&format!("PGP: {error}")),
                        None => {}
                    }
                }
                Task::none()
            }
            AliasMsg::EditorAdd => {
                if self.alias_editor.alias_pending_add {
                    // One draft at a time: keep the existing top draft.
                } else {
                    // The draft row goes to the top of the list so it is
                    // visible without scrolling.
                    self.alias_editor.alias_editor_rows
                        .insert(0, (String::new(), String::new()));
                    self.alias_editor.alias_pending_add = true;
                }
                Task::none()
            }
            AliasMsg::EditorDraftAccept => {
                // The check button: finish the addition (keep the row in the
                // working table) without applying it. Only complete drafts
                // can be accepted — the button is disabled otherwise.
                self.finish_pending_alias_add();
                Task::none()
            }
            AliasMsg::EditorDraftCancel => {
                // Esc backs out and abandons an unfinished draft.
                if self.alias_editor.alias_pending_add && !self.alias_editor.alias_editor_rows.is_empty() {
                    self.alias_editor.alias_editor_rows.remove(0);
                    self.alias_editor.alias_pending_add = false;
                }
                Task::none()
            }
            AliasMsg::EditorRemove(idx) => {
                if idx < self.alias_editor.alias_editor_rows.len() {
                    self.alias_editor.alias_editor_rows.remove(idx);
                }
                if idx == 0 {
                    // Removing the draft row is the ✕ cancel path.
                    self.alias_editor.alias_pending_add = false;
                }
                Task::none()
            }
            AliasMsg::EditorApply => {
                self.finish_alias_editor();
                Task::none()
            }
            AliasMsg::EditorApplyExit => {
                self.finish_alias_editor();
                self.close_active_modal();
                Task::none()
            }
            AliasMsg::EditorResetAsk => {
                self.alias_editor.alias_reset_confirm = true;
                Task::none()
            }
            AliasMsg::EditorResetDeny => {
                self.alias_editor.alias_reset_confirm = false;
                Task::none()
            }
            AliasMsg::EditorResetConfirm => {
                self.reset_aliases_to_defaults();
                self.command_line.push_info(
                    crate::tf!("{} alias(es) applied.", self.command_aliases.len()).as_ref(),
                );
                Task::none()
            }
            AliasMsg::EditorCloseDiscard => {
                self.alias_editor.alias_close_confirm = false;
                self.close_active_modal();
                Task::none()
            }
            AliasMsg::EditorCloseKeep => {
                self.alias_editor.alias_close_confirm = false;
                Task::none()
            }
        }
    }
}
