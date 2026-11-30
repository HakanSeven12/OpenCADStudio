//! How the application handles `OptionsMsg`, the messages of `crate::ui::window::options`.

use super::*;
use crate::ui::window::options::OptionsMsg;

impl OpenCADStudio {
    pub(super) fn update_options(&mut self, msg: OptionsMsg) -> Task<Message> {
        match msg {
            OptionsMsg::Open => {
                self.options_open();
                Task::none()
            }
            OptionsMsg::Apply => {
                self.options_apply();
                Task::none()
            }
            OptionsMsg::RestoreDefaults => {
                self.options_restore_defaults();
                Task::none()
            }
            OptionsMsg::Ok => {
                self.options_apply();
                self.options_forget();
                self.close_active_modal();
                Task::none()
            }
            OptionsMsg::Close => {
                if !self.options_close_confirm && self.options_dirty() {
                    self.options_close_confirm = true;
                    return Task::none();
                }
                self.options_discard();
                self.close_active_modal();
                Task::none()
            }
            OptionsMsg::CloseDiscard => {
                self.options_discard();
                self.close_active_modal();
                Task::none()
            }
            OptionsMsg::CloseKeep => {
                self.options_close_confirm = false;
                Task::none()
            }
            OptionsMsg::TabChanged(tab) => {
                self.options_tab = tab;
                Task::none()
            }
            OptionsMsg::ThemeChanged(name) => {
                if self.ui_theme.name == "Custom" && name != "Custom" {
                    self.saved_custom_palette = Some(self.ui_theme.palette);
                }
                self.ui_theme.name = name;
                if let Some(theme) = crate::app::config::builtin_theme(&self.ui_theme.name) {
                    self.ui_theme.palette =
                        crate::app::config::UiThemePalette::from_iced(theme.seed());
                    self.theme_color_inputs = self.ui_theme.palette.hex_values();
                    self.active_theme = theme;
                } else {
                    self.ui_theme.name = "Custom".to_string();
                    if let Some(saved) = self.saved_custom_palette {
                        self.ui_theme.palette = saved;
                        self.theme_color_inputs = saved.hex_values();
                    }
                    self.active_theme = self.ui_theme.to_iced();
                }
                self.sync_model_space_theme(true);
                self.persist_settings_if_changed();
                Task::none()
            }
            OptionsMsg::ThemeColorChanged(index, value) => {
                if index >= self.theme_color_inputs.len() {
                    return Task::none();
                }
                self.theme_color_inputs[index] = value.clone();
                if self.ui_theme.palette.set_hex(index, &value) {
                    self.ui_theme.name = "Custom".to_string();
                    self.active_theme = self.ui_theme.to_iced();
                    self.sync_model_space_theme(true);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
        }
    }
}
