//! How the application handles `SnapMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::SnapMsg;

impl OpenCADStudio {
    pub(super) fn update_snap(&mut self, msg: SnapMsg) -> Task<Message> {
        match msg {
            SnapMsg::OverridePick(t) => {
                self.apply_snap_override(crate::snap::SnapOverrideKind::Mode(t));
                Task::none()
            }
            SnapMsg::OverrideNone => {
                self.apply_snap_override(crate::snap::SnapOverrideKind::None);
                Task::none()
            }
            SnapMsg::OverrideMtp | SnapMsg::OverrideFrom => {
                let from = matches!(msg, SnapMsg::OverrideFrom);
                self.snap_ui.snap_override_popup = None;
                self.tabs[self.active_tab]
                    .scene
                    .selection
                    .borrow_mut()
                    .menu
                    .close();
                // Same guard as typed MTP/M2P: point step, not entity pick.
                let i = self.active_tab;
                let allowed = self.tabs[i].active_cmd.as_ref().is_some_and(|c| {
                    (!c.input_kind().wants_text() || c.point_step_accepts_keywords())
                        && !c.needs_entity_pick()
                }) || (!from && self.grip_point_prompt(i));
                if allowed {
                    if from {
                        self.start_from_modifier(i);
                    } else {
                        self.start_mtp_modifier(i);
                    }
                } else {
                    self.command_line.push_info(
                        crate::t!(if from {
                            "FROM needs an active point prompt."
                        } else {
                            "MTP needs an active point prompt."
                        })
                        .as_ref(),
                    );
                }
                Task::none()
            }
            SnapMsg::OverrideClose => {
                self.snap_ui.snap_override_popup = None;
                Task::none()
            }
            SnapMsg::DwellTick => self.on_snap_dwell_tick(),
            SnapMsg::SelectAll => {
                self.snapper.enable_all();
                Task::none()
            }
            SnapMsg::ClearAll => {
                self.snapper.disable_all();
                Task::none()
            }
            SnapMsg::MarkerColorChanged(value) => {
                self.snap_ui.snap_marker_color_input = value.clone();
                if value.trim().is_empty() {
                    self.prefs.snap_marker_color = None;
                    self.persist_settings_if_changed();
                } else if let Some(rgb) = crate::app::config::parse_hex(&value) {
                    self.prefs.snap_marker_color = Some(rgb);
                    self.persist_settings_if_changed();
                }
                Task::none()
            }
            SnapMsg::MarkerSizeChanged(size) => {
                self.theme.model_space.snap_marker_size = size.clamp(1, 20);
                self.persist_settings_if_changed();
                Task::none()
            }
            // Typed into freely; only committed when it parses, so clearing
            // the field to retype does not snap the crosshair back to zero.
            SnapMsg::AngleInputChanged(value) => {
                self.snap_ui.snap_angle_input = value;
                if let Ok(angle) = self.snap_ui.snap_angle_input.trim().parse::<f32>() {
                    if angle.is_finite() {
                        self.prefs.snap_angle_deg = angle.rem_euclid(360.0);
                        self.persist_settings_if_changed();
                    }
                }
                Task::none()
            }
        }
    }
}
