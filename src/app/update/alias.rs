//! How the application handles `AliasMsg`, the messages of `crate::ui::window::alias_editor`.

use super::*;
use crate::ui::window::alias_editor::AliasMsg;

impl OpenCADStudio {
    pub(super) fn update_alias(&mut self, msg: AliasMsg) -> Task<Message> {
        use crate::ui::window::alias_editor::AliasEffect;
        match self.alias_editor.update(msg) {
            AliasEffect::None => Task::none(),
            AliasEffect::Open => {
                // Seed the working buffer from the current table, sorted by alias
                // so the list is stable and diffable.
                let mut rows: Vec<(String, String)> = self
                    .command_aliases
                    .iter()
                    .map(|(a, c)| (a.clone(), c.clone()))
                    .collect();
                rows.sort_by(|a, b| a.0.cmp(&b.0));
                self.alias_editor = crate::ui::window::alias_editor::AliasEditor {
                    alias_editor_rows: rows,
                    ..Default::default()
                };
                self.active_modal = Some(super::super::ModalKind::Aliases);
                Task::none()
            }
            AliasEffect::PickImport => Task::perform(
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
            AliasEffect::Imported(result) => {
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
            AliasEffect::FinishDraft => {
                // The check button: finish the addition (keep the row in the
                // working table) without applying it.
                self.finish_pending_alias_add();
                Task::none()
            }
            AliasEffect::Apply { close } => {
                self.finish_alias_editor();
                if close {
                    self.close_active_modal();
                }
                Task::none()
            }
            AliasEffect::ResetToDefaults => {
                self.reset_aliases_to_defaults();
                self.command_line.push_info(
                    crate::tf!("{} alias(es) applied.", self.command_aliases.len()).as_ref(),
                );
                Task::none()
            }
            AliasEffect::Close => {
                self.close_active_modal();
                Task::none()
            }
        }
    }
}
