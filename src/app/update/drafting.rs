//! How the application handles `DraftingMsg`, the messages of `crate::ui::window::drafting_settings`.

use super::*;
use crate::ui::window::drafting_settings::DraftingMsg;

impl OpenCADStudio {
    pub(super) fn update_drafting(&mut self, msg: DraftingMsg) -> Task<Message> {
        match msg {
            DraftingMsg::SettingsTabChanged(tab) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.active_tab = tab;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleGrid => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.grid_on = !state.grid_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleSnap => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.snap_on = !state.snap_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsSnapXChanged(value) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.snap_x_input = value.clone();
                    if state.snap_equal {
                        state.snap_y_input = value;
                    }
                }
                Task::none()
            }
            DraftingMsg::SettingsSnapYChanged(value) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.snap_y_input = value.clone();
                    if state.snap_equal {
                        state.snap_x_input = value;
                    }
                }
                Task::none()
            }
            DraftingMsg::SettingsGridXChanged(value) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.grid_x_input = value;
                }
                Task::none()
            }
            DraftingMsg::SettingsGridYChanged(value) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.grid_y_input = value;
                }
                Task::none()
            }
            DraftingMsg::SettingsGridMajorChanged(value) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.grid_major_input = value;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleAdaptiveGrid => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.grid_adaptive = !state.grid_adaptive;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleBeyondLimits => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.grid_beyond_limits = !state.grid_beyond_limits;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleGridAxes => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.grid_axes = !state.grid_axes;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleEqualSnap => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.snap_equal = !state.snap_equal;
                    if state.snap_equal {
                        state.snap_y_input = state.snap_x_input.clone();
                    }
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleIsometric => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.isometric = !state.isometric;
                }
                Task::none()
            }
            DraftingMsg::SettingsSetIsoPlane(plane) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.isometric = true;
                    state.iso_plane = plane;
                }
                Task::none()
            }
            DraftingMsg::SettingsResetRotation => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.snap_angle_deg = 0.0;
                }
                Task::none()
            }
            DraftingMsg::SettingsTogglePolar => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.polar_on = !state.polar_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleOrtho => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.ortho_on = !state.ortho_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsOsnapApertureChanged(value) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.osnap_aperture_input = value;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleOsnap => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.osnap_on = !state.osnap_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleOtrack => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.otrack_on = !state.otrack_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleSnapMode(snap_type) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    if !state.snap_modes.remove(&snap_type) {
                        state.snap_modes.insert(snap_type);
                    }
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleSnapMode3d(snap_type) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    if !state.snap3d_modes.remove(&snap_type) {
                        state.snap3d_modes.insert(snap_type);
                    }
                }
                Task::none()
            }
            DraftingMsg::SettingsSnapSelectAll => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    for &(snap_type, _, _) in crate::snap::ALL_SNAP_MODES {
                        state.snap_modes.insert(snap_type);
                    }
                }
                Task::none()
            }
            DraftingMsg::SettingsSnapClearAll => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.snap_modes.clear();
                }
                Task::none()
            }
            DraftingMsg::SettingsToggle3dOsnap => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.osnap3d_on = !state.osnap3d_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsDynPrefs(prefs) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.dyn_prefs = prefs;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleDynInput => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.dyn_input_on = !state.dyn_input_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleQuickProps => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.quick_props_on = !state.quick_props_on;
                }
                Task::none()
            }
            DraftingMsg::SettingsQuickPropsFloat(float) => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.quick_props_float = float;
                }
                Task::none()
            }
            DraftingMsg::SettingsToggleSelCycling => {
                if let Some(state) = &mut self.drafting_settings.drafting_settings_state {
                    state.selection_cycling_on = !state.selection_cycling_on;
                }
                Task::none()
            }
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
                self.snap_ui.snap_angle_deg = 0.0;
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
        }
    }
}
