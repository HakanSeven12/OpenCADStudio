use document::entities::{Dimension, DimensionRadius};
use document::types::{Handle, Vector3};
use document::EntityType;

use super::dim_text::DimensionText;
use crate::command::{
    CadCommand, CmdOption, CmdResult, DimensionAssociationInput, DimensionPreview, InputKind,
    WorkingPlane,
};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::t;
use glam::DVec3;
pub use crate::entities::dimension::build::radial::{radius_constraint_entity, v3};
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

/// Which dimension [`RadialDimensionCommand`] makes.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Radius,
    Diameter,
}

/// DIMRADIUS and DIMDIAMETER: pick the curve, then place the text.
pub struct RadialDimensionCommand {
    kind: Kind,
    step: Step,
    text: DimensionText,
    picked_entity: Option<EntityType>,
    source_handle: Option<Handle>,
}

impl RadialDimensionCommand {
    pub fn radius() -> Self {
        Self::new(Kind::Radius)
    }

    pub fn diameter() -> Self {
        Self::new(Kind::Diameter)
    }

    fn new(kind: Kind) -> Self {
        Self {
            kind,
            step: Step::SelectObject,
            text: DimensionText::default(),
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
        let build = match self.kind {
            Kind::Radius => radial_dimension_entity,
            Kind::Diameter => super::diameter_dim::diameter_dimension_entity,
        };
        build(source, world, self.text.value.clone(), self.text.angle)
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

impl CadCommand for RadialDimensionCommand {
    fn set_working_plane(&mut self, _plane: WorkingPlane) {}

    fn name(&self) -> &'static str {
        match self.kind {
            Kind::Radius => "DIMRADIUS",
            Kind::Diameter => "DIMDIAMETER",
        }
    }

    fn prompt(&self) -> String {
        match self.kind {
            Kind::Radius if self.text.awaiting_text => t!("DIMRADIUS  Enter dimension text (blank = measured value):"),
            Kind::Diameter if self.text.awaiting_text => t!("DIMDIAMETER  Enter dimension text (blank = measured value):"),
            Kind::Radius if self.text.awaiting_angle => t!("DIMRADIUS  Specify text angle:"),
            Kind::Diameter if self.text.awaiting_angle => t!("DIMDIAMETER  Specify text angle:"),
            Kind::Radius => match self.step {
                Step::SelectObject => t!("DIMRADIUS  Select arc or circle:"),
                Step::DimLine(_) => t!("DIMRADIUS  Specify dimension line location  [Mtext/Text/Angle]:"),
            },
            Kind::Diameter => match self.step {
                Step::SelectObject => t!("DIMDIAMETER  Select arc or circle:"),
                Step::DimLine(_) => t!("DIMDIAMETER  Specify dimension line location  [Mtext/Text/Angle]:"),
            },
        }
        .into_owned()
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
        if self.text.stop_awaiting() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn input_kind(&self) -> InputKind {
        self.text.input_kind()
    }

    fn point_step_accepts_keywords(&self) -> bool {
        !self.text.awaiting()
    }

    fn options(&self) -> Vec<CmdOption> {
        if matches!(self.step, Step::DimLine(_)) && !self.text.awaiting() {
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
        if let Some(result) = self.text.take_typed(text) {
            return Some(result);
        }
        if !matches!(self.step, Step::DimLine(_)) {
            return None;
        }
        match text.trim().to_ascii_uppercase().as_str() {
            "T" | "TEXT" => {
                self.text.awaiting_text = true;
                Some(CmdResult::NeedPoint)
            }
            "M" | "MTEXT" => Some(self.text.edit(self.editor_anchor())),
            "A" | "ANGLE" => {
                self.text.awaiting_angle = true;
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
                // From the center, or from the far side of the curve.
                let from = match self.kind {
                    Kind::Radius => dvec(source.center_world()),
                    Kind::Diameter => dvec(source.opposite_chord_at(pt.to_array())),
                };
                let point = dvec(source.chord_at(pt.to_array()));
                Some(preview_wire(vec![
                    from,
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

impl crate::command::PointStepDetails for RadialDimensionCommand {
    /// A dimension's point prompts refuse unusable input this way (measured).
    fn point_rejection(&self) -> Option<String> {
        Some(t!("Invalid point input.").into_owned())
    }
}

impl crate::command::PickInjection for RadialDimensionCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked_entity = Some(entity);
    }
}

impl crate::command::EntityPickOptions for RadialDimensionCommand {
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
    /// A polyline's segment is what a pick dimensions: the hover rings it.
    fn entity_pick_part(&self) -> Option<crate::scene::sub_select::PartPick> {
        Some(crate::scene::sub_select::PartPick::Segment)
    }
}

inventory::submit!(crate::command::CommandStart::new(&["DIMRADIUS"], || {
    Box::new(RadialDimensionCommand::radius())
}));

impl crate::command::TextEditing for RadialDimensionCommand {
    fn on_editor_text(&mut self, value: String) {
        self.text.set_override(&value);
    }
}

impl crate::command::DimensionInput for RadialDimensionCommand {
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

pub(super) fn dvec(point: Vector3) -> DVec3 {
    DVec3::new(point.x, point.y, point.z)
}

fn preview_wire(points: Vec<DVec3>) -> WireModel {
    // Preview geometry is f64; `solid_f64` keeps the residual so the preview
    // stays on the snapped points at UTM-scale coordinates.
    WireModel::solid_f64(
        "radial_dim_preview".to_string(),
        points.into_iter().map(|point| point.to_array()).collect(),
        WireModel::CYAN,
        false,
    )
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMRADIUS"]
});
