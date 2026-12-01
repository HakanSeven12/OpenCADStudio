//! How the application handles `DraftingMsg`, the messages of `crate::ui::window::drafting_settings`.

use super::*;
use crate::ui::window::drafting_settings::DraftingMsg;

impl OpenCADStudio {
    pub(super) fn update_drafting(&mut self, msg: DraftingMsg) -> Task<Message> {
        use crate::ui::window::drafting_settings::DraftingSettingsState;
        let Some(msg) =
            DraftingSettingsState::edit(self.drafting_settings.drafting_settings_state.as_mut(), msg)
        else {
            return Task::none();
        };
        match msg {
            DraftingMsg::SettingsApply => {
                if self.apply_drafting_settings() {
                    self.drafting_settings.drafting_settings_saved = self.drafting_settings.drafting_settings_state.clone();
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            DraftingMsg::SettingsOk => {
                if self.apply_drafting_settings() {
                    self.drafting_settings.drafting_settings_saved = self.drafting_settings.drafting_settings_state.clone();
                    self.drafting_settings.drafting_settings_close_confirm = false;
                    self.persist_settings_if_changed();
                    self.close_active_modal();
                }
                Task::none()
            }
            DraftingMsg::SettingsClose => {
                if !self.drafting_settings.drafting_settings_close_confirm && self.drafting_settings_dirty() {
                    self.drafting_settings.drafting_settings_close_confirm = true;
                    return Task::none();
                }
                self.drafting_settings.drafting_settings_close_confirm = false;
                self.close_active_modal();
                Task::none()
            }
            DraftingMsg::SettingsCloseDiscard => {
                self.drafting_settings.drafting_settings_close_confirm = false;
                self.close_active_modal();
                Task::none()
            }
            DraftingMsg::SettingsCloseKeep => {
                self.drafting_settings.drafting_settings_close_confirm = false;
                Task::none()
            }
            DraftingMsg::ResetDraftingRotation => {
                self.prefs.snap_angle_deg = 0.0;
                let i = self.active_tab;
                if self.tabs[i].active_ucs.is_some() {
                    self.tabs[i].active_ucs = None;
                    self.commit_active_ucs_change(i, "UCS");
                    self.tabs[i].scene.epochs.camera_generation += 1;
                }
                self.command_line
                    .push_output(crate::t!("Drafting rotation reset to World at 0°.").as_ref());
                self.persist_settings_if_changed();
                Task::none()
            }
            DraftingMsg::OpenDraftingSettings(tab) => {
                let task = if self.focus_dialog(super::super::ModalKind::DraftingSettings) {
                    Task::none()
                } else {
                    self.update(Message::StatusBar(StatusBarMsg::ToggleSnapPopup))
                };
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.active_tab = tab;
                }
                task
            }
            // The form edits went to the dialog's state above.
            _ => Task::none(),
        }
    }
}
