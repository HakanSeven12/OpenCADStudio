use document::{EntityType, Handle};
use glam::DVec3;

use crate::command::{CadCommand, CmdResult};
use crate::scene::parametric_constraints::{directional_axis_endpoints, ParametricRef};
use crate::t;
use crate::command::result::DocumentEdit;

#[derive(Clone, Copy)]
pub struct PerpendicularPick {
    pub reference: ParametricRef,
    pub fixed_reference: ParametricRef,
    pub start_reference: ParametricRef,
}

pub struct PerpendicularConstraintCommand {
    first: Option<PerpendicularPick>,
    picked_entity: Option<EntityType>,
    /// The first pick\'s selection halo, kept until the command ends.
    first_halo: Vec<crate::scene::model::wire_model::WireModel>,
}

impl Default for PerpendicularConstraintCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl PerpendicularConstraintCommand {
    pub fn new() -> Self {
        Self {
            first: None,
            picked_entity: None,
            first_halo: Vec::new(),
        }
    }

    fn invalid_selection() -> CmdResult {
        CmdResult::ReportError(
            t!("Invalid selection for Perpendicular. Select a line segment, polyline segment, text, MText, major or minor axis of ellipse or elliptical arc.")
                .into_owned(),
        )
    }

    fn distance_to_axis(point: DVec3, endpoints: [document::types::Vector3; 2]) -> f64 {
        ocs_geom::space::Vec3::from(point.to_array())
            .distance_to_line(
                ocs_geom::space::Vec3::new(endpoints[0].x, endpoints[0].y, endpoints[0].z),
                ocs_geom::space::Vec3::new(endpoints[1].x, endpoints[1].y, endpoints[1].z),
            )
            .unwrap_or(f64::INFINITY)
    }

    fn ellipse_reference(
        entity: &EntityType,
        handle: Handle,
        point: DVec3,
    ) -> Option<ParametricRef> {
        let major = ParametricRef::ellipse_major_axis(handle);
        let minor = ParametricRef::ellipse_minor_axis(handle);
        let major_distance =
            Self::distance_to_axis(point, directional_axis_endpoints(entity, major)?);
        let minor_distance =
            Self::distance_to_axis(point, directional_axis_endpoints(entity, minor)?);
        Some(if minor_distance < major_distance {
            minor
        } else {
            major
        })
    }

    fn picked_reference(
        entity: &EntityType,
        handle: Handle,
        point: DVec3,
    ) -> Option<PerpendicularPick> {
        let (reference, fixed_reference, start_reference) = match entity {
            EntityType::Line(_) => (
                ParametricRef::whole(handle),
                ParametricRef::whole(handle),
                ParametricRef::point(handle, 0),
            ),
            EntityType::LwPolyline(_) | EntityType::Polyline2D(_) => {
                let (source, _, _) =
                    crate::scene::centerline::picked_source(entity, handle, point)?;
                let index = usize::try_from(source.segment_index).ok()?;
                (
                    ParametricRef::segment(handle, index),
                    ParametricRef::segment(handle, index),
                    ParametricRef::point(handle, index as i32),
                )
            }
            EntityType::Text(_) | EntityType::MText(_) => (
                ParametricRef::text_baseline(handle),
                ParametricRef::whole(handle),
                ParametricRef::point(handle, 0),
            ),
            EntityType::Ellipse(_) => (
                Self::ellipse_reference(entity, handle, point)?,
                ParametricRef::whole(handle),
                ParametricRef::center(handle),
            ),
            _ => return None,
        };
        Some(PerpendicularPick {
            reference,
            fixed_reference,
            start_reference,
        })
    }

    pub fn preselected_reference(entity: &EntityType, handle: Handle) -> Option<PerpendicularPick> {
        match entity {
            EntityType::Line(_) | EntityType::Text(_) | EntityType::MText(_) => {
                Self::picked_reference(entity, handle, DVec3::ZERO)
            }
            EntityType::Ellipse(_) => Some(PerpendicularPick {
                reference: ParametricRef::ellipse_major_axis(handle),
                fixed_reference: ParametricRef::whole(handle),
                start_reference: ParametricRef::center(handle),
            }),
            EntityType::LwPolyline(polyline) => {
                let segment_count = if polyline.is_closed {
                    polyline.vertices.len()
                } else {
                    polyline.vertices.len().saturating_sub(1)
                };
                let index = (0..segment_count)
                    .find(|index| polyline.vertices[*index].bulge.abs() <= 1.0e-12)?;
                Some(PerpendicularPick {
                    reference: ParametricRef::segment(handle, index),
                    fixed_reference: ParametricRef::segment(handle, index),
                    start_reference: ParametricRef::point(handle, index as i32),
                })
            }
            EntityType::Polyline2D(polyline) => {
                let segment_count = if polyline.is_closed() {
                    polyline.vertices.len()
                } else {
                    polyline.vertices.len().saturating_sub(1)
                };
                let index = (0..segment_count)
                    .find(|index| polyline.vertices[*index].bulge.abs() <= 1.0e-12)?;
                Some(PerpendicularPick {
                    reference: ParametricRef::segment(handle, index),
                    fixed_reference: ParametricRef::segment(handle, index),
                    start_reference: ParametricRef::point(handle, index as i32),
                })
            }
            _ => None,
        }
    }
}

impl CadCommand for PerpendicularConstraintCommand {
    fn name(&self) -> &'static str {
        "GCPERPENDICULAR"
    }

    fn prompt(&self) -> String {
        if self.first.is_some() {
            t!("GCPERPENDICULAR  Select second object:").into_owned()
        } else {
            t!("GCPERPENDICULAR  Select first object:").into_owned()
        }
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        let Some(entity) = self.picked_entity.take() else {
            return CmdResult::NeedPoint;
        };
        let Some(pick) = Self::picked_reference(&entity, handle, point) else {
            return Self::invalid_selection();
        };
        let Some(first) = self.first else {
            self.first = Some(pick);
            self.first_halo = crate::command::pick_halo(&entity, point).into_iter().collect();
            return CmdResult::NeedPoint;
        };
        if first.reference == pick.reference {
            return Self::invalid_selection();
        }
        CmdResult::Edit(DocumentEdit::AddPerpendicularConstraint {
            first: first.reference,
            second: pick.reference,
            first_fixed: first.fixed_reference,
            second_start: pick.start_reference,
            label: "Perpendicular constraint",
        })
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for PerpendicularConstraintCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked_entity = Some(entity);
    }
}

impl crate::command::EntityPickOptions for PerpendicularConstraintCommand {
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
    fn entity_pick_part(&self) -> Option<crate::scene::sub_select::PartPick> {
        Some(crate::scene::sub_select::PartPick::Segment)
    }
}

impl crate::command::PreviewExtras for PerpendicularConstraintCommand {
    fn persistent_preview_wires(&self) -> Vec<crate::scene::model::wire_model::WireModel> {
        self.first_halo.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;

    #[test]
    fn command_preserves_pick_order_for_the_solver() {
        let first = Handle::new(7);
        let second = Handle::new(9);
        let mut command = PerpendicularConstraintCommand::new();
        command.pick_injection_mut().map(|c| c.inject_picked_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(4.0, 0.0, 0.0),
        ))));
        assert!(matches!(
            command.on_entity_pick(first, DVec3::ZERO),
            CmdResult::NeedPoint
        ));
        command.pick_injection_mut().map(|c| c.inject_picked_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(1.0, 2.0, 0.0),
        ))));
        let CmdResult::Edit(DocumentEdit::AddPerpendicularConstraint {
            first: first_ref,
            second: second_ref,
            first_fixed,
            second_start,
            ..
        }) = command.on_entity_pick(second, DVec3::ZERO)
        else {
            panic!("second pick must create the constraint");
        };
        assert_eq!(first_ref, ParametricRef::whole(first));
        assert_eq!(second_ref, ParametricRef::whole(second));
        assert_eq!(first_fixed, ParametricRef::whole(first));
        assert_eq!(second_start, ParametricRef::point(second, 0));
    }

    #[test]
    fn preselection_uses_the_first_straight_polyline_segment() {
        let handle = Handle::new(11);
        let mut polyline = document::entities::LwPolyline::new();
        polyline.vertices = vec![
            document::entities::LwVertex::with_bulge(document::types::Vector2::new(0.0, 0.0), 1.0),
            document::entities::LwVertex::from_coords(4.0, 0.0),
            document::entities::LwVertex::from_coords(8.0, 0.0),
        ];

        let pick = PerpendicularConstraintCommand::preselected_reference(
            &EntityType::LwPolyline(polyline),
            handle,
        )
        .expect("straight segment");
        assert_eq!(pick.reference, ParametricRef::segment(handle, 1));
        assert_eq!(pick.start_reference, ParametricRef::point(handle, 1));
    }
}
