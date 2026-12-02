//! How the application handles `BlockEditorSettingsMsg`, the messages of `crate::ui::window::block_editor_settings`.

use super::*;
use crate::ui::window::block_editor_settings::BlockEditorSettingsMsg;

impl OpenCADStudio {
    pub(super) fn update_block_editor_settings(&mut self, msg: BlockEditorSettingsMsg) -> Task<Message> {
        match msg {
            BlockEditorSettingsMsg::Input(index, value) => {
                if let Some(state) = &mut self.block_dialogs.block_editor_settings {
                    if let Some(field) = state.values.get_mut(index) {
                        *field = value;
                    }
                    state.error = None;
                }
                Task::none()
            }
            BlockEditorSettingsMsg::BlockConstraintColorInput(index, value) => {
                if let Some(state) = &mut self.block_dialogs.block_editor_settings {
                    if let Some(color) = state.constraint_colors.get_mut(index) {
                        *color = value;
                    }
                    state.error = None;
                }
                Task::none()
            }
            BlockEditorSettingsMsg::ToggleBlockConstraintStatus => self.dispatch_command("BCONSTATUSMODE TOGGLE"),
            BlockEditorSettingsMsg::Reset => {
                if self.block_dialogs.block_editor_settings.is_some() {
                    self.block_dialogs.block_editor_settings =
                        Some(crate::ui::window::block_editor_settings::State::new(
                            &super::super::settings::BlockEditorPreferences::default(),
                        ));
                }
                Task::none()
            }
            BlockEditorSettingsMsg::Apply => {
                if self.active_modal == Some(super::super::ModalKind::BlockEditorSettings) {
                    if let Some(state) = &mut self.block_dialogs.block_editor_settings {
                        let mut staged = self.prefs.block_editor.clone();
                        for ((name, _), value) in super::super::settings::BLOCK_DISPLAY_VARIABLES
                            .iter()
                            .zip(&state.values)
                        {
                            if let Err(error) = staged.set_display_variable(name, value) {
                                state.error = Some(format!("{name}: {}", crate::t!(error)));
                                return Task::none();
                            }
                        }
                        for (index, value) in state.constraint_colors.iter().enumerate() {
                            let normalized = crate::ui::overlay::authoring::normalize_color(value);
                            let Some(color) =
                                normalized.filter(|value| value != "BYLAYER" && value != "BYBLOCK")
                            else {
                                state.error = Some(crate::t!("Constraint colors require an index from 1 to 255 or RGB:r,g,b.").into_owned());
                                return Task::none();
                            };
                            staged.constraint_colors[index] = color;
                        }
                        self.prefs.block_editor = staged;
                        self.sync_block_constraint_colors();
                        self.refresh_properties();
                        self.persist_settings_if_changed();
                        self.block_dialogs.block_editor_settings = None;
                        self.close_active_modal();
                    }
                }
                Task::none()
            }
        }
    }
}
