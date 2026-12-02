//! How the application handles `AutoConstrainMsg`, the messages of `crate::ui::window::auto_constrain_settings`.

use super::*;
use crate::ui::window::auto_constrain_settings::AutoConstrainMsg;

impl OpenCADStudio {
    pub(super) fn update_auto_constrain(&mut self, msg: AutoConstrainMsg) -> Task<Message> {
        match msg {
            AutoConstrainMsg::SelectRow(index) => {
                if index < self.prefs.auto_constrain.priority.len() {
                    self.auto_constrain.auto_constrain_selected_row = index;
                }
                Task::none()
            }
            AutoConstrainMsg::ToggleKind(kind) => {
                if let Some(index) = self
                    .prefs.auto_constrain
                    .enabled
                    .iter()
                    .position(|candidate| *candidate == kind)
                {
                    self.prefs.auto_constrain.enabled.remove(index);
                } else {
                    self.prefs.auto_constrain.enabled.push(kind);
                }
                Task::none()
            }
            AutoConstrainMsg::MoveUp => {
                let index = self.auto_constrain.auto_constrain_selected_row;
                if index > 0 && index < self.prefs.auto_constrain.priority.len() {
                    self.prefs.auto_constrain.priority.swap(index, index - 1);
                    self.auto_constrain.auto_constrain_selected_row -= 1;
                }
                Task::none()
            }
            AutoConstrainMsg::MoveDown => {
                let index = self.auto_constrain.auto_constrain_selected_row;
                if index + 1 < self.prefs.auto_constrain.priority.len() {
                    self.prefs.auto_constrain.priority.swap(index, index + 1);
                    self.auto_constrain.auto_constrain_selected_row += 1;
                }
                Task::none()
            }
            AutoConstrainMsg::SelectAll => {
                self.prefs.auto_constrain.enabled =
                    super::super::settings::AutoConstraintKind::ALL.to_vec();
                Task::none()
            }
            AutoConstrainMsg::ClearAll => {
                self.prefs.auto_constrain.enabled.clear();
                Task::none()
            }
            AutoConstrainMsg::Reset => {
                self.prefs.auto_constrain = super::super::settings::AutoConstrainSettings::default();
                self.auto_constrain.auto_constrain_selected_row = 0;
                self.auto_constrain.auto_constrain_distance_input =
                    format!("{}", self.prefs.auto_constrain.distance_tolerance);
                self.auto_constrain.auto_constrain_angle_input =
                    format!("{}", self.prefs.auto_constrain.angle_tolerance_deg);
                Task::none()
            }
            AutoConstrainMsg::ToggleTangentPoint => {
                self.prefs.auto_constrain.tangent_must_share_point =
                    !self.prefs.auto_constrain.tangent_must_share_point;
                Task::none()
            }
            AutoConstrainMsg::TogglePerpendicularIntersection => {
                self.prefs.auto_constrain.perpendicular_must_intersect =
                    !self.prefs.auto_constrain.perpendicular_must_intersect;
                Task::none()
            }
            AutoConstrainMsg::DistanceChanged(value) => {
                self.auto_constrain.auto_constrain_distance_input = value;
                Task::none()
            }
            AutoConstrainMsg::AngleChanged(value) => {
                self.auto_constrain.auto_constrain_angle_input = value;
                Task::none()
            }
            action @ (AutoConstrainMsg::Apply | AutoConstrainMsg::Ok) => {
                let distance = self.auto_constrain.auto_constrain_distance_input.trim().parse::<f64>();
                let angle = self.auto_constrain.auto_constrain_angle_input.trim().parse::<f64>();
                match (distance, angle) {
                    (Ok(distance), Ok(angle))
                        if distance.is_finite()
                            && distance >= 0.0
                            && angle.is_finite()
                            && angle >= 0.0 =>
                    {
                        self.prefs.auto_constrain.distance_tolerance = distance;
                        self.prefs.auto_constrain.angle_tolerance_deg = angle;
                        self.prefs.auto_constrain.sanitize();
                        self.auto_constrain.auto_constrain_saved = Some(self.prefs.auto_constrain.clone());
                        self.persist_settings_if_changed();
                        if matches!(action, AutoConstrainMsg::Ok) {
                            self.close_active_modal();
                        }
                    }
                    _ => self.command_line.push_error(
                        crate::t!("Distance and angle tolerances must be non-negative numbers.")
                            .as_ref(),
                    ),
                }
                Task::none()
            }
            AutoConstrainMsg::Cancel => {
                if let Some(saved) = self.auto_constrain.auto_constrain_saved.take() {
                    self.prefs.auto_constrain = saved;
                }
                self.close_active_modal();
                Task::none()
            }
        }
    }
}
