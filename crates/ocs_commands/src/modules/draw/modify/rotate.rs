// Rotate tool — ribbon definition + interactive command.
//
// Command:  ROTATE (RO)
//   Requires at least one entity selected before starting.
//   Step 1: pick rotation center
//   Step 2: specify a relative rotation angle, or choose Reference
//
//   Reference rotation: the reference angle may be typed or measured between
//   two points. The new absolute angle is then typed or picked from the center;
//   the applied rotation is new-angle - reference-angle.

use crate::t;
use document::Handle;
use glam::DVec3;
use ocs_geom::geom2d::{self, Curve as KernelCurve};

use crate::command::{CadCommand, CmdResult, DynField, EntityTransform, WorkingPlane};
use crate::modules::draw::defaults;
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

const TAU: f64 = std::f64::consts::TAU;

// ── Ribbon definition ──────────────────────────────────────────────────────

// ── Command implementation ─────────────────────────────────────────────────

enum Step {
    Center,
    /// 3DROTATE: the axis through the base point.
    Axis {
        center: DVec3,
    },
    Angle {
        center: DVec3,
    },
    RefFirst {
        center: DVec3,
    },
    RefSecond {
        center: DVec3,
        first: DVec3,
    },
    RefNew {
        center: DVec3,
        ref_angle: f64,
    },
    /// The Points option: the new angle runs from one picked point to another.
    NewFirst {
        center: DVec3,
        ref_angle: f64,
    },
    NewSecond {
        center: DVec3,
        ref_angle: f64,
        first: DVec3,
    },
}

pub struct RotateCommand {
    handles: Vec<Handle>,
    wire_models: Vec<WireModel>,
    step: Step,
    default_angle: f64, // degrees
    plane: WorkingPlane,
    /// 3DROTATE: ask for the axis, then measure the angle in the plane square
    /// to it.
    spatial: bool,
    /// The plane is the one square to the chosen axis, not the UCS.
    axis_chosen: bool,
    /// The Copy option: rotate a duplicate and leave the source in place.
    copy: bool,
}

impl RotateCommand {
    pub fn new(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        Self {
            handles,
            wire_models,
            step: Step::Center,
            default_angle: defaults::get_rotate_angle(),
            plane: WorkingPlane::default(),
            spatial: false,
            axis_chosen: false,
            copy: false,
        }
    }

    /// 3DROTATE: any objects, about any axis through a base point.
    pub fn new_3d(handles: Vec<Handle>, wire_models: Vec<WireModel>) -> Self {
        Self {
            spatial: true,
            ..Self::new(handles, wire_models)
        }
    }

    /// Turn about `axis` through `center`: the angle is then read in the plane
    /// square to it, so every later step works as in a plain rotation.
    fn choose_axis(&mut self, center: DVec3, axis: DVec3) -> CmdResult {
        let Some(axis) = axis.try_normalize() else {
            return CmdResult::NeedPoint;
        };
        // The UCS X laid into that plane, or Y when X runs along the axis.
        let reference = [self.plane.x, self.plane.y]
            .into_iter()
            .map(|direction| direction - axis * direction.dot(axis))
            .find(|direction| direction.length() > 1e-6)
            .unwrap_or(DVec3::X);
        let x = reference.normalize();
        self.plane = WorkingPlane::new(center, x, axis.cross(x));
        self.axis_chosen = true;
        self.step = Step::Angle { center };
        CmdResult::NeedPoint
    }

    fn commit(&self, center: DVec3, angle_rad: f64) -> CmdResult {
        defaults::set_rotate_angle(angle_rad.to_degrees());
        let transform = EntityTransform::Rotate {
            center,
            axis: self.plane.z,
            angle_rad,
        };
        if self.copy {
            CmdResult::Edit(DocumentEdit::CopySelectedAndExit(self.handles.clone(), transform))
        } else {
            CmdResult::Edit(DocumentEdit::TransformSelected(self.handles.clone(), transform))
        }
    }

    fn angle_arc(center: [f64; 2], radius: f64, angle: f64) -> Option<(geom2d::Arc, bool)> {
        let (start, end, reverse) = if angle > 0.0 {
            (0.0, angle, false)
        } else {
            (angle, 0.0, true)
        };
        geom2d::bounded_arc(center, radius, start, end).map(|arc| (arc, reverse))
    }

    fn angle_guide(&self, center: DVec3, radius: f64, angle: f64) -> Vec<WireModel> {
        if radius <= f64::EPSILON {
            return vec![];
        }

        let center_local = self.plane.to_local(center);
        let reference = self.plane.to_world(DVec3::new(
            center_local.x + radius,
            center_local.y,
            center_local.z,
        ));
        let mut guides = vec![WireModel::solid_f64(
            "rotate_reference".into(),
            vec![center.to_array(), reference.to_array()],
            WireModel::CYAN,
            false,
        )];

        if angle.abs() <= f64::EPSILON {
            return guides;
        }

        let Some((arc, reverse)) = Self::angle_arc([center_local.x, center_local.y], radius, angle)
        else {
            return guides;
        };
        let mut points = KernelCurve::Arc(arc).tessellate_angle(TAU / 64.0);
        if reverse {
            points.reverse();
        }
        guides.push(WireModel::solid_f64(
            "rotate_angle".into(),
            points
                .into_iter()
                .map(|point| {
                    self.plane
                        .to_world(DVec3::new(point[0], point[1], center_local.z))
                        .to_array()
                })
                .collect(),
            WireModel::CYAN,
            false,
        ));
        guides
    }
}

impl CadCommand for RotateCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        if !self.axis_chosen {
            self.plane = plane;
        }
    }

    fn name(&self) -> &'static str {
        if self.spatial {
            "3DROTATE"
        } else {
            "ROTATE"
        }
    }

    fn prompt(&self) -> String {
        match &self.step {
            Step::Center if self.spatial => t!(
                "3DROTATE  Specify base point  [%{count} objects]:",
                count = self.handles.len()
            )
            .into_owned(),
            Step::Center => t!(
                "ROTATE  Specify rotation center  [%{count} objects]:",
                count = self.handles.len()
            )
            .into_owned(),
            Step::Axis { .. } => {
                t!("3DROTATE  Specify rotation axis [X/Y/Z] or a second point on it <Z>:")
                    .into_owned()
            }
            Step::Angle { .. } if self.spatial => {
                let a = crate::entities::prompt_values::angle(self.default_angle.to_radians());
                t!(
                    "3DROTATE  Specify rotation angle or [Copy/Reference]  <%{a}>:",
                    a = a
                )
                .into_owned()
            }
            Step::Angle { .. } => {
                let a = crate::entities::prompt_values::angle(self.default_angle.to_radians());
                t!(
                    "ROTATE  Specify rotation angle or [Copy/Reference]  <%{a}>:",
                    a = a
                )
                .into_owned()
            }
            Step::RefFirst { .. } => {
                t!("ROTATE  Specify first reference point or type reference angle:").into_owned()
            }
            Step::RefSecond { .. } => t!("ROTATE  Specify second reference point:").into_owned(),
            Step::RefNew { ref_angle, .. } => {
                let a = crate::entities::prompt_values::direction(*ref_angle);
                t!("ROTATE  Specify new absolute angle or [Points]  [ref=%{a}]:", a = a).into_owned()
            }
            Step::NewFirst { .. } => t!("ROTATE  Specify first point of the new angle:").into_owned(),
            Step::NewSecond { .. } => t!("ROTATE  Specify second point of the new angle:").into_owned(),
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match self.step {
            Step::Axis { .. } => ["X", "Y", "Z"]
                .map(|axis| CmdOption::new(axis, axis))
                .to_vec(),
            Step::Angle { .. } => vec![
                CmdOption::new(t!("Copy").as_ref(), "C"),
                CmdOption::new(t!("Reference").as_ref(), "R"),
            ],
            Step::RefNew { .. } => vec![CmdOption::new(t!("Points").as_ref(), "P")],
            _ => vec![],
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            Step::Center if self.spatial => {
                self.step = Step::Axis { center: pt };
                CmdResult::NeedPoint
            }
            Step::Center => {
                self.step = Step::Angle { center: pt };
                CmdResult::NeedPoint
            }
            Step::Axis { center } => {
                let center = *center;
                self.choose_axis(center, pt - center)
            }
            Step::Angle { center } => {
                let center = *center;
                let Some(angle_rad) = self.plane.angle(center, pt) else {
                    return CmdResult::NeedPoint;
                };
                self.commit(center, angle_rad)
            }
            Step::RefFirst { center } => {
                let center = *center;
                self.step = Step::RefSecond { center, first: pt };
                CmdResult::NeedPoint
            }
            Step::RefSecond { center, first } => {
                let center = *center;
                let Some(ref_angle) = self.plane.angle(*first, pt) else {
                    return CmdResult::NeedPoint;
                };
                self.step = Step::RefNew { center, ref_angle };
                CmdResult::NeedPoint
            }
            Step::RefNew { center, ref_angle } => {
                let center = *center;
                let Some(new_angle) = self.plane.angle(center, pt) else {
                    return CmdResult::NeedPoint;
                };
                self.commit(center, new_angle - *ref_angle)
            }
            Step::NewFirst { center, ref_angle } => {
                self.step = Step::NewSecond { center: *center, ref_angle: *ref_angle, first: pt };
                CmdResult::NeedPoint
            }
            Step::NewSecond { center, ref_angle, first } => {
                let Some(new_angle) = self.plane.angle(*first, pt) else {
                    return CmdResult::NeedPoint;
                };
                self.commit(*center, new_angle - *ref_angle)
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        // The axis defaults to the UCS Z.
        if let Step::Axis { center } = &self.step {
            let center = *center;
            return self.choose_axis(center, self.plane.z);
        }
        // At the normal angle step, Enter uses the stored default angle.
        if let Step::Angle { center } = &self.step {
            let center = *center;
            return self.commit(center, self.default_angle.to_radians());
        }
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim();
        match &self.step {
            Step::Axis { center } => {
                let center = *center;
                let axis = match t.to_ascii_uppercase().as_str() {
                    "X" => self.plane.x,
                    "Y" => self.plane.y,
                    "Z" => self.plane.z,
                    _ => return None,
                };
                Some(self.choose_axis(center, axis))
            }
            Step::Angle { center } => {
                let center = *center;
                let low = t.to_ascii_lowercase();
                if low == "c" || low == "copy" {
                    self.copy = true;
                    return Some(CmdResult::NeedPoint);
                }
                if low == "r" || low == "reference" {
                    self.step = Step::RefFirst { center };
                    return Some(CmdResult::NeedPoint);
                }
                // The value already carries the correct sign when it comes
                // from dynamic input.
                let angle = crate::entities::common::parse_typed_angle(t)?;
                Some(self.commit(center, angle))
            }
            Step::RefFirst { center } => {
                let center = *center;
                // Reference and new angles are directions: ANGBASE/ANGDIR apply.
                let ref_angle = crate::entities::common::parse_typed_direction(t)?;
                self.step = Step::RefNew { center, ref_angle };
                Some(CmdResult::NeedPoint)
            }
            Step::RefNew { center, ref_angle } => {
                let (center, ref_angle) = (*center, *ref_angle);
                if t.eq_ignore_ascii_case("p") || t.eq_ignore_ascii_case("points") {
                    self.step = Step::NewFirst { center, ref_angle };
                    return Some(CmdResult::NeedPoint);
                }
                let new_angle = crate::entities::common::parse_typed_direction(t)?;
                Some(self.commit(center, new_angle - ref_angle))
            }
            Step::Center
            | Step::RefSecond { .. }
            | Step::NewFirst { .. }
            | Step::NewSecond { .. } => None,
        }
    }

    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let mut rubber = None;
        let (center, angle_rad, guide_angle) = match &self.step {
            Step::NewSecond { center, ref_angle, first } => {
                let band = WireModel::solid_f64(
                    "rubber_band".into(),
                    vec![first.to_array(), pt.to_array()],
                    WireModel::CYAN,
                    false,
                );
                let Some(angle) = self.plane.angle(*first, pt) else {
                    return vec![band];
                };
                rubber = Some(band);
                (*center, angle - *ref_angle, angle)
            }
            Step::Axis { center } => {
                return vec![WireModel::solid_f64(
                    "rotate_axis".into(),
                    vec![center.to_array(), pt.to_array()],
                    WireModel::CYAN,
                    false,
                )];
            }
            Step::Angle { center } => {
                let Some(angle) = self.plane.angle(*center, pt) else {
                    return vec![];
                };
                (*center, angle, angle)
            }
            Step::RefSecond { first, .. } => {
                return vec![WireModel::solid_f64(
                    "rubber_band".into(),
                    vec![first.to_array(), pt.to_array()],
                    WireModel::CYAN,
                    false,
                )];
            }
            Step::RefNew { center, ref_angle } => {
                let Some(angle) = self.plane.angle(*center, pt) else {
                    return vec![];
                };
                (*center, angle - *ref_angle, angle)
            }
            _ => return vec![],
        };
        let mut previews: Vec<_> = self
            .wire_models
            .iter()
            .map(|w| w.rotated_about_axis(center, self.plane.z, angle_rad))
            .collect();
        if let Some(band) = rubber {
            previews.push(band);
            return previews;
        }
        let radius = self.plane.vector_to_local(pt - center).truncate().length();
        previews.extend(self.angle_guide(center, radius, guide_angle));
        previews
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn tangent_input(&self) -> Option<&dyn crate::command::TangentInput> {
        Some(self)
    }

    fn tangent_input_mut(&mut self) -> Option<&mut dyn crate::command::TangentInput> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for RotateCommand {
    fn point_rejection(&self) -> Option<String> {
        matches!(self.step, Step::Angle { .. }).then(|| {
            t!("Requires valid numeric angle, second point, or option keyword.").into_owned()
        })
    }
    /// The new angle is measured from the base point, so Ortho and Polar
    /// must run from there, not from the second reference point just
    /// picked (#3331).
    fn resolved_anchor(&self) -> Option<DVec3> {
        match self.step {
            Step::Angle { center } | Step::RefNew { center, .. } => Some(center),
            _ => None,
        }
    }
}

impl crate::command::TangentInput for RotateCommand {
    /// Picks go through here so the host can take [`Self::resolved_anchor`].
    fn on_point_with_tangent(
        &mut self,
        pt: DVec3,
        _tangent: Option<crate::command::TangentObject>,
    ) -> Option<CmdResult> {
        Some(self.on_point(pt))
    }
}

impl crate::command::DynamicInput for RotateCommand {
    fn dyn_field(&self) -> DynField {
        match self.step {
            Step::Angle { .. } | Step::RefNew { .. } => DynField::Angle,
            Step::RefFirst { .. } => DynField::Scalar,
            _ => DynField::Point,
        }
    }
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Both normal rotation and Reference's new angle are absolute cursor
        // directions from the center. Reference mode subtracts its stored
        // reference angle only when previewing or committing the transform.
        match self.step {
            Step::Angle { center } | Step::RefNew { center, .. } => Some(DynSpec {
                anchor: DynAnchor::Point(center),
                fields: vec![DynFieldSpec::new(DynRole::Angle)],
                guide: DynGuide::None,
                ref_point: None,
            }),
            _ => None,
        }
    }
    fn dyn_commit_as_text(&self) -> bool {
        matches!(
            self.step,
            Step::Angle { .. } | Step::RefFirst { .. } | Step::RefNew { .. }
        )
    }
    /// A typed 90 turns by 90°, or to 90° in Reference mode, whichever side of
    /// the center the cursor sits on (#3331).
    fn dyn_auto_sign_angle(&self) -> bool {
        false
    }
    /// The full angle, as typing it turns the objects: 330 with the cursor 30°
    /// below the X axis.
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        match self.step {
            Step::Angle { center } | Step::RefNew { center, .. } => self
                .plane
                .angle(center, cursor)
                .map(|angle| angle.rem_euclid(TAU).to_degrees()),
            _ => None,
        }
    }
    fn dyn_label_point(&self, cursor: DVec3) -> Option<DVec3> {
        let center = match self.step {
            Step::Angle { center } | Step::RefNew { center, .. } => center,
            _ => return None,
        };
        let center_local = self.plane.to_local(center);
        let direction = self.plane.vector_to_local(cursor - center);
        let radius = direction.truncate().length();
        if radius <= f64::EPSILON {
            return None;
        }
        let angle = direction.y.atan2(direction.x);
        let point = if angle.abs() <= f64::EPSILON {
            [center_local.x + radius, center_local.y]
        } else {
            let (arc, _) = Self::angle_arc([center_local.x, center_local.y], radius, angle)?;
            KernelCurve::Arc(arc).point_at(0.5)
        };
        Some(
            self.plane
                .to_world(DVec3::new(point[0], point[1], center_local.z)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference, then Points: the object turns parallel to a line elsewhere.
    #[test]
    fn the_new_angle_can_run_between_two_points() {
        let mut cmd = RotateCommand::new(vec![], vec![]);
        cmd.on_point(DVec3::ZERO);
        cmd.on_text_input("R");
        cmd.on_point(DVec3::ZERO);
        cmd.on_point(DVec3::X);
        assert!(matches!(cmd.on_text_input("P"), Some(CmdResult::NeedPoint)));
        cmd.on_point(DVec3::new(50.0, 20.0, 0.0));
        let CmdResult::Edit(DocumentEdit::TransformSelected(_, EntityTransform::Rotate { center, angle_rad, .. })) =
            cmd.on_point(DVec3::new(50.0, 25.0, 0.0))
        else {
            panic!("the second point turns the objects");
        };
        assert_eq!(center, DVec3::ZERO);
        assert!((angle_rad - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }

    #[test]
    fn preview_keeps_the_rotation_center_at_survey_coordinates() {
        let center = DVec3::new(6_517_636.946_6, 6_568_363.219_7, 0.0);
        let wire = WireModel::solid_f64(
            "line".into(),
            vec![center.to_array(), (center + DVec3::X * 0.8).to_array()],
            WireModel::WHITE,
            false,
        );
        let mut cmd = RotateCommand::new(vec![Handle::new(1)], vec![wire]);
        cmd.on_point(center);
        for side in [-1.0, 1.0] {
            let cursor = center + DVec3::new(0.16, side * 0.12, 0.0);
            let preview = cmd.on_preview_wires(cursor);
            let expected = center + DVec3::new(0.64, side * 0.48, 0.0);
            assert!(preview[0].point_world(0, 1.0).distance(center) < 1e-7);
            assert!(preview[0].point_world(1, 1.0).distance(expected) < 1e-7);
            let arc = preview.iter().find(|w| w.name == "rotate_angle").unwrap();
            let end = arc.point_world(arc.points.len() - 1, 1.0);
            assert!(end.distance(cursor) < 1e-7);
        }
    }

    #[test]
    fn short_rotation_reference_keeps_both_picks_at_survey_coordinates() {
        let first = DVec3::new(6_517_636.156_6, 6_568_363.899_7, 0.0);
        let mut cmd = RotateCommand::new(vec![], vec![]);
        cmd.on_point(first + DVec3::X);
        cmd.on_text_input("R");
        cmd.on_point(first);
        for side in [-1.0, 1.0] {
            let cursor = first + DVec3::new(0.16, 0.12, 0.0) * side;
            let preview = cmd.on_preview_wires(cursor);
            assert_eq!(preview.len(), 1);
            assert!(preview[0].point_world(0, 1.0).distance(first) < 1e-7);
            assert!(preview[0].point_world(1, 1.0).distance(cursor) < 1e-7);
        }
    }

    #[test]
    fn angle_label_uses_the_working_plane_arc_midpoint() {
        let plane = WorkingPlane::new(DVec3::ZERO, DVec3::Y, DVec3::Z);
        let mut command = RotateCommand::new(vec![], vec![]);
        command.set_working_plane(plane);
        command.step = Step::Angle {
            center: DVec3::ZERO,
        };

        let label = command
            .dynamic_input().and_then(|c| c.dyn_label_point(plane.y * 10.0))
            .expect("label point");
        let expected = (plane.x + plane.y) * (50.0_f64).sqrt();

        assert!(label.abs_diff_eq(expected, 1e-9));
    }
}
