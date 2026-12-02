//! How the application handles `SaveMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::SaveMsg;

impl OpenCADStudio {
    pub(super) fn update_save(&mut self, msg: SaveMsg) -> Task<Message> {
        match msg {
            SaveMsg::File => self.on_save_file(),
            SaveMsg::As => {
                if self.lifecycle.read_only {
                    self.command_line.push_error(
                        crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
                    );
                    return Task::none();
                }
                let i = self.active_tab;
                self.save_dialog.save_dialog_for_unsaved = false;
                self.open_save_dialog_window(i)
            }
            SaveMsg::DialogFormatChanged(fmt) => {
                let (ext, _) = crate::io::parse_save_format(&fmt);
                let stem = std::path::Path::new(&self.save_dialog.save_dialog_filename)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "drawing".to_string());
                self.save_dialog.save_dialog_filename = format!("{stem}.{ext}");
                self.save_dialog.save_dialog_format = fmt;
                Task::none()
            }
            SaveMsg::DialogFilenameChanged(name) => {
                self.save_dialog.save_dialog_filename = name;
                Task::none()
            }
            SaveMsg::DialogConfirm => self.on_save_dialog_confirm(),
            SaveMsg::DialogCancel => self.close_save_dialog_window(),
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::DialogPathPicked(picked) => self.on_save_dialog_path_picked(picked),
            #[cfg(target_arch = "wasm32")]
            SaveMsg::DialogPathPicked(_) => Task::none(),
            SaveMsg::TimeChanged(minutes) => {
                self.prefs.savetime_min = minutes.max(0);
                self.persist_settings_if_changed();
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::Finished(outcome) => {
                let task = self.on_save_finished(outcome);
                if self.lifecycle.terminating && self.file_jobs.active_save_jobs.is_empty() {
                    return self.leave_keeping_recovery();
                }
                task
            }
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::FileInUseRetry => self.on_save_file_in_use_retry(),
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::FileInUseSaveAs => self.on_save_file_in_use_save_as(),
            #[cfg(not(target_arch = "wasm32"))]
            SaveMsg::FileInUseCancel => {
                self.close_active_modal();
                Task::none()
            }
        }
    }
}
