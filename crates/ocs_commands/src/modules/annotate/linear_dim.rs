use document::types::Vector3;
use document::EntityType;
use ocs_geom::geom2d::{closest_point, Circle as KernelCircle, Curve, Line as KernelLine};

use super::dim_text::DimensionText;
use crate::command::{
    CadCommand, CmdOption, CmdResult, DimensionAssociationInput, DimensionPreview, InputKind,
    WorkingPlane,
};
use crate::scene::model::wire_model::WireModel;
use crate::t;
use glam::DVec3;
pub use crate::entities::dimension::build::linear::{
    dim_line_endpoints, linear_dimension_entity, linear_text_pos,
};
use crate::entities::dimension::build::aligned::aligned_dimension_entity;
use crate::command::result::DocumentEdit;

/// Select the measured axis from where the dimension line clears the points.
pub fn measure_axis(first: DVec3, second: DVec3, def: DVec3) -> DVec3 {
    let outside = |value: f64, a: f64, b: f64| {
        let (low, high) = if a <= b { (a, b) } else { (b, a) };
        (low - value).max(value - high).max(0.0)
    };
    let out_x = outside(def.x, first.x, second.x);
    let out_y = outside(def.y, first.y, second.y);
    if out_x > 0.0 || out_y > 0.0 {
        return if out_y >= out_x { DVec3::X } else { DVec3::Y };
    }
    // Still between the origins on both axes — the location has not said
    // anything yet, so fall back to the longer side of the pair.
    let delta = second - first;
    if delta.x.abs() >= delta.y.abs() {
        DVec3::X
    } else {
        DVec3::Y
    }
}

/// Whether a dimension line at `def` asks for the length between two slanted
/// points itself: beside them it does, above, below, left and right of both
/// it asks for the horizontal or the vertical distance. Points nearly level
/// or upright leave no room beside them: there it is all that faces them.
fn asks_aligned(first: DVec3, second: DVec3, def: DVec3) -> bool {
    let d = (second - first).truncate();
    let (short, long) = (d.abs().min_element(), d.abs().max_element());
    if short <= 1e-9 {
        return false;
    }
    let inside = |value: f64, a: f64, b: f64| value >= a.min(b) && value <= a.max(b);
    let (in_x, in_y) = (inside(def.x, first.x, second.x), inside(def.y, first.y, second.y));
    let faces = inside((def - first).truncate().dot(d), 0.0, d.length_squared());
    (in_x && in_y) || (faces && (in_x == in_y || short < 0.25 * long))
}

enum Step {
    FirstPoint,
    SecondPoint(DVec3),
    DimensionLine { first: DVec3, second: DVec3 },
}

#[derive(Clone, Copy)]
enum AxisMode {
    Automatic,
    /// As `Automatic`, but aligned where the place asks for it.
    Following,
    Aligned,
    Horizontal,
    Vertical,
    Rotated(f64),
}

impl AxisMode {
    fn aligned(self, first: DVec3, second: DVec3, point: DVec3) -> bool {
        match self {
            Self::Following => asks_aligned(first, second, point),
            Self::Aligned => true,
            _ => false,
        }
    }

    fn axis(self, first: DVec3, second: DVec3, point: DVec3) -> DVec3 {
        match self {
            _ if self.aligned(first, second, point) => (second - first).normalize_or(DVec3::X),
            Self::Automatic | Self::Following | Self::Aligned => measure_axis(first, second, point),
            Self::Horizontal => DVec3::X,
            Self::Vertical => DVec3::Y,
            Self::Rotated(angle) => DVec3::new(angle.cos(), angle.sin(), 0.0),
        }
    }
}

pub struct LinearDimensionCommand {
    step: Step,
    plane: WorkingPlane,
    text: DimensionText,
    /// True while a rotation value for the Rotated option is being entered.
    awaiting_rotation: bool,
    /// The first of two picked points giving the Rotated angle.
    rotation_from: Option<DVec3>,
    axis_mode: AxisMode,
    /// Made with [`Self::following`].
    follows: bool,
    selecting_object: bool,
    picked_entity: Option<EntityType>,
    source_handle: Option<document::Handle>,
    mtext_override: bool,
}

impl Default for LinearDimensionCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl LinearDimensionCommand {
    pub fn new() -> Self {
        Self {
            step: Step::FirstPoint,
            plane: WorkingPlane::default(),
            text: DimensionText::default(),
            awaiting_rotation: false,
            rotation_from: None,
            axis_mode: AxisMode::Automatic,
            follows: false,
            selecting_object: false,
            picked_entity: None,
            source_handle: None,
            mtext_override: false,
        }
    }

    /// The place of the dimension line also chooses the aligned dimension.
    pub fn following() -> Self {
        Self { axis_mode: AxisMode::Following, follows: true, ..Self::new() }
    }

    /// A dimension of `source` between two points of it, measured along
    /// `angle` in the plane and showing `text`, that only needs its place.
    pub fn along(source: document::Handle, first: DVec3, second: DVec3, angle: f64, text: String) -> Self {
        let mut command = Self::new();
        command.step = Step::DimensionLine { first, second };
        command.axis_mode = AxisMode::Rotated(angle);
        command.text.value = Some(text);
        command.source_handle = Some(source);
        command
    }

    fn build_dimension(&self, first: DVec3, second: DVec3, point: DVec3) -> EntityType {
        let first = self.plane.to_local(first);
        let second = self.plane.to_local(second);
        let point = self.plane.to_local(point);
        let text = self.text.value.clone();
        let mut entity = if self.axis_mode.aligned(first, second, point) {
            aligned_dimension_entity(first, second, point, text)
        } else {
            let axis = self.axis_mode.axis(first, second, point);
            linear_dimension_entity(first, second, point, axis, text)
        };
        // An explicit text angle overrides the UCS-derived rotation.
        if let (Some(angle), EntityType::Dimension(dimension)) = (self.text.angle, &mut entity) {
            dimension.base_mut().text_rotation = angle;
        }
        self.plane.place_entity(entity)
    }
}

impl CadCommand for LinearDimensionCommand {
    fn name(&self) -> &'static str {
        "DIMLINEAR"
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn prompt(&self) -> String {
        if self.text.awaiting_text {
            return if self.mtext_override {
                t!("DIMLINEAR  Enter formatted dimension text (blank = measured value):")
                    .into_owned()
            } else {
                t!("DIMLINEAR  Enter dimension text (blank = measured value):").into_owned()
            };
        }
        if self.text.awaiting_angle {
            return t!("DIMLINEAR  Specify text angle:").into_owned();
        }
        if self.awaiting_rotation {
            if self.rotation_from.is_some() {
                return t!("Specify second point:").into_owned();
            }
            return t!("DIMLINEAR  Specify dimension line angle:").into_owned();
        }
        if self.selecting_object {
            return t!("DIMLINEAR  Select object to dimension:").into_owned();
        }
        match self.step {
            Step::FirstPoint => {
                t!("DIMLINEAR  Specify first extension line origin or <select object>:")
                    .into_owned()
            }
            Step::SecondPoint(_) => {
                t!("DIMLINEAR  Specify second extension line origin:").into_owned()
            }
            Step::DimensionLine { .. } => {
                t!("DIMLINEAR  Specify dimension line location  [Mtext/Text/Angle/Horizontal/Vertical/Rotated]:").into_owned()
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        // The Rotated angle can be shown by two points.
        if self.awaiting_rotation {
            match self.rotation_from.take() {
                None => self.rotation_from = Some(pt),
                Some(from) => {
                    let (a, b) = (self.plane.to_local(from), self.plane.to_local(pt));
                    if a.distance_squared(b) > 1e-24 {
                        self.axis_mode = AxisMode::Rotated((b.y - a.y).atan2(b.x - a.x));
                        self.awaiting_rotation = false;
                    } else {
                        self.rotation_from = Some(from);
                    }
                }
            }
            return CmdResult::NeedPoint;
        }
        match self.step {
            Step::FirstPoint => {
                self.step = Step::SecondPoint(pt);
                CmdResult::NeedPoint
            }
            Step::SecondPoint(first) => {
                if pt.distance_squared(first) <= 1e-24 {
                    return CmdResult::NeedPoint;
                }
                self.step = Step::DimensionLine { first, second: pt };
                CmdResult::NeedPoint
            }
            Step::DimensionLine { first, second } => {
                let entity = self.build_dimension(first, second, pt);
                CmdResult::Edit(DocumentEdit::CommitDimension {
                    entity,
                    association: DimensionAssociationInput::Infer(self.source_handle),
                    preserve_base_style: false,
                    continue_command: false,
                })
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        // A bare Enter while entering override text/angle accepts the default.
        if self.text.stop_awaiting() {
            return CmdResult::NeedPoint;
        }
        if self.awaiting_rotation {
            self.awaiting_rotation = false;
            self.rotation_from = None;
            return CmdResult::NeedPoint;
        }
        if matches!(self.step, Step::FirstPoint) {
            self.selecting_object = true;
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn input_kind(&self) -> InputKind {
        if self.awaiting_rotation && !self.text.awaiting_text {
            InputKind::SingleToken
        } else {
            self.text.input_kind()
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        if !matches!(self.step, Step::DimensionLine { .. })
            || self.text.awaiting()
            || self.awaiting_rotation
        {
            return Vec::new();
        }
        let mut options = vec![
            CmdOption::new("MText", "MTEXT"),
            CmdOption::new("Text", "TEXT"),
            CmdOption::new("Angle", "ANGLE"),
            CmdOption::new("Horizontal", "HORIZONTAL"),
            CmdOption::new("Vertical", "VERTICAL"),
            CmdOption::new("Rotated", "ROTATED"),
        ];
        if self.follows {
            options.push(CmdOption::new("Aligned", "ALIGNED"));
        }
        options
    }

    fn point_step_accepts_keywords(&self) -> bool {
        // While typing the override text or angle, route input as a value, not
        // a point pick / keyword.
        !self.text.awaiting() && !self.awaiting_rotation
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if let Some(result) = self.text.take_typed(text) {
            return Some(result);
        }
        if self.awaiting_rotation {
            let t = text.trim();
            if let Some(angle) = crate::entities::common::parse_typed_angle(t) {
                self.axis_mode = AxisMode::Rotated(angle);
            } else if !t.is_empty() {
                return crate::command::refuse_value("Not a numeric value");
            }
            self.awaiting_rotation = false;
            self.rotation_from = None;
            return Some(CmdResult::NeedPoint);
        }
        if !matches!(self.step, Step::DimensionLine { .. }) {
            return None;
        }
        match text.trim().to_uppercase().as_str() {
            "T" | "TEXT" => {
                self.mtext_override = false;
                self.text.awaiting_text = true;
                Some(CmdResult::NeedPoint)
            }
            "M" | "MTEXT" => {
                self.mtext_override = true;
                self.text.awaiting_text = true;
                Some(CmdResult::NeedPoint)
            }
            "A" | "ANGLE" => {
                self.text.awaiting_angle = true;
                Some(CmdResult::NeedPoint)
            }
            "H" | "HORIZONTAL" => {
                self.axis_mode = AxisMode::Horizontal;
                Some(CmdResult::NeedPoint)
            }
            "V" | "VERTICAL" => {
                self.axis_mode = AxisMode::Vertical;
                Some(CmdResult::NeedPoint)
            }
            "ALIGNED" if self.follows => {
                self.axis_mode = AxisMode::Aligned;
                Some(CmdResult::NeedPoint)
            }
            "R" | "ROTATED" => {
                self.awaiting_rotation = true;
                Some(CmdResult::NeedPoint)
            }
            _ => None,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.selecting_object
    }

    fn on_entity_pick(&mut self, handle: document::Handle, point: DVec3) -> CmdResult {
        let Some(entity) = self.picked_entity.take() else {
            return CmdResult::NeedPoint;
        };
        let Some((first, second)) = dimension_source_points(&entity, point) else {
            return CmdResult::ReportMessage(crate::t!("Object selected is not a line, arc, circle, polyline or edge.").into_owned());
        };
        if first.distance_squared(second) <= 1e-24 {
            return CmdResult::NeedPoint;
        }
        self.source_handle = Some(handle);
        self.selecting_object = false;
        self.step = Step::DimensionLine { first, second };
        CmdResult::NeedPoint
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        if let Some(from) = self.rotation_from {
            return Some(preview_wire(vec![from, pt]));
        }
        match self.step {
            Step::FirstPoint => None,
            Step::SecondPoint(first) => Some(preview_wire(vec![first, pt])),
            Step::DimensionLine { first, second } => {
                let first = self.plane.to_local(first);
                let second = self.plane.to_local(second);
                let pt = self.plane.to_local(pt);
                let axis = self.axis_mode.axis(first, second, pt);
                let points = linear_dimension_preview(first, second, pt, axis)
                    .into_iter()
                    .map(|point| self.plane.to_world(point))
                    .collect();
                Some(preview_wire(points))
            }
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn dimension_input(&self) -> Option<&dyn crate::command::DimensionInput> {
        Some(self)
    }

    fn dimension_input_mut(&mut self) -> Option<&mut dyn crate::command::DimensionInput> {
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

impl crate::command::PointStepDetails for LinearDimensionCommand {
    /// A dimension's point prompts refuse unusable input this way (measured).
    fn point_rejection(&self) -> Option<String> {
        Some(t!("Invalid point input.").into_owned())
    }
}

impl crate::command::PickInjection for LinearDimensionCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked_entity = Some(entity);
    }
}

impl crate::command::EntityPickOptions for LinearDimensionCommand {
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
    /// A polyline's segment is what a pick dimensions: the hover rings it.
    fn entity_pick_part(&self) -> Option<crate::scene::sub_select::PartPick> {
        Some(crate::scene::sub_select::PartPick::Segment)
    }
}

inventory::submit!(crate::command::CommandStart::new(&["DIMLINEAR"], || {
    Box::new(LinearDimensionCommand::new())
}));

impl crate::command::DimensionInput for LinearDimensionCommand {
    /// Points and object picks may come through a paper-space viewport;
    /// the committed dimension then reports the model measurement.
    fn measures_through_viewports(&self) -> bool {
        true
    }
    fn dimension_acquired_points(&self) -> Vec<DVec3> {
        match self.step {
            Step::FirstPoint => vec![],
            Step::SecondPoint(p) => vec![p],
            Step::DimensionLine { first, second } => vec![first, second],
        }
    }
    fn dimension_placement_pending(&self) -> bool {
        matches!(self.step, Step::DimensionLine { .. })
    }
    fn dimension_preview(&self, cursor: DVec3) -> Option<Vec<DimensionPreview>> {
        if self.selecting_object {
            return None;
        }
        let (first, second) = match self.step {
            Step::FirstPoint => return None,
            Step::SecondPoint(first) => (first, cursor),
            Step::DimensionLine { first, second } => (first, second),
        };
        if first.distance_squared(second) <= 1e-24 {
            return Some(Vec::new());
        }
        Some(vec![DimensionPreview::current_style(
            self.build_dimension(first, second, cursor),
        )])
    }
}

impl crate::command::DynamicInput for LinearDimensionCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        if !matches!(self.step, Step::DimensionLine { .. })
            || self.text.awaiting()
            || self.awaiting_rotation
        {
            return None;
        }
        Some(crate::command::DynSpec {
            anchor: crate::command::DynAnchor::LastPoint,
            fields: Vec::new(),
            guide: crate::command::DynGuide::None,
            ref_point: None,
        })
    }
}

pub fn dimension_source_points(entity: &EntityType, click: DVec3) -> Option<(DVec3, DVec3)> {
    let point = |p: Vector3| DVec3::new(p.x, p.y, p.z);
    match entity {
        EntityType::Line(line) => Some((point(line.start), point(line.end))),
        EntityType::Arc(arc) => Some((point(arc.start_point_wcs()), point(arc.end_point_wcs()))),
        EntityType::Circle(circle) => {
            let click = crate::scene::view::transform::wcs_point_to_ocs(
                (click.x, click.y, click.z),
                (circle.normal.x, circle.normal.y, circle.normal.z),
            );
            let curve = Curve::Circle(KernelCircle {
                centre: [circle.center.x, circle.center.y],
                radius: circle.radius,
            });
            let first = closest_point(&curve, [click.0, click.1]).point;
            let parameter = curve.parameter_at(first);
            let second = curve.point_at((parameter + 0.5).rem_euclid(1.0));
            Some((
                ocs_point(first, circle.center.z, circle.normal),
                ocs_point(second, circle.center.z, circle.normal),
            ))
        }
        EntityType::LwPolyline(polyline) => nearest_planar_source(
            polyline
                .vertices
                .iter()
                .map(|vertex| [vertex.location.x, vertex.location.y]),
            polyline.is_closed,
            polyline.elevation,
            polyline.normal,
            click,
        ),
        EntityType::Polyline2D(polyline) => {
            let vertices = crate::entities::polyline::drawn_vertices2d(polyline)
                .unwrap_or_else(|| polyline.vertices.clone());
            nearest_planar_source(
                vertices
                    .iter()
                    .map(|vertex| [vertex.location.x, vertex.location.y]),
                polyline.is_closed(),
                polyline.elevation,
                polyline.normal,
                click,
            )
        }
        _ => None,
    }
}

fn nearest_planar_source(
    points: impl IntoIterator<Item = [f64; 2]>,
    closed: bool,
    elevation: f64,
    normal: Vector3,
    click: DVec3,
) -> Option<(DVec3, DVec3)> {
    let click = crate::scene::view::transform::wcs_point_to_ocs(
        (click.x, click.y, click.z),
        (normal.x, normal.y, normal.z),
    );
    let (first, second) = nearest_segment(points, closed, [click.0, click.1])?;
    Some((
        ocs_point(first, elevation, normal),
        ocs_point(second, elevation, normal),
    ))
}

fn nearest_segment(
    points: impl IntoIterator<Item = [f64; 2]>,
    closed: bool,
    click: [f64; 2],
) -> Option<([f64; 2], [f64; 2])> {
    let points: Vec<_> = points.into_iter().collect();
    if points.len() < 2 {
        return None;
    }
    let count = if closed {
        points.len()
    } else {
        points.len() - 1
    };
    (0..count)
        .map(|index| {
            let first = points[index];
            let second = points[(index + 1) % points.len()];
            let distance = closest_point(
                &Curve::Line(KernelLine {
                    start: first,
                    end: second,
                }),
                click,
            )
            .distance;
            (distance, first, second)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, first, second)| (first, second))
}

fn ocs_point(point: [f64; 2], elevation: f64, normal: Vector3) -> DVec3 {
    let point = crate::scene::view::transform::ocs_point_to_wcs(
        (point[0], point[1], elevation),
        (normal.x, normal.y, normal.z),
    );
    DVec3::new(point.0, point.1, point.2)
}

fn preview_wire(points: Vec<DVec3>) -> WireModel {
    // Preview geometry is f64; `solid_f64` keeps the residual so the rubber
    // band stays on the snapped points at UTM-scale coordinates.
    WireModel::solid_f64(
        "dimlinear_preview".to_string(),
        points.into_iter().map(|p| p.to_array()).collect(),
        WireModel::CYAN,
        false,
    )
}

fn linear_dimension_preview(first: DVec3, second: DVec3, def: DVec3, axis: DVec3) -> Vec<DVec3> {
    let (d1, d2) = dim_line_endpoints(first, second, def, axis);
    let nan = DVec3::new(f64::NAN, f64::NAN, f64::NAN);
    let arrow = 0.22;
    let perp = DVec3::new(-axis.y, axis.x, 0.0);
    let text = linear_text_pos(first, second, def, axis);
    let half_width = ((second - first).length().log10().max(0.0) + 1.0) * 0.18;
    let half_height = 0.16;
    vec![
        first,
        d1,
        nan,
        second,
        d2,
        nan,
        d1,
        d2,
        nan,
        d1,
        d1 + axis * arrow + perp * arrow * 0.45,
        nan,
        d1,
        d1 + axis * arrow - perp * arrow * 0.45,
        nan,
        d2,
        d2 - axis * arrow + perp * arrow * 0.45,
        nan,
        d2,
        d2 - axis * arrow - perp * arrow * 0.45,
        nan,
        text - axis * half_width - perp * half_height,
        text + axis * half_width - perp * half_height,
        text + axis * half_width + perp * half_height,
        text - axis * half_width + perp * half_height,
        text - axis * half_width - perp * half_height,
    ]
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["DIMLINEAR"]
}); // LinearDimensionCommand
