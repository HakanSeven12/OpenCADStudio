use document::entities::{Dimension, DimensionRadius};
use document::types::{Handle, Vector3};
use document::EntityType;

use crate::command::{
    CadCommand, CmdOption, CmdResult, DimensionAssociationInput, DimensionPreview, InputKind,
    WorkingPlane,
};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::t;
use glam::DVec3;
pub use crate::entities::dimension::build::radial::{radius_constraint_entity, v3};
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/dim_radius.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "DIMRADIUS",
        label: "Radius",
        icon: ICON,
        event: ModuleEvent::Command("DIMRADIUS".to_string()),
    }
}

enum Step {
    SelectObject,
    DimLine(crate::scene::dimension_assoc::RadialSourceGeometry),
}

pub struct RadiusDimensionCommand {
    step: Step,
    text_override: Option<String>,
    awaiting_text: bool,
    text_angle: Option<f64>,
    awaiting_angle: bool,
    picked_entity: Option<EntityType>,
    source_handle: Option<Handle>,
}

impl Default for RadiusDimensionCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl RadiusDimensionCommand {
    pub fn new() -> Self {
        Self {
            step: Step::SelectObject,
            text_override: None,
            awaiting_text: false,
            text_angle: None,
            awaiting_angle: false,
            picked_entity: None,
            source_handle: None,
        }
    }

    fn editor_anchor(&self) -> DVec3 {
        match self.step {
            Step::SelectObject => DVec3::ZERO,
            Step::DimLine(source) => dvec(source.point_at_angle(source.start_angle)),
        }
    }

    fn build_dimension(
        &self,
        source: crate::scene::dimension_assoc::RadialSourceGeometry,
        world: DVec3,
    ) -> EntityType {
        radial_dimension_entity(source, world, self.text_override.clone(), self.text_angle)
    }
}

/// A radius dimension of `source` with its text at `world`: the dimension
/// line runs from the center through the text (DIMUPT).
pub fn radial_dimension_entity(
    source: crate::scene::dimension_assoc::RadialSourceGeometry,
    world: DVec3,
    text_override: Option<String>,
    text_angle: Option<f64>,
) -> EntityType {
    let plane = WorkingPlane::new(
        DVec3::from_array(source.plane.origin),
        DVec3::from_array(source.plane.x_axis),
        DVec3::from_array(source.plane.y_axis),
    );
    let center = plane.to_local(dvec(source.center_world()));
    let chord = plane.to_local(dvec(source.chord_at(world.to_array())));
    // The text belongs to the curve's plane, whatever height the pick had.
    let point = plane.to_local(world).with_z(chord.z);
    let mut dim = DimensionRadius::new(v3(center), v3(chord));
    dim.base.definition_point = v3(chord);
    dim.base.text_middle_point = v3(point);
    dim.base.insertion_point = v3(point);
    dim.base.text_user_positioned = true;
    dim.leader_length = chord.distance(point);
    dim.base.actual_measurement = dim.measurement();
    crate::entities::dimension::set_dimension_text_override(&mut dim.base, text_override);
    if let Some(angle) = text_angle {
        dim.base.text_rotation = angle;
    }
    plane.place_entity(EntityType::Dimension(Box::new(Dimension::Radius(dim))))
}

impl CadCommand for RadiusDimensionCommand {
    fn set_working_plane(&mut self, _plane: WorkingPlane) {}

    fn name(&self) -> &'static str {
        "DIMRADIUS"
    }

    fn prompt(&self) -> String {
        if self.awaiting_text {
            return t!("DIMRADIUS  Enter dimension text (blank = measured value):").into_owned();
        }
        if self.awaiting_angle {
            return t!("DIMRADIUS  Specify text angle:").into_owned();
        }
        match self.step {
            Step::SelectObject => t!("DIMRADIUS  Select arc or circle:").into_owned(),
            Step::DimLine(_) => {
                t!("DIMRADIUS  Specify dimension line location  [Mtext/Text/Angle]:").into_owned()
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::SelectObject => CmdResult::NeedPoint,
            Step::DimLine(source) => CmdResult::Edit(DocumentEdit::CommitDimension {
                entity: self.build_dimension(source, pt),
                association: DimensionAssociationInput::Infer(self.source_handle),
                preserve_base_style: false,
                continue_command: false,
            }),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.awaiting_text {
            self.awaiting_text = false;
            return CmdResult::NeedPoint;
        }
        if self.awaiting_angle {
            self.awaiting_angle = false;
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn input_kind(&self) -> InputKind {
        if self.awaiting_text {
            InputKind::FreeText
        } else if self.awaiting_angle {
            InputKind::SingleToken
        } else {
            InputKind::Point
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        !self.awaiting_text && !self.awaiting_angle
    }

    fn options(&self) -> Vec<CmdOption> {
        if matches!(self.step, Step::DimLine(_)) && !self.awaiting_text && !self.awaiting_angle {
            vec![
                CmdOption::new("MText", "MTEXT"),
                CmdOption::new("Text", "TEXT"),
                CmdOption::new("Angle", "ANGLE"),
            ]
        } else {
            Vec::new()
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.awaiting_text {
            let t = text.trim();
            self.text_override = if t.is_empty() || t == "<>" {
                None
            } else {
                Some(t.to_string())
            };
            self.awaiting_text = false;
            return Some(CmdResult::NeedPoint);
        }
        if self.awaiting_angle {
            let t = text.trim();
            self.text_angle = if t.is_empty() {
                None
            } else {
                crate::entities::common::parse_typed_angle(t)
            };
            self.awaiting_angle = false;
            return Some(CmdResult::NeedPoint);
        }
        if !matches!(self.step, Step::DimLine(_)) {
            return None;
        }
        match text.trim().to_ascii_uppercase().as_str() {
            "T" | "TEXT" => {
                self.awaiting_text = true;
                Some(CmdResult::NeedPoint)
            }
            "M" | "MTEXT" => Some(CmdResult::Request(HostRequest::SuspendForMTextInput {
                pos: self.editor_anchor(),
                initial: self.text_override.clone().unwrap_or_default(),
                height: 2.5,
            })),
            "A" | "ANGLE" => {
                self.awaiting_angle = true;
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn on_editor_closed(&mut self, _committed: bool) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.step, Step::SelectObject)
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        let Some(entity) = self.picked_entity.take() else {
            return CmdResult::NeedPoint;
        };
        let Some(source) = crate::scene::dimension_assoc::radial_source_at(
            &entity,
            Vector3::new(point.x, point.y, point.z),
        ) else {
            return CmdResult::ReportError(
                t!("Select an arc, a circle or a polyline arc segment.").into_owned(),
            );
        };
        if !source.radius.is_finite() || source.radius <= 1e-12 {
            return CmdResult::NeedPoint;
        }
        self.source_handle = Some(handle);
        self.step = Step::DimLine(source);
        CmdResult::NeedPoint
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            Step::SelectObject => None,
            Step::DimLine(source) => {
                let center = dvec(source.center_world());
                let point = dvec(source.chord_at(pt.to_array()));
                Some(preview_wire(vec![
                    center,
                    point,
                    DVec3::splat(f64::NAN),
                    point,
                    pt,
                ]))
            }
        }
    }

    fn dimension_input(&self) -> Option<&dyn crate::command::DimensionInput> {
        Some(self)
    }

    fn dimension_input_mut(&mut self) -> Option<&mut dyn crate::command::DimensionInput> {
        Some(self)
    }

    fn text_editing(&self) -> Option<&dyn crate::command::TextEditing> {
        Some(self)
    }

    fn text_editing_mut(&mut self) -> Option<&mut dyn crate::command::TextEditing> {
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

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for RadiusDimensionCommand {
    /// A dimension's point prompts refuse unusable input this way (measured).
    fn point_rejection(&self) -> Option<String> {
        Some(t!("Invalid point input.").into_owned())
    }
}

impl crate::command::PickInjection for RadiusDimensionCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked_entity = Some(entity);
    }
}

impl crate::command::EntityPickOptions for RadiusDimensionCommand {
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
    /// A polyline's segment is what a pick dimensions: the hover rings it.
    fn entity_pick_part(&self) -> Option<crate::scene::sub_select::PartPick> {
        Some(crate::scene::sub_select::PartPick::Segment)
    }
}

inventory::submit!(crate::command::CommandStart::new(&["DIMRADIUS"], || {
    Box::new(RadiusDimensionCommand::new())
}));

impl crate::command::TextEditing for RadiusDimensionCommand {
    fn on_editor_text(&mut self, value: String) {
        let value = value.trim();
        self.text_override = if value.is_empty() || value == "<>" {
            None
        } else {
            Some(value.to_string())
        };
    }
}

impl crate::command::DimensionInput for RadiusDimensionCommand {
    /// Points and object picks may come through a paper-space viewport;
    /// the committed dimension then reports the model measurement.
    fn measures_through_viewports(&self) -> bool {
        true
    }
    fn dimension_acquired_points(&self) -> Vec<DVec3> {
        match self.step {
            Step::SelectObject => vec![],
            Step::DimLine(source) => vec![dvec(source.point_at_angle(source.start_angle))],
        }
    }
    fn dimension_placement_pending(&self) -> bool {
        matches!(self.step, Step::DimLine(_))
    }
    fn dimension_preview(&self, cursor: DVec3) -> Option<Vec<DimensionPreview>> {
        let Step::DimLine(source) = self.step else {
            return None;
        };
        Some(vec![DimensionPreview::current_style(
            self.build_dimension(source, cursor),
        )])
    }
}

fn dvec(point: Vector3) -> DVec3 {
    DVec3::new(point.x, point.y, point.z)
}

fn preview_wire(points: Vec<DVec3>) -> WireModel {
    WireModel::solid_f64(
        "dimradius_preview".to_string(),
        points.into_iter().map(|point| point.to_array()).collect(),
        WireModel::CYAN,
        false,
    )
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMRADIUS"]
});
