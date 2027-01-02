//! Native Move/Scale/Stretch/Rotate/Flip/Array authoring and deterministic block evaluation.
use super::block_authoring::{self as authoring, *};
use document::objects::{
    BlockAction, BlockActionOffsets, BlockActionWithBasePoint, BlockArrayAction,
    BlockBasePointAction, BlockConnection, BlockElement, BlockEvalValue, BlockFlipAction,
    BlockMoveAction, BlockPolarStretchAction, BlockStretchAction, BlockStretchHandle,
    DynamicBlockData, ObjectType,
};
use document::types::{Transform, Vector2, Vector3};
use document::{Document, EntityType, Handle};
use glam::DVec3;
mod array;
pub mod association;
pub mod chain;
mod chains;
mod carry;
pub mod feedback;
mod evaluate;
use evaluate::{evaluate_impl, rebuild_framed_with_flips, Evaluation, ManagedFlips};
pub use evaluate::{evaluate_framed, rebuild_framed, FramedInput, RebuildInputs, ReferenceSite};
mod flip_frames;
pub(super) mod flip_graph;
#[cfg(test)]
mod flip_graph_tests;
#[cfg(test)]
mod carried_flip_tests;
pub mod grip_roles;
pub mod instance;
pub mod options;
mod representation;
mod stretch;
#[cfg(test)]
mod stretch_targets_tests;
mod targets;

/// Smallest signed distance between two angles in radians, accounting for the
/// wrap at ±π. Used for BPT rotation snapping and current-row detection.
pub fn angle_distance(a: f64, b: f64) -> f64 {
    ((a - b + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI).abs()
}
#[cfg(test)]
mod frame_evaluation_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod polar_frame_tests;
#[cfg(test)]
mod rotate_transport_tests;
#[cfg(test)]
mod sign_block_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod visibility_grips_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    Scale,
    Rotate,
    Flip,
    Stretch,
    PolarStretch,
    Array,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XyKeyPoint {
    Base,
    X,
    Y,
    End,
}
impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "MOVE" | "M" => Some(Self::Move),
            "SCALE" | "S" => Some(Self::Scale),
            "ROTATE" | "R" => Some(Self::Rotate),
            "FLIP" | "F" => Some(Self::Flip),
            "STRETCH" | "ST" => Some(Self::Stretch),
            "POLARSTRETCH" | "POLAR STRETCH" | "PS" => Some(Self::PolarStretch),
            "ARRAY" | "A" => Some(Self::Array),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Scale => "Scale",
            Self::Rotate => "Rotate",
            Self::Flip => "Flip",
            Self::Stretch => "Stretch",
            Self::PolarStretch => "Polar Stretch",
            Self::Array => "Array",
        }
    }
}

/// Actions that author a rectangular frame before selecting objects.
pub fn needs_frame(kind: Kind) -> bool {
    matches!(kind, Kind::Stretch | Kind::PolarStretch)
}

#[derive(Clone, Debug)]
pub struct Parameter {
    pub handle: Handle,
    pub id: i32,
    pub grip: Handle,
    pub grip_location: Option<DVec3>,
    pub name: String,
    pub base: DVec3,
    pub end: DVec3,
    pub linear: bool,
    pub point: bool,
    pub xy: bool,
    pub polar: bool,
    pub rotation: bool,
    pub flip: bool,
    pub reference: DVec3,
}

impl Parameter {
    pub fn is_move_target(&self) -> bool {
        self.point || self.linear || self.flip || self.rotation
    }

    pub(super) fn is_flip_target(&self) -> bool {
        self.linear || self.flip
    }

    pub fn is_action_target(&self, kind: Kind, source: i32) -> bool {
        self.id != source
            && match kind {
                Kind::Move => self.is_move_target(),
                Kind::Flip => self.is_flip_target(),
                // A Stretch carries the points of another parameter that its
                // frame holds, and that parameter's actions follow (#5344).
                Kind::Stretch => self.point || self.linear || self.flip,
                _ => false,
            }
    }
}

fn stretch_parameter_target(doc: &Document, definition: Handle, source: i32, handle: Handle) -> bool {
    all_parameters(doc, definition)
        .iter()
        .any(|p| p.handle == handle && p.is_action_target(Kind::Stretch, source))
}

/// The drawing objects among `targets` (the rest are parameters).
fn entity_targets(doc: &Document, targets: &[Handle]) -> Vec<Handle> {
    targets.iter().copied().filter(|h| doc.get_entity(*h).is_some()).collect()
}

/// One binding per parameter `targets` names: the points of it (0 = base,
/// 1 = end) that the Stretch frame holds.
fn stretch_parameter_codes(
    doc: &Document,
    definition: Handle,
    source: i32,
    action: &BlockStretchAction,
    targets: &[Handle],
) -> Vec<document::objects::BlockStretchCode> {
    all_parameters(doc, definition)
        .into_iter()
        .filter(|q| targets.contains(&q.handle) && q.is_action_target(Kind::Stretch, source))
        .filter_map(|q| {
            let indexes: Vec<i32> = [(0, q.base), (1, q.end)]
                .into_iter()
                .filter(|(_, at)| stretch::frame_holds(action, *at))
                .map(|(index, _)| index)
                .collect();
            (!indexes.is_empty()).then_some(document::objects::BlockStretchCode {
                code: q.id,
                indexes,
            })
        })
        .collect()
}

fn flip_parameter_target(doc: &Document, definition: Handle, source: i32, handle: Handle) -> bool {
    all_parameters(doc, definition)
        .iter()
        .any(|p| p.handle == handle && p.is_action_target(Kind::Flip, source))
}

pub fn v(p: Vector3) -> DVec3 {
    DVec3::new(p.x, p.y, p.z)
}
pub fn native(p: DVec3) -> Vector3 {
    Vector3::new(p.x, p.y, p.z)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Point(DVec3),
    Frame { base: DVec3, end: DVec3 },
    Flip(bool),
}
impl Value {
    pub fn map_points(self, map: impl Fn(DVec3) -> DVec3) -> Self {
        match self {
            Self::Point(point) => Self::Point(map(point)),
            Self::Frame { base, end } => Self::Frame {
                base: map(base),
                end: map(end),
            },
            state => state,
        }
    }
}

pub fn all_parameters(doc: &Document, definition: Handle) -> Vec<Parameter> {
    let mut result = parameters(doc, definition, Kind::Move);
    result.extend(parameters(doc, definition, Kind::Rotate));
    result.extend(parameters(doc, definition, Kind::Flip));
    result.sort_by_key(|p| p.id);
    result
}

/// The listing reader over every parameter kind.
pub fn all_listed_parameters(doc: &Document, definition: Handle) -> Vec<Parameter> {
    let mut result = listed_parameters(doc, definition, Kind::Move);
    result.extend(listed_parameters(doc, definition, Kind::Rotate));
    result.extend(listed_parameters(doc, definition, Kind::Flip));
    result.sort_by_key(|p| p.id);
    result
}

fn constraint_parameter_expression(doc: &Document, handle: Handle) -> Option<&str> {
    let ObjectType::DynamicBlock(object) = doc.objects.get(&handle)? else {
        return None;
    };
    match &object.data {
        DynamicBlockData::LinearConstraintParameter(p)
        | DynamicBlockData::HorizontalConstraintParameter(p)
        | DynamicBlockData::VerticalConstraintParameter(p)
        | DynamicBlockData::AlignedConstraintParameter(p) => Some(&p.expression_name),
        _ => None,
    }
}

fn solve_block_constraint_parameters(
    baseline: &Document,
    definition: Handle,
    staged: &Document,
    bases: Option<&std::collections::BTreeMap<Handle, DVec3>>,
) -> Result<std::collections::HashMap<Handle, EntityType>, &'static str> {
    let params = all_parameters(baseline, definition);
    let mut updates = Vec::new();
    for q in &params {
        let Some(name) = constraint_parameter_expression(baseline, q.handle) else {
            continue;
        };
        if name.trim().is_empty() {
            continue;
        }
        let base = bases
            .and_then(|map| map.get(&q.handle))
            .copied()
            .unwrap_or(q.base);
        let end = current(staged, q);
        let length = end.distance(base);
        if length.is_finite() && length > 1e-9 {
            updates.push((name.to_owned(), length));
        }
    }
    if updates.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let mut drawing_params = super::named_parameters::ParameterTable::default();
    let Some(mut set) = super::dwg_native_constraints::native_constraint_set(
        baseline,
        definition,
        &mut drawing_params,
    ) else {
        return Ok(std::collections::HashMap::new());
    };
    if set.constraints.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    for (name, value) in &updates {
        let _ = set.local_parameters.set(name, &format!("{value:.12}"));
    }
    let view: Vec<_> = set.constraints.iter().collect();
    let empty = std::collections::HashMap::new();
    let Some(solved) = super::parametric_solve::solve_scope(&super::parametric_solve::SolveRequest {
        document: baseline,
        drawing_params: &drawing_params,
        local_parameters: &set.local_parameters,
        constraints: &view,
        driven_refs: &[],
        retain_size: false,
        retain_lengths: false,
        retained_before: &empty,
        initial_fixed_refs: &[],
        originals: &empty,
        diagnostics: false,
    }) else {
        return Ok(std::collections::HashMap::new());
    };
    Ok(solved.entities.into_iter().collect())
}

/// Resolve native action association for runtime grip interaction.
pub fn has_action(doc: &Document, definition: Handle, parameter: Handle) -> bool {
    if constraint_parameter_expression(doc, parameter).is_some() {
        return true;
    }
    let Some(p) = all_parameters(doc, definition)
        .into_iter()
        .find(|p| p.handle == parameter)
    else {
        return false;
    };
    actions(doc, definition)
        .iter()
        .any(|(_, _, _, node)| *node == p.id)
}

pub fn compatible(p: &Parameter, kind: Kind) -> bool {
    match kind {
        Kind::Move => !p.rotation && !p.flip,
        Kind::Stretch => !p.rotation && !p.flip,
        Kind::PolarStretch => p.polar,
        Kind::Scale => !p.rotation && !p.flip && !p.point && !p.xy,
        Kind::Rotate => p.rotation,
        Kind::Flip => p.flip,
        Kind::Array => !p.rotation && !p.flip && !p.point,
    }
}

fn flip_component(doc: &Document, p: &Parameter) -> Result<Handle, &'static str> {
    let Some(ObjectType::DynamicBlock(o)) = doc.objects.get(&p.handle) else {
        return Err("Missing Flip parameter.");
    };
    let state_id = match doc.objects.get(&p.grip) {
        Some(ObjectType::DynamicBlock(grip)) => match &grip.data {
            DynamicBlockData::FlipGrip(grip) => Some(grip.combined_state),
            _ => return Err("Missing Flip grip."),
        },
        _ => None,
    };
    let candidates = doc
        .objects
        .iter()
        .filter_map(|(h, x)| match x {
            ObjectType::DynamicBlock(x) if x.owner == o.owner => match &x.data {
                DynamicBlockData::GripLocationComponent(c)
                    if c.grip_type == p.id
                        && state_id.is_none_or(|id| c.eval.node_id == id)
                        && c.expression == "UpdatedFlip" =>
                {
                    Some(*h)
                }
                _ => None,
            },
            _ => None,
        })
        .collect::<Vec<_>>();
    if candidates.len() != 1 {
        return Err("The Flip state binding is unavailable.");
    }
    Ok(candidates[0])
}

pub fn value(doc: &Document, p: &Parameter) -> Result<Value, &'static str> {
    if !p.flip {
        return Ok(Value::Point(current(doc, p)));
    }
    let h = flip_component(doc, p)?;
    let ObjectType::DynamicBlock(o) = &doc.objects[&h] else {
        unreachable!()
    };
    let DynamicBlockData::GripLocationComponent(c) = &o.data else {
        unreachable!()
    };
    match c.eval.value {
        BlockEvalValue::Short(0) => Ok(Value::Flip(false)),
        BlockEvalValue::Short(1) => Ok(Value::Flip(true)),
        _ => Err("The Flip state is not zero or one."),
    }
}

pub fn set_value(
    doc: &mut Document,
    p: &Parameter,
    value: Value,
) -> Result<(), &'static str> {
    if let Value::Flip(state) = value {
        if !p.flip {
            return Err("Select a Flip parameter.");
        }
        let h = flip_component(doc, p)?;
        let Some(ObjectType::DynamicBlock(o)) = doc.objects.get_mut(&h) else {
            unreachable!()
        };
        let DynamicBlockData::GripLocationComponent(c) = &mut o.data else {
            unreachable!()
        };
        c.eval.value = BlockEvalValue::Short(i16::from(state));
        return Ok(());
    }
    let Value::Point(position) = value else {
        return Err("Evaluate complete parameter frames in a reference context.");
    };
    if !position.is_finite() {
        return Err("Specify a finite parameter position.");
    }
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get_mut(&p.handle) else {
        return Err("Missing parameter.");
    };
    let eval = match &mut object.data {
        DynamicBlockData::PointParameter(p) => &mut p.parameter.parameter.element.eval,
        DynamicBlockData::LinearParameter(p) => &mut p.parameter.parameter.element.eval,
        DynamicBlockData::LinearConstraintParameter(p)
        | DynamicBlockData::HorizontalConstraintParameter(p)
        | DynamicBlockData::VerticalConstraintParameter(p)
        | DynamicBlockData::AlignedConstraintParameter(p) => {
            &mut p.constraint.parameter.parameter.element.eval
        }
        DynamicBlockData::PolarParameter(p) => &mut p.parameter.parameter.element.eval,
        DynamicBlockData::XYParameter(p) => &mut p.parameter.parameter.element.eval,
        DynamicBlockData::RotationParameter(p) => &mut p.parameter.parameter.element.eval,
        _ => return Err("Unsupported parameter."),
    };
    // Scratch evaluation output belongs to the parameter, not its display grip.
    // Evaluated definitions are temporary; saved INSERT values use AppDataCache.
    eval.value_code = 10;
    eval.value = BlockEvalValue::Point([position.x, position.y]);
    Ok(())
}

pub fn grip_position(p: &Parameter, value: Value) -> DVec3 {
    match value {
        Value::Point(at) | Value::Frame { end: at, .. } => at + grip_offset(p),
        Value::Flip(_) => p.grip_location.unwrap_or(p.reference),
    }
}

/// Native display placement is independent of the evaluated endpoint.
pub fn grip_offset(p: &Parameter) -> DVec3 {
    p.grip_location.map(|at| at - p.end).unwrap_or(DVec3::ZERO)
}

/// A Flip arrow points across its reflection line and reverses with its state.
pub fn grip_direction(p: &Parameter, value: Value) -> Option<DVec3> {
    let Value::Flip(flipped) = value else {
        return None;
    };
    let across = DVec3::Z.cross(p.end - p.base).try_normalize()?;
    Some(if flipped { -across } else { across })
}

pub fn parameters(doc: &Document, definition: Handle, kind: Kind) -> Vec<Parameter> {
    let Ok(Some(graph)) = authoring::graph(doc, definition) else {
        return vec![];
    };
    parameters_at(doc, definition, kind, graph)
}

/// The same parameters for a reader that only lists them. The graph is resolved
/// through the links that say a definition holds it, not through the checks that
/// decide whether an edit can be addressed through it, so a definition keeps
/// listing its parameters while a graph refuses an edit.
pub fn listed_parameters(doc: &Document, definition: Handle, kind: Kind) -> Vec<Parameter> {
    let Some(graph) = authoring::listed_graph(doc, definition) else {
        return vec![];
    };
    parameters_at(doc, definition, kind, graph)
}

/// The evaluation node of the grip that edits `p`. None when the parameter's
/// own object is gone or is of another kind.
fn grip_node(doc: &Document, definition: Handle, p: &Parameter) -> Option<i32> {
    let node = if p.rotation || p.flip {
        let Some(ObjectType::DynamicBlock(o)) = doc.objects.get(&p.handle) else {
            return None;
        };
        match &o.data {
            DynamicBlockData::RotationParameter(p) => p.parameter.property_states[1],
            DynamicBlockData::FlipParameter(p) => p.flags_96,
            _ => return None,
        }
    } else if p.point {
        let points = super::block_point_parameter::parameters(doc, definition);
        let (_, point) = points.into_iter().find(|(h, _)| *h == p.handle)?;
        point.parameter.property_count
    } else {
        let distances = super::block_distance_parameter::parameters(doc, definition);
        let distance = distances.into_iter().find(|q| q.handle == p.handle)?;
        distance
            .native
            .properties[2]
            .connections
            .first()
            .map(|c| c.code)
            .unwrap_or(-1)
    };
    Some(node)
}

fn parameters_at(doc: &Document, definition: Handle, kind: Kind, graph: Handle) -> Vec<Parameter> {
    let mut result = vec![];
    for (handle, p) in super::block_point_parameter::parameters(doc, definition) {
        if matches!(kind, Kind::Move | Kind::Stretch) {
            result.push(Parameter {
                handle,
                id: p.parameter.parameter.element.eval.node_id,
                grip: Handle::NULL,
                grip_location: None,
                name: p.position_name.clone(),
                base: v(p.parameter.definition_point),
                end: v(p.parameter.definition_point),
                linear: false,
                point: true,
                xy: false,
                polar: false,
                rotation: false,
                flip: false,
                reference: DVec3::ZERO,
            });
        }
    }
    for p in super::block_distance_parameter::parameters(doc, definition) {
        if matches!(kind, Kind::Rotate | Kind::Flip) {
            continue;
        }
        let polar = p.kind == super::block_distance_parameter::Kind::Polar;
        let xy = p.kind == super::block_distance_parameter::Kind::XY;
        if kind == Kind::Scale && xy {
            continue;
        }
        if kind == Kind::PolarStretch && !polar {
            continue;
        }
        result.push(Parameter {
            handle: p.handle,
            id: p.native.parameter.element.eval.node_id,
            grip: Handle::NULL,
            grip_location: None,
            name: p.labels.first().cloned().unwrap_or_default(),
            base: v(p.native.definition_base_point),
            end: v(p.native.definition_end_point),
            linear: p.kind == super::block_distance_parameter::Kind::Linear,
            point: false,
            xy,
            polar,
            rotation: false,
            flip: false,
            reference: DVec3::ZERO,
        });
    }
    for p in super::block_orientation_parameter::parameters(doc, definition) {
        use super::block_orientation_parameter::Kind as O;
        if !matches!(
            (kind, p.kind),
            (Kind::Rotate, O::Rotation) | (Kind::Flip, O::Flip)
        ) {
            continue;
        }
        result.push(Parameter {
            handle: p.handle,
            id: p.native.parameter.element.eval.node_id,
            grip: Handle::NULL,
            grip_location: None,
            name: p.label,
            base: v(p.native.definition_base_point),
            end: v(p.native.definition_end_point),
            linear: false,
            point: false,
            xy: false,
            polar: false,
            rotation: kind == Kind::Rotate,
            flip: kind == Kind::Flip,
            reference: v(p.reference),
        });
    }
    // Resolve the actual linked grip, rather than assuming expression IDs are contiguous.
    result.retain_mut(|p| {
        let Some(grip_id) = grip_node(doc, definition, p) else {
            return false;
        };
        let grips = doc
            .objects
            .iter()
            .filter_map(|(h, o)| {
                let ObjectType::DynamicBlock(o) = o else {
                    return None;
                };
                if o.owner != graph {
                    return None;
                }
                let grip = match &o.data {
                    DynamicBlockData::XYGrip(g)
                    | DynamicBlockData::PolarGrip(g)
                    | DynamicBlockData::RotationGrip(g) => g,
                    DynamicBlockData::FlipGrip(g) => &g.grip,
                    DynamicBlockData::LinearGrip(g) => &g.grip,
                    _ => return None,
                };
                (grip.element.eval.node_id == grip_id).then_some(*h)
            })
            .collect::<Vec<_>>();
        if grips.len() > 1
            || (grips.is_empty() && grip_id > 0)
            || !p.base.is_finite()
            || !p.end.is_finite()
            || (!p.point && (p.end.distance(p.base) < 1e-9 || !p.end.distance(p.base).is_finite()))
        {
            return false;
        }
        p.grip = grips.first().copied().unwrap_or(Handle::NULL);
        p.grip_location = doc.objects.get(&p.grip).and_then(|object| {
            let ObjectType::DynamicBlock(object) = object else {
                return None;
            };
            match &object.data {
                DynamicBlockData::LinearGrip(g) => Some(v(g.grip.location)),
                DynamicBlockData::FlipGrip(g) => Some(v(g.grip.location)),
                DynamicBlockData::XYGrip(g)
                | DynamicBlockData::PolarGrip(g)
                | DynamicBlockData::RotationGrip(g) => Some(v(g.location)),
                _ => None,
            }
        });
        if p.flip {
            if let Some(ObjectType::DynamicBlock(o)) = doc.objects.get(&p.grip) {
                if let DynamicBlockData::FlipGrip(g) = &o.data {
                    let at = v(g.grip.location);
                    if at.distance(p.base) > 1e-8 {
                        p.reference = at;
                    }
                }
            }
            if p.reference.distance(p.base) < 1e-8 {
                p.reference = p.end;
            }
        }
        true
    });
    result.sort_by_key(|p| p.id);
    result
}

pub fn supported_for(kind: Kind, e: &EntityType) -> bool {
    supported(e)
        || (needs_frame(kind)
            && matches!(
                e,
                EntityType::Spline(_)
                    | EntityType::Polyline3D(_)
                    | EntityType::MLine(_)
                    | EntityType::Face3D(_)
                    | EntityType::Mesh(_)
                    | EntityType::PolygonMesh(_)
                    | EntityType::PolyfaceMesh(_)
                    | EntityType::Ray(_)
                    | EntityType::Solid3D(_)
                    | EntityType::Region(_)
                    | EntityType::Helix(_)
                    | EntityType::RasterImage(_)
                    | EntityType::Shape(_)
                    | EntityType::Tolerance(_)
                    | EntityType::Table(_)
                    | EntityType::Underlay(_)
                    | EntityType::Ole2Frame(_)
                    | EntityType::XLine(_)
            ))
}

pub fn supported(e: &EntityType) -> bool {
    let in_xy = |normal: Vector3| normal.x == 0. && normal.y == 0. && normal.z == 1.;
    match e {
        EntityType::Polyline2D(p) => return in_xy(p.normal),
        EntityType::Solid(s) => return in_xy(s.normal),
        EntityType::Insert(i) => return in_xy(i.normal),
        // A flat spline in the XY plane; its stored normal is often unset.
        EntityType::Spline(s) => {
            let mut z = s.control_points.iter().chain(&s.fit_points).map(|p| p.z);
            let first = z.next();
            return first.is_some_and(|f| z.all(|z| z == f));
        }
        _ => {}
    }
    matches!(
        e,
        EntityType::Line(_)
            | EntityType::Circle(_)
            | EntityType::Arc(_)
            | EntityType::LwPolyline(_)
            | EntityType::Ellipse(_)
            | EntityType::Point(_)
            | EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::Wipeout(_)
            | EntityType::Hatch(_)
            | EntityType::Dimension(_)
            | EntityType::Leader(_)
            | EntityType::MultiLeader(_)
    )
}
#[cfg(any(test, feature = "test-hooks"))]
pub fn create(
    doc: &mut Document,
    definition: Handle,
    kind: Kind,
    parameter: Handle,
    targets: &[Handle],
    location: DVec3,
) -> Result<Handle, &'static str> {
    create_with_frame_points(
        doc,
        definition,
        kind,
        parameter,
        None,
        targets,
        ActionPlace { location, frame: None, array_offsets: None },
    )
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn create_array(
    doc: &mut Document,
    definition: Handle,
    parameter: Handle,
    targets: &[Handle],
    location: DVec3,
    column_offset: f64,
    row_offset: f64,
) -> Result<Handle, &'static str> {
    create_with_frame_points(
        doc,
        definition,
        Kind::Array,
        parameter,
        None,
        targets,
        ActionPlace { location, frame: None, array_offsets: Some((column_offset, row_offset)) },
    )
}

/// What an action is called: its kind on its own, and once that name is taken
/// in this definition the lowest number above 1 still free. The name is what
/// the Actions tab lists and what a chain names an action by, so it has to read
/// as the action the operator made, not as a slot in the evaluation graph.
fn next_action_name(doc: &Document, definition: Handle, kind: Kind) -> String {
    let kind = kind.name();
    let taken = actions(doc, definition)
        .into_iter()
        .map(|(_, action, _, _)| action.element.name.clone())
        .collect::<Vec<_>>();
    let mut name = kind.to_string();
    let mut number = 1;
    while taken.iter().any(|old| old.eq_ignore_ascii_case(&name)) {
        number += 1;
        name = format!("{kind}{number}");
    }
    name
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn create_with_frame(
    doc: &mut Document,
    definition: Handle,
    kind: Kind,
    parameter: Handle,
    targets: &[Handle],
    location: DVec3,
    frame: Option<[DVec3; 2]>,
) -> Result<Handle, &'static str> {
    create_with_frame_points(
        doc,
        definition,
        kind,
        parameter,
        None,
        targets,
        ActionPlace {
            location,
            frame: frame.as_ref().map(|points| points.as_slice()),
            array_offsets: None,
        },
    )
}

/// Whether an action of `kind` on parameter `id` can take `target`: a member
/// of the definition the action supports, or a parameter it can carry.
fn accepts_target(
    doc: &Document,
    definition: Handle,
    members: &[Handle],
    (kind, id): (Kind, i32),
    target: Handle,
) -> bool {
    if let Some(entity) = doc.get_entity(target) {
        members.contains(&target)
            && supported_for(kind, entity)
            && entity.common().owner_handle == definition
    } else {
        match kind {
            Kind::Move => chains::frame_target(doc, definition, id, target).is_some(),
            Kind::Flip => flip_parameter_target(doc, definition, id, target),
            Kind::Stretch => stretch_parameter_target(doc, definition, id, target),
            _ => false,
        }
    }
}

/// The points of an action frame and what each target has inside it.
type FrameBinding = (Vec<Vector2>, Vec<BlockStretchHandle>);

/// Bind the targets of a new Stretch or Polar Stretch action to its frame.
/// Actions of other kinds have none.
fn bind_new_frame(
    doc: &Document,
    kind: Kind,
    p: &Parameter,
    location: DVec3,
    targets: &[Handle],
    frame: Option<&[DVec3]>,
) -> Result<Option<FrameBinding>, &'static str> {
    match kind {
        Kind::Stretch => {
            if (location.z - p.end.z).abs() > 1e-8 {
                return Err("Place the Stretch marker in the parameter's XY plane.");
            }
            stretch::bind_frame(
                doc,
                &entity_targets(doc, targets),
                frame.ok_or("Specify a stretch frame before selecting objects.")?,
                p.end.z,
            )
            .map(Some)
        }
        Kind::PolarStretch => {
            if (location.z - p.end.z).abs() > 1e-8 {
                return Err("Place the Polar Stretch marker in the parameter's XY plane.");
            }
            stretch::bind_frame(
                doc,
                targets,
                frame.ok_or("Specify a Polar Stretch frame before selecting objects.")?,
                p.end.z,
            )
            .map(Some)
        }
        _ => Ok(None),
    }
}

/// The object names of an action kind: in the interchange file and as a class.
fn action_class(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Move => ("BLOCKMOVEACTION", "AcDbBlockMoveAction"),
        Kind::Scale => ("BLOCKSCALEACTION", "AcDbBlockScaleAction"),
        Kind::Rotate => ("BLOCKROTATEACTION", "AcDbBlockRotateAction"),
        Kind::Flip => ("BLOCKFLIPACTION", "AcDbBlockFlipAction"),
        Kind::Stretch => ("BLOCKSTRETCHACTION", "AcDbBlockStretchAction"),
        Kind::PolarStretch => ("BLOCKPOLARSTRETCHACTION", "AcDbBlockPolarStretchAction"),
        Kind::Array => ("BLOCKARRAYACTION", "AcDbBlockArrayAction"),
    }
}

/// What a new action does to its targets, besides the record it shares with
/// every other kind.
struct NewAction<'a> {
    kind: Kind,
    parameter: &'a Parameter,
    xy_key_point: Option<XyKeyPoint>,
    /// Column and row offset of an Array action.
    offsets: (f64, f64),
    binding: Option<FrameBinding>,
    targets: &'a [Handle],
}

impl NewAction<'_> {
    /// The stored object of the action.
    fn data(
        self,
        doc: &Document,
        definition: Handle,
        action: BlockAction,
    ) -> Result<DynamicBlockData, &'static str> {
        let p = self.parameter;
        let connection = |name: &str| BlockConnection {
            code: p.id,
            name: name.into(),
        };
        Ok(match self.kind {
            Kind::Array => DynamicBlockData::ArrayAction(Box::new(BlockArrayAction {
                action,
                connections: [
                    connection("Base"),
                    connection("End"),
                    connection("UpdatedBase"),
                    connection("UpdatedEnd"),
                ],
                column_offset: self.offsets.0,
                row_offset: self.offsets.1,
            })),
            Kind::Stretch => {
                let (points, handles) = self
                    .binding
                    .ok_or("Specify a stretch frame before selecting objects.")?;
                let mut stretch = BlockStretchAction {
                    action,
                    connections: move_connections(p, self.xy_key_point),
                    points,
                    handles,
                    codes: vec![],
                    offsets: BlockActionOffsets {
                        distance_multiplier: 1.,
                        angle_offset: 0.,
                        flags: 0,
                    },
                };
                stretch.codes = stretch_parameter_codes(doc, definition, p.id, &stretch, self.targets);
                DynamicBlockData::StretchAction(Box::new(stretch))
            }
            Kind::PolarStretch => {
                let (points, bindings) = self
                    .binding
                    .ok_or("Specify a Polar Stretch frame before selecting objects.")?;
                DynamicBlockData::PolarStretchAction(Box::new(BlockPolarStretchAction {
                    action,
                    connections: polar_connections(p, self.xy_key_point),
                    points,
                    handles: vec![],
                    bindings,
                    codes: vec![],
                    distance_multiplier: 1.,
                    angle_offset: 0.,
                    extra: vec![],
                }))
            }
            Kind::Move => DynamicBlockData::MoveAction(Box::new(BlockMoveAction {
                action,
                connections: move_connections(p, self.xy_key_point),
                offsets: BlockActionOffsets {
                    distance_multiplier: 1.,
                    angle_offset: 0.,
                    flags: 0,
                },
            })),
            Kind::Flip => DynamicBlockData::FlipAction(Box::new(BlockFlipAction {
                action,
                connections: [
                    connection("Flip"),
                    connection("UpdatedFlip"),
                    connection("UpdatedBase"),
                    connection("UpdatedEnd"),
                ],
            })),
            Kind::Rotate => DynamicBlockData::RotateAction(Box::new(BlockBasePointAction {
                action: BlockActionWithBasePoint {
                    action,
                    offset: Vector3::ZERO,
                    connections: vec![connection("UpdatedBaseX"), connection("UpdatedBaseY")],
                    dependent: true,
                    base_point: Vector3::ZERO,
                },
                connections: vec![connection("AngleDelta")],
                dwg_tail_byte: 0,
            })),
            Kind::Scale => DynamicBlockData::ScaleAction(Box::new(BlockBasePointAction {
                action: BlockActionWithBasePoint {
                    action,
                    offset: Vector3::ZERO,
                    connections: vec![connection("UpdatedBaseX"), connection("UpdatedBaseY")],
                    dependent: true,
                    base_point: Vector3::ZERO,
                },
                connections: vec![
                    connection("Scale"),
                    connection("XScale"),
                    connection("YScale"),
                ],
                dwg_tail_byte: 0,
            })),
        })
    }
}

/// Where a new action stands, the frame it acts on and the offsets of an
/// Array action's rows and columns.
#[derive(Clone, Copy)]
pub struct ActionPlace<'a> {
    pub location: DVec3,
    pub frame: Option<&'a [DVec3]>,
    pub array_offsets: Option<(f64, f64)>,
}

pub fn create_with_frame_points(
    doc: &mut Document,
    definition: Handle,
    kind: Kind,
    parameter: Handle,
    xy_key_point: Option<XyKeyPoint>,
    targets: &[Handle],
    place: ActionPlace<'_>,
) -> Result<Handle, &'static str> {
    let ActionPlace { location, frame, array_offsets } = place;
    if !location.is_finite() {
        return Err("Specify a finite action location.");
    }
    let p = parameters(doc, definition, kind)
        .into_iter()
        .find(|p| p.handle == parameter)
        .ok_or("Select a compatible parameter belonging to this block.")?;
    if xy_key_point.is_some_and(|point| {
        !matches!(kind, Kind::Move | Kind::Stretch | Kind::PolarStretch)
            || (p.xy
                && !matches!(
                    point,
                    XyKeyPoint::Base | XyKeyPoint::X | XyKeyPoint::Y | XyKeyPoint::End
                ))
            || (!p.xy && !matches!(point, XyKeyPoint::Base | XyKeyPoint::End))
    }) {
        return Err("Action key points are not compatible with this parameter.");
    }
    if targets.is_empty() {
        return Err("Select at least one object for the action.");
    }
    let members = &doc
        .block_records
        .iter()
        .find(|b| b.handle == definition)
        .ok_or("The block definition is unavailable.")?
        .entity_handles;
    if !targets
        .iter()
        .all(|h| accepts_target(doc, definition, members, (kind, p.id), *h))
    {
        return Err(if matches!(kind, Kind::Move | Kind::Flip | Kind::Stretch) {
            "Select supported targets belonging to this block."
        } else {
            "Select lines, lightweight polylines, arcs, circles, ellipses, points or text belonging to this block."
        });
    }
    let offsets = if kind == Kind::Array {
        let (col, row) = array_offsets.unwrap_or((1.0, 1.0));
        if col <= 1e-6 || !col.is_finite() {
            return Err("Specify a positive column offset.");
        }
        if p.xy && (row <= 1e-6 || !row.is_finite()) {
            return Err("Specify a positive row offset.");
        }
        (col, row)
    } else {
        (0.0, 0.0)
    };
    let binding = bind_new_frame(doc, kind, &p, location, targets, frame)?;
    let mut staged = doc.clone();
    let (graph, slots) = authoring::prepare(&mut staged, definition)?;
    let (dxf, cpp) = action_class(kind);
    register_classes(&mut staged, &[(dxf, cpp, 55)]);
    let handle = staged.allocate_handle();
    let flip_links = kind == Kind::Flip && targets.iter().any(|h| doc.get_entity(*h).is_none());
    let mut dependencies = if flip_links {
        flip_graph::authored_dependencies(doc, definition, p.id, targets, &[])?
    } else {
        targets.to_vec()
    };
    dependencies.sort();
    dependencies.dedup();
    let action = BlockAction {
        element: BlockElement {
            eval: expression(slots.eval, NO_VALUE, BlockEvalValue::None),
            name: next_action_name(&staged, definition, kind),
            major: MAJOR,
            minor: MINOR,
            eed_1071: 0,
        },
        display_location: native(location),
        dependencies: dependencies.clone(),
        action_ids: vec![],
    };
    let data = NewAction {
        kind,
        parameter: &p,
        xy_key_point,
        offsets,
        binding,
        targets,
    }
    .data(doc, definition, action)?;
    staged.objects.insert(
        handle,
        ObjectType::DynamicBlock(dynamic(handle, graph, dxf, cpp, data)),
    );
    authoring::append_single(&mut staged, graph, slots, handle)?;
    authoring::graph::bind_ids(&mut staged, graph, slots.eval, &[p.id])?;
    if kind == Kind::Move {
        chains::Graph::new(&staged, definition)?;
    }
    if flip_links {
        flip_graph::validate_authored_selection(&staged, definition, handle, p.id, &dependencies)?;
    } else {
        flip_graph::preserve_authored_selection(doc, &staged, definition)?;
    }
    *doc = staged;
    Ok(handle)
}

fn move_connections(p: &Parameter, key_point: Option<XyKeyPoint>) -> [BlockConnection; 2] {
    let names = match (p.point, p.xy, key_point) {
        (true, _, _) => ["XDelta", "YDelta"],
        (_, _, Some(XyKeyPoint::Base)) => ["BaseXDelta", "BaseYDelta"],
        (_, true, Some(XyKeyPoint::X)) => ["EndXDelta", "BaseYDelta"],
        (_, true, Some(XyKeyPoint::Y)) => ["BaseXDelta", "EndYDelta"],
        (_, true, Some(XyKeyPoint::End) | None) | (_, false, _) => ["EndXDelta", "EndYDelta"],
    };
    names.map(|name| BlockConnection {
        code: p.id,
        name: name.into(),
    })
}

fn polar_connections(p: &Parameter, key_point: Option<XyKeyPoint>) -> [BlockConnection; 6] {
    let (x, y) = if key_point == Some(XyKeyPoint::Base) {
        ("BaseXDelta", "BaseYDelta")
    } else {
        ("EndXDelta", "EndYDelta")
    };
    [x, y, "Base", "End", "UpdatedBase", "UpdatedEnd"].map(|name| BlockConnection {
        code: p.id,
        name: name.into(),
    })
}

fn action_move_delta(
    parameter: &Parameter,
    current_base: DVec3,
    current_end: DVec3,
    connections: &[BlockConnection; 2],
) -> Option<DVec3> {
    if connections
        .iter()
        .any(|connection| connection.code != parameter.id)
    {
        return None;
    }
    let delta = current_end - parameter.end;
    let names = [connections[0].name.as_str(), connections[1].name.as_str()];
    if parameter.point && names == ["XDelta", "YDelta"] {
        return Some(delta);
    }
    let base_delta = current_base - parameter.base;
    match names {
        ["BaseXDelta", "BaseYDelta"] => Some(base_delta),
        ["EndXDelta", "BaseYDelta"] if parameter.xy => Some(DVec3::new(delta.x, base_delta.y, 0.)),
        ["BaseXDelta", "EndYDelta"] if parameter.xy => Some(DVec3::new(base_delta.x, delta.y, 0.)),
        ["EndXDelta", "EndYDelta"] => Some(delta),
        _ => None,
    }
}

/// Retarget an existing native action, retaining identity, graph and options.
#[cfg(any(test, feature = "test-hooks"))]
pub fn retarget(
    doc: &mut Document,
    definition: Handle,
    handle: Handle,
    targets: &[Handle],
    frame: Option<[DVec3; 2]>,
) -> Result<bool, &'static str> {
    retarget_frame_points(
        doc,
        definition,
        handle,
        targets,
        frame.as_ref().map(|points| points.as_slice()),
    )
}

/// The stretchable members of a definition with the points a Stretch frame can
/// catch. A member without such points (a table, a solid) has an empty list.
pub fn stretch_members(doc: &Document, definition: Handle) -> Vec<(Handle, Vec<DVec3>)> {
    doc.block_records
        .iter()
        .find(|record| record.handle == definition)
        .into_iter()
        .flat_map(|record| record.entity_handles.iter().copied())
        .filter_map(|handle| {
            let entity = doc.get_entity(handle)?;
            (entity.common().owner_handle == definition && supported_for(Kind::Stretch, entity))
                .then(|| (handle, stretch::control_points(entity).unwrap_or_default()))
        })
        .collect()
}

/// Which of `points` a Stretch frame holds.
pub fn frame_holds_points(frame: &[DVec3], plane: f64, points: &[DVec3]) -> Vec<bool> {
    stretch::held_by(frame, plane, points)
}

pub fn validate_frame_points(points: &[DVec3]) -> Result<(), &'static str> {
    let plane = points.first().ok_or("Specify a stretch frame.")?.z;
    stretch::native_frame(points, plane).map(|_| ())
}

/// User-editable targets, with owned Point/grip aliases represented once.
pub fn editable_action_targets(
    doc: &Document,
    definition: Handle,
    kind: Kind,
    parameter_id: i32,
    dependencies: &[Handle],
) -> Vec<Handle> {
    let mut seen = std::collections::BTreeSet::new();
    dependencies
        .iter()
        .filter_map(|handle| {
            if doc.get_entity(*handle).is_some() {
                Some(*handle)
            } else if kind == Kind::Move {
                chains::frame_target(doc, definition, parameter_id, *handle)
            } else if (kind == Kind::Flip
                && flip_parameter_target(doc, definition, parameter_id, *handle))
                || (kind == Kind::Stretch
                    && stretch_parameter_target(doc, definition, parameter_id, *handle))
            {
                Some(*handle)
            } else {
                None
            }
        })
        .filter(|handle| seen.insert(*handle))
        .collect()
}

/// Give a Flip action that carries parameters another selection. Returns
/// whether the drawing changed.
fn retarget_linked_flip(
    doc: &mut Document,
    definition: Handle,
    (handle, id): (Handle, i32),
    targets: &[Handle],
    old_targets: &[Handle],
    framed: bool,
) -> Result<bool, &'static str> {
    let dependencies =
        flip_graph::authored_dependencies(doc, definition, id, targets, old_targets)?;
    if dependencies == old_targets {
        return Ok(false);
    }
    if framed {
        return Err("Only Stretch actions have an action frame.");
    }
    let mut staged = doc.clone();
    let Some(ObjectType::DynamicBlock(object)) = staged.objects.get_mut(&handle) else {
        return Err("Select an action belonging to this block.");
    };
    targets::action_mut(&mut object.data)
        .ok_or("This action's selection cannot be edited yet.")?
        .dependencies
        .clone_from(&dependencies);
    flip_graph::validate_authored_selection(&staged, definition, handle, id, &dependencies)?;
    flip_graph::preserve_authored_selection(doc, &staged, definition)?;
    *doc = staged;
    Ok(true)
}

/// Bind a Stretch action to another selection and, when `frame` is given, to
/// another frame.
fn retarget_stretch(
    doc: &Document,
    definition: Handle,
    id: i32,
    a: &mut BlockStretchAction,
    targets: Vec<Handle>,
    old_targets: &[Handle],
    frame: Option<&[DVec3]>,
) -> Result<(), &'static str> {
    let plane = parameters(doc, definition, Kind::Stretch)
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("The Stretch parameter is unavailable.")?
        .end
        .z;
    stretch::validate_options(a)?;
    if let Some(corners) = frame {
        let (points, handles) =
            stretch::bind_frame(doc, &entity_targets(doc, &targets), corners, plane)?;
        a.points = points;
        a.handles = handles;
    } else {
        a.handles.retain(|h| targets.contains(&h.handle));
        let mut retained = a.clone();
        retained.action.dependencies.retain(|h| targets.contains(h));
        stretch::validate(doc, definition, &retained)?;
        let added = targets
            .iter()
            .copied()
            .filter(|h| !old_targets.contains(h) && doc.get_entity(*h).is_some())
            .collect::<Vec<_>>();
        a.handles
            .extend(stretch::bind_existing(doc, &added, &a.points, plane)?);
        a.handles.sort_by_key(|h| h.handle);
    }
    // The carried parameters' bindings follow the new selection and
    // frame; any other binding (a base point) stays.
    let carried: Vec<i32> = all_parameters(doc, definition)
        .into_iter()
        .filter(|q| q.is_action_target(Kind::Stretch, id))
        .map(|q| q.id)
        .collect();
    a.codes.retain(|code| !carried.contains(&code.code));
    let codes = stretch_parameter_codes(doc, definition, id, a, &targets);
    a.codes.extend(codes);
    a.action.dependencies = targets;
    Ok(())
}

/// The same for a Polar Stretch action.
fn retarget_polar_stretch(
    doc: &Document,
    definition: Handle,
    id: i32,
    a: &mut BlockPolarStretchAction,
    targets: Vec<Handle>,
    old_targets: &[Handle],
    frame: Option<&[DVec3]>,
) -> Result<(), &'static str> {
    stretch::validate_polar(doc, definition, a)?;
    let plane = parameters(doc, definition, Kind::PolarStretch)
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("The Polar Stretch parameter is unavailable.")?
        .end
        .z;
    let stretching = targets
        .iter()
        .copied()
        .filter(|handle| !a.handles.contains(handle))
        .collect::<Vec<_>>();
    if let Some(corners) = frame {
        let (points, bindings) = stretch::bind_frame(doc, &stretching, corners, plane)?;
        a.points = points;
        a.bindings = bindings;
    } else {
        a.bindings.retain(|b| stretching.contains(&b.handle));
        let added = targets
            .iter()
            .copied()
            .filter(|h| !old_targets.contains(h) && !a.handles.contains(h))
            .collect::<Vec<_>>();
        let frame = a.points.clone();
        a.bindings
            .extend(stretch::bind_existing(doc, &added, &frame, plane)?);
        a.bindings.sort_by_key(|b| b.handle);
    }
    a.handles.retain(|h| targets.contains(h));
    a.action.dependencies = targets;
    Ok(())
}

pub fn retarget_frame_points(
    doc: &mut Document,
    definition: Handle,
    handle: Handle,
    targets: &[Handle],
    frame: Option<&[DVec3]>,
) -> Result<bool, &'static str> {
    let (_, action, kind, id) = actions(doc, definition)
        .into_iter()
        .find(|(h, _, _, _)| *h == handle)
        .ok_or("Select an action belonging to this block.")?;
    let mut targets = targets
        .iter()
        .map(|handle| {
            if kind == Kind::Move {
                chains::frame_target(doc, definition, id, *handle).unwrap_or(*handle)
            } else {
                *handle
            }
        })
        .collect::<Vec<_>>();
    targets.sort();
    targets.dedup();
    if targets.is_empty() {
        return Err("An action needs at least one target.");
    }
    let members = &doc
        .block_records
        .iter()
        .find(|b| b.handle == definition)
        .ok_or("The definition is unavailable.")?
        .entity_handles;
    if !targets
        .iter()
        .all(|h| accepts_target(doc, definition, members, (kind, id), *h))
    {
        return Err("Select supported targets belonging to this block.");
    }
    let old_targets = action.dependencies.clone();
    let flip_links = kind == Kind::Flip
        && targets.iter().chain(&old_targets).any(|h| {
            doc.get_entity(*h).is_none() && flip_parameter_target(doc, definition, id, *h)
        });
    if flip_links {
        return retarget_linked_flip(
            doc,
            definition,
            (handle, id),
            &targets,
            &old_targets,
            frame.is_some(),
        );
    }
    let old_geometry = targets::geometry(doc, definition, kind, id, &old_targets)?;
    let bookkeeping = old_targets
        .iter()
        .copied()
        .filter(|handle| {
            !old_geometry.contains(handle)
                && (kind != Kind::Move
                    || chains::frame_target(doc, definition, id, *handle).is_none())
        })
        .collect::<Vec<_>>();
    let requested_targets = targets.clone();
    let mut staged = doc.clone();
    let Some(ObjectType::DynamicBlock(o)) = staged.objects.get_mut(&handle) else {
        return Err("Select an action belonging to this block.");
    };
    match &mut o.data {
        DynamicBlockData::StretchAction(a) => {
            retarget_stretch(doc, definition, id, a, targets, &old_targets, frame)?;
        }
        DynamicBlockData::PolarStretchAction(a) => {
            retarget_polar_stretch(doc, definition, id, a, targets, &old_targets, frame)?;
        }
        DynamicBlockData::MoveAction(a) => a.action.dependencies = targets,
        DynamicBlockData::FlipAction(a) => a.action.dependencies = targets,
        DynamicBlockData::ScaleAction(a) | DynamicBlockData::RotateAction(a) => {
            a.action.action.dependencies = targets
        }
        DynamicBlockData::ArrayAction(a) => a.action.dependencies = targets,
        _ => return Err("This action's selection cannot be edited yet."),
    }
    if !bookkeeping.is_empty() || kind == Kind::Move {
        let action = targets::action_mut(&mut o.data)
            .ok_or("This action's selection cannot be edited yet.")?;
        action.dependencies = old_targets
            .iter()
            .copied()
            .filter(|handle| {
                bookkeeping.contains(handle)
                    || requested_targets.contains(handle)
                    || (kind == Kind::Move
                        && chains::frame_target(doc, definition, id, *handle)
                            .is_some_and(|point| requested_targets.contains(&point)))
            })
            .collect();
        for handle in requested_targets {
            let already_present = action.dependencies.iter().any(|existing| {
                *existing == handle
                    || (kind == Kind::Move
                        && chains::frame_target(doc, definition, id, *existing) == Some(handle))
            });
            if !already_present {
                action.dependencies.push(handle);
            }
        }
    }
    if frame.is_some() && !needs_frame(kind) {
        return Err("Only Stretch actions have an action frame.");
    }
    if kind == Kind::Move {
        chains::Graph::new(&staged, definition)?;
    }
    if staged == *doc {
        return Ok(false);
    }
    flip_graph::preserve_authored_selection(doc, &staged, definition)?;
    *doc = staged;
    Ok(true)
}

pub fn actions(
    doc: &Document,
    definition: Handle,
) -> Vec<(Handle, &BlockAction, Kind, i32)> {
    let Ok(Some(graph)) = authoring::graph(doc, definition) else {
        return vec![];
    };
    let ObjectType::DynamicBlock(o) = &doc.objects[&graph] else {
        return vec![];
    };
    let DynamicBlockData::EvaluationGraph(g) = &o.data else {
        return vec![];
    };
    g.nodes
        .iter()
        .filter_map(|n| {
            let ObjectType::DynamicBlock(o) = doc.objects.get(&n.expression)? else {
                return None;
            };
            if o.owner != graph {
                return None;
            }
            match &o.data {
                DynamicBlockData::MoveAction(a) => {
                    Some((o.handle, &a.action, Kind::Move, a.connections[0].code))
                }
                DynamicBlockData::StretchAction(a) => {
                    Some((o.handle, &a.action, Kind::Stretch, a.connections[0].code))
                }
                DynamicBlockData::PolarStretchAction(a) => Some((
                    o.handle,
                    &a.action,
                    Kind::PolarStretch,
                    a.connections[0].code,
                )),
                DynamicBlockData::FlipAction(a) => {
                    Some((o.handle, &a.action, Kind::Flip, a.connections[0].code))
                }
                DynamicBlockData::RotateAction(a) => a
                    .connections
                    .first()
                    .map(|c| (o.handle, &a.action.action, Kind::Rotate, c.code)),
                DynamicBlockData::ScaleAction(a) => a
                    .connections
                    .first()
                    .map(|c| (o.handle, &a.action.action, Kind::Scale, c.code)),
                DynamicBlockData::ArrayAction(a) => a
                    .connections
                    .first()
                    .map(|c| (o.handle, &a.action, Kind::Array, c.code)),
                _ => None,
            }
        })
        .collect()
}

pub fn action_node_id(doc: &Document, action_handle: Handle) -> Option<i32> {
    let ObjectType::DynamicBlock(object) = doc.objects.get(&action_handle)? else {
        return None;
    };
    match &object.data {
        DynamicBlockData::MoveAction(a) => Some(a.action.element.eval.node_id),
        DynamicBlockData::StretchAction(a) => Some(a.action.element.eval.node_id),
        DynamicBlockData::PolarStretchAction(a) => Some(a.action.element.eval.node_id),
        DynamicBlockData::FlipAction(a) => Some(a.action.element.eval.node_id),
        DynamicBlockData::RotateAction(a) => Some(a.action.action.element.eval.node_id),
        DynamicBlockData::ScaleAction(a) => Some(a.action.action.element.eval.node_id),
        DynamicBlockData::ArrayAction(a) => Some(a.action.element.eval.node_id),
        _ => None,
    }
}

/// Drop erased objects from action targets without replacing graph nodes.
pub fn prune_erased_targets(doc: &mut Document, definition: Handle) {
    let mut live = authoring::members(doc, definition)
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    if let Ok(Some(graph)) = authoring::graph(doc, definition) {
        live.extend(
            doc.objects
                .iter()
                .filter_map(|(handle, object)| match object {
                    ObjectType::DynamicBlock(object) if object.owner == graph => Some(*handle),
                    _ => None,
                }),
        );
    }
    let handles = actions(doc, definition)
        .into_iter()
        .map(|(h, _, _, _)| h)
        .collect::<Vec<_>>();
    for h in handles {
        let Some(ObjectType::DynamicBlock(o)) = doc.objects.get_mut(&h) else {
            continue;
        };
        let action = match &mut o.data {
            DynamicBlockData::MoveAction(a) => &mut a.action,
            DynamicBlockData::FlipAction(a) => &mut a.action,
            DynamicBlockData::ArrayAction(a) => &mut a.action,
            DynamicBlockData::StretchAction(a) => {
                a.handles.retain(|b| live.contains(&b.handle));
                &mut a.action
            }
            DynamicBlockData::PolarStretchAction(a) => {
                a.handles.retain(|h| live.contains(h));
                a.bindings.retain(|b| live.contains(&b.handle));
                &mut a.action
            }
            DynamicBlockData::ScaleAction(a) | DynamicBlockData::RotateAction(a) => {
                &mut a.action.action
            }
            _ => continue,
        };
        action.dependencies.retain(|h| live.contains(h));
    }
}

pub fn frame_outline(doc: &Document, handle: Handle) -> Vec<Vector3> {
    let Some(ObjectType::DynamicBlock(o)) = doc.objects.get(&handle) else {
        return vec![];
    };
    let DynamicBlockData::StretchAction(a) = &o.data else {
        if let DynamicBlockData::PolarStretchAction(a) = &o.data {
            return stretch::outline(&a.points, a.action.display_location.z);
        }
        return vec![];
    };
    stretch::outline(&a.points, a.action.display_location.z)
}

pub fn reframe(doc: &mut Document, definition: Handle, t: &Transform) -> usize {
    let handles = actions(doc, definition)
        .iter()
        .map(|(h, _, _, _)| *h)
        .collect::<Vec<_>>();
    for h in &handles {
        let Some(ObjectType::DynamicBlock(o)) = doc.objects.get_mut(h) else {
            continue;
        };
        match &mut o.data {
            DynamicBlockData::MoveAction(a) => {
                a.action.display_location = t.apply(a.action.display_location)
            }
            DynamicBlockData::ArrayAction(a) => {
                a.action.display_location = t.apply(a.action.display_location)
            }
            DynamicBlockData::StretchAction(a) => {
                let plane = a.action.display_location.z;
                a.action.display_location = t.apply(a.action.display_location);
                a.points = stretch::outline(&a.points, plane)
                    .into_iter()
                    .map(|p| {
                        let p = t.apply(p);
                        document::types::Vector2::new(p.x, p.y)
                    })
                    .collect();
            }
            DynamicBlockData::PolarStretchAction(a) => {
                let plane = a.action.display_location.z;
                a.action.display_location = t.apply(a.action.display_location);
                a.points = stretch::outline(&a.points, plane)
                    .into_iter()
                    .map(|p| {
                        let p = t.apply(p);
                        document::types::Vector2::new(p.x, p.y)
                    })
                    .collect();
            }
            DynamicBlockData::FlipAction(a) => {
                a.action.display_location = t.apply(a.action.display_location)
            }

            DynamicBlockData::ScaleAction(a) | DynamicBlockData::RotateAction(a) => {
                a.action.action.display_location = t.apply(a.action.action.display_location);
                a.action.base_point = t.apply(a.action.base_point);
                a.action.offset = t.apply_rotation(a.action.offset);
            }
            _ => {}
        }
    }
    handles.len()
}

/// Keep scratch parameter output in the same coordinate frame as its definition.
pub fn reframe_value(
    eval: &mut document::objects::BlockEvalExpression,
    plane: f64,
    transform: &Transform,
) {
    if let BlockEvalValue::Point([x, y]) = eval.value {
        if matches!(eval.value_code, 10 | 11) {
            let point = transform.apply(Vector3::new(x, y, plane));
            eval.value = BlockEvalValue::Point([point.x, point.y]);
        }
    }
}

pub fn current(doc: &Document, p: &Parameter) -> DVec3 {
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get(&p.handle) else {
        return p.end;
    };
    let eval = match &object.data {
        DynamicBlockData::PointParameter(p) => &p.parameter.parameter.element.eval,
        DynamicBlockData::LinearParameter(p) => &p.parameter.parameter.element.eval,
        DynamicBlockData::LinearConstraintParameter(p)
        | DynamicBlockData::HorizontalConstraintParameter(p)
        | DynamicBlockData::VerticalConstraintParameter(p)
        | DynamicBlockData::AlignedConstraintParameter(p) => {
            &p.constraint.parameter.parameter.element.eval
        }
        DynamicBlockData::PolarParameter(p) => &p.parameter.parameter.element.eval,
        DynamicBlockData::XYParameter(p) => &p.parameter.parameter.element.eval,
        DynamicBlockData::RotationParameter(p) => &p.parameter.parameter.element.eval,
        _ => return p.end,
    };
    match eval.value {
        BlockEvalValue::Point([x, y]) if matches!(eval.value_code, 10 | 11) => {
            DVec3::new(x, y, p.end.z)
        }
        _ => p.end,
    }
}

/// Visibility can give the test INSERT an anonymous representation. Keep its
/// parallel members in sync, retaining their own handles and visibility flags.
pub fn sync_representation(
    doc: &mut Document,
    definition: Handle,
    name: &str,
) -> Result<(), &'static str> {
    let original = doc
        .block_records
        .iter()
        .find(|b| b.handle == definition)
        .ok_or("The test definition is unavailable.")?;
    if original.name == name {
        return Ok(());
    }
    let source = original.entity_handles.clone();
    let target = doc
        .block_records
        .get(name)
        .ok_or("The test representation is unavailable.")?
        .entity_handles
        .clone();
    let has_array = actions(doc, definition)
        .iter()
        .any(|(_, _, k, _)| *k == Kind::Array);
    if source.len() == target.len() && !has_array {
        let affected = actions(doc, definition)
            .iter()
            .flat_map(|(_, a, _, _)| a.dependencies.iter().copied())
            .collect::<std::collections::BTreeSet<_>>();
        for (from, to) in source.into_iter().zip(target) {
            if !affected.contains(&from) {
                continue;
            }
            let mut entity = doc
                .get_entity(from)
                .cloned()
                .ok_or("An action target is unavailable.")?;
            let current = doc
                .get_entity_mut(to)
                .ok_or("An action representation target is unavailable.")?;
            *entity.common_mut() = current.common().clone();
            *current = entity;
        }
        return Ok(());
    }
    let evaluated = doc.clone();
    let mut scene = crate::scene::Scene::new();
    scene.session.document = doc.clone();
    representation::reconcile(&mut scene, definition, name, &evaluated)?;
    *doc = scene.session.document;
    Ok(())
}

/// Re-evaluate from the scratch document's immutable starting geometry. This
/// avoids incremental drift and makes repeated changes/order independent.
#[cfg(any(test, feature = "test-hooks"))]
pub fn evaluate(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    parameter: Handle,
    position: DVec3,
) -> Result<bool, &'static str> {
    evaluate_value(doc, baseline, definition, parameter, Value::Point(position))
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn evaluate_value(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    parameter: Handle,
    input: Value,
) -> Result<bool, &'static str> {
    evaluate_impl(
        doc,
        baseline,
        definition,
        parameter,
        input,
        Evaluation::default(),
    )
}

pub fn rebuild(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
) -> Result<(), &'static str> {
    let Some(p) = all_parameters(baseline, definition).into_iter().next() else {
        return Ok(());
    };
    let input = value(doc, &p)?;
    evaluate_impl(
        doc,
        baseline,
        definition,
        p.handle,
        input,
        Evaluation {
            rebuild: true,
            ..Evaluation::default()
        },
    )?;
    Ok(())
}

thread_local! {
    static REFERENCE_TEXTS: std::cell::RefCell<Vec<(String, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The attribute texts of the reference being evaluated, for the length of
/// the evaluation: a Flip mirrors an attribute's box at the length of the
/// text the reference shows, not of its definition's default (#4965).
pub(crate) struct ReferenceTexts(Vec<(String, String)>);

impl ReferenceTexts {
    pub(crate) fn enter(doc: &Document, insert: Handle) -> Self {
        let texts = match doc.get_entity(insert) {
            Some(EntityType::Insert(reference)) => reference
                .attributes
                .iter()
                .map(|a| (a.tag.clone(), a.value.clone()))
                .collect(),
            _ => Vec::new(),
        };
        Self(REFERENCE_TEXTS.with(|t| std::mem::replace(&mut *t.borrow_mut(), texts)))
    }
}

impl Drop for ReferenceTexts {
    fn drop(&mut self) {
        let outer = std::mem::take(&mut self.0);
        REFERENCE_TEXTS.with(|t| *t.borrow_mut() = outer);
    }
}

fn reference_text(tag: &str) -> Option<String> {
    REFERENCE_TEXTS.with(|t| {
        t.borrow()
            .iter()
            .find(|(t, _)| t.eq_ignore_ascii_case(tag))
            .map(|(_, v)| v.clone())
    })
}

/// The parameter points a Stretch carries, as (parameter id, base, end):
/// its secondary `codes` bindings, and any other parameter its selection
/// holds without one. Like geometry without a vertex binding, such a
/// parameter moves the points the frame holds, or whole when the frame holds
/// neither or both.
fn stretch_transports(
    doc: &Document,
    definition: Handle,
    action: &BlockStretchAction,
    source: i32,
) -> Vec<(i32, bool, bool)> {
    let mut out: Vec<(i32, bool, bool)> = action
        .codes
        .iter()
        .map(|code| (code.code, code.indexes.contains(&0), code.indexes.contains(&1)))
        .collect();
    for p in all_parameters(doc, definition) {
        if p.id == source
            || !p.linear
            || !action.action.dependencies.contains(&p.handle)
            || action.codes.iter().any(|code| code.code == p.id)
        {
            continue;
        }
        let (base, end) = (
            stretch::frame_holds(action, p.base),
            stretch::frame_holds(action, p.end),
        );
        out.push(if base == end {
            (p.id, true, true)
        } else {
            (p.id, base, end)
        });
    }
    out
}

/// A parameter's Chain Actions flag.
fn chains_actions(doc: &Document, handle: Handle) -> bool {
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get(&handle) else {
        return false;
    };
    match &object.data {
        DynamicBlockData::LinearParameter(p) => p.parameter.parameter.chain_actions,
        DynamicBlockData::PolarParameter(p) => p.parameter.parameter.chain_actions,
        DynamicBlockData::XYParameter(p) => p.parameter.parameter.chain_actions,
        DynamicBlockData::RotationParameter(p) => p.parameter.parameter.chain_actions,
        DynamicBlockData::PointParameter(p) => p.parameter.parameter.chain_actions,
        DynamicBlockData::FlipParameter(p) => p.parameter.parameter.chain_actions,
        _ => false,
    }
}

fn supported_parameter(doc: &Document, handle: Handle) -> bool {
    let Some(ObjectType::DynamicBlock(o)) = doc.objects.get(&handle) else {
        return false;
    };
    let valid_value_set = |s: &document::objects::BlockParameterValueSet| {
        s.flags & !0x0f == 0
            && !(s.flags & 4 != 0 && s.flags & 8 != 0)
            && s.minimum.is_finite()
            && s.maximum.is_finite()
            && s.increment.is_finite()
            && (s.flags & 4 == 0 || s.increment > 0.)
            && (s.flags & 8 == 0 || !s.values.is_empty())
            && s.values.iter().all(|v| v.is_finite())
            && !s.values.windows(2).any(|pair| pair[0] >= pair[1])
            && !(s.flags & 3 == 3 && s.minimum > s.maximum)
    };
    match &o.data {
        DynamicBlockData::FlipParameter(_) | DynamicBlockData::PointParameter(_) => true,
        DynamicBlockData::RotationParameter(p) => valid_value_set(&p.value_set),
        DynamicBlockData::LinearParameter(p) => valid_value_set(&p.value_set),
        DynamicBlockData::LinearConstraintParameter(p)
        | DynamicBlockData::HorizontalConstraintParameter(p)
        | DynamicBlockData::VerticalConstraintParameter(p)
        | DynamicBlockData::AlignedConstraintParameter(p) => valid_value_set(&p.value_set),
        DynamicBlockData::XYParameter(p) => {
            valid_value_set(&p.x_value_set) && valid_value_set(&p.y_value_set)
        }
        DynamicBlockData::PolarParameter(p) => {
            valid_value_set(&p.distance_value_set) && valid_value_set(&p.angle_value_set)
        }
        _ => false,
    }
}

/// The order the actions of one definition run in.
///
/// An action that names follow-up actions chains them: the follow-up works on the
/// member as the first action left it, so the chain is the only record of the
/// order the operator chose and has to decide the sequence. A chain names its
/// follow-up by the node the evaluation graph gives that action, the same id
/// space the parameter's own element lists are read in. Actions no chain points
/// at keep the order the evaluation graph lists. Known non-action nodes and
/// actions of other parameters and tagged block members are retained connections.
/// Unresolved or ambiguous names are refused. Retained loops preserve graph
/// order within each cycle.
fn chain_order(
    doc: &Document,
    definition: Handle,
    all: &[(Handle, &BlockAction, Kind, i32)],
) -> Result<Vec<usize>, &'static str> {
    action_schedule(doc, definition, all).map(|(order, _)| order)
}

/// The node ids an action chain can name in the definition's graph.
fn graph_node_ids(
    doc: &Document,
    definition: Handle,
) -> Result<std::collections::BTreeSet<i32>, &'static str> {
    let node_ids = authoring::graph(doc, definition)?
        .and_then(|h| match doc.objects.get(&h) {
            Some(ObjectType::DynamicBlock(o)) => match &o.data {
                DynamicBlockData::EvaluationGraph(g) => Some(
                    g.nodes
                        .iter()
                        .filter_map(|n| match doc.objects.get(&n.expression)? {
                            ObjectType::BlockVisibilityParameter(p) => Some(p.eval_node_id),
                            ObjectType::DynamicBlock(o) => match &o.data {
                                DynamicBlockData::ProxyNode(p) => Some(p.node_id),
                                DynamicBlockData::BasePointParameter(p) => {
                                    Some(p.parameter.parameter.element.eval.node_id)
                                }
                                DynamicBlockData::AlignmentParameter(p) => {
                                    Some(p.parameter.parameter.element.eval.node_id)
                                }
                                DynamicBlockData::LookupParameter(p) => {
                                    Some(p.parameter.parameter.element.eval.node_id)
                                }
                                DynamicBlockData::UserParameter(p) => {
                                    Some(p.parameter.parameter.element.eval.node_id)
                                }
                                DynamicBlockData::LookupAction(p) => {
                                    Some(p.action.element.eval.node_id)
                                }
                                DynamicBlockData::GripLocationComponent(p) => Some(p.eval.node_id),
                                DynamicBlockData::AlignmentGrip(p)
                                | DynamicBlockData::LinearGrip(p) => {
                                    Some(p.grip.element.eval.node_id)
                                }
                                DynamicBlockData::FlipGrip(p) => Some(p.grip.element.eval.node_id),
                                DynamicBlockData::LookupGrip(p)
                                | DynamicBlockData::PolarGrip(p)
                                | DynamicBlockData::RotationGrip(p)
                                | DynamicBlockData::VisibilityGrip(p)
                                | DynamicBlockData::XYGrip(p)
                                | DynamicBlockData::PropertiesTableGrip(p) => {
                                    Some(p.element.eval.node_id)
                                }
                                _ => None,
                            },
                            _ => None,
                        })
                        .chain(all_parameters(doc, definition).into_iter().map(|p| p.id))
                        .collect(),
                ),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or_default();
    Ok(node_ids)
}

fn action_schedule(
    doc: &Document,
    definition: Handle,
    all: &[(Handle, &BlockAction, Kind, i32)],
) -> Result<(Vec<usize>, Vec<Vec<usize>>), &'static str> {
    let mut by_chain_id = std::collections::BTreeMap::new();
    let mut shared_chain_ids = std::collections::BTreeSet::new();
    let mut listed = std::collections::BTreeSet::new();
    for (index, (handle, action, _, _)) in all.iter().enumerate() {
        if !listed.insert(*handle) {
            return Err("The evaluation graph lists one action twice.");
        }
        // A file that carries no evaluation expression leaves every action at
        // node 0, the id for "no node", so only a named node can be chained to.
        let node = action.element.eval.node_id;
        if node > 0 && by_chain_id.insert(node, index).is_some() {
            shared_chain_ids.insert(node);
        }
    }
    let graph_nodes = graph_node_ids(doc, definition)?;
    let member_ids: std::collections::BTreeSet<_> = authoring::members(doc, definition)
        .into_iter()
        .filter_map(|handle| {
            doc.get_entity(handle)
                .filter(|member| member.common().owner_handle == definition)
                .and_then(authoring::element_id)
        })
        .collect();
    let mut predecessors = vec![0; all.len()];
    let mut successors = vec![Vec::new(); all.len()];
    for (index, (_, action, kind, owner)) in all.iter().enumerate() {
        let mut seen = std::collections::BTreeSet::new();
        for id in &action.action_ids {
            if shared_chain_ids.contains(id) {
                return Err("An action chain names more than one action.");
            }
            let Some(&next) = by_chain_id.get(id) else {
                // Native actions can list block element tags here, including
                // tags absent from the action's handle dependencies. Stretch
                // and Flip can also retain tags of erased members.
                if graph_nodes.contains(id)
                    || member_ids.contains(id)
                    || matches!(kind, Kind::Stretch | Kind::PolarStretch | Kind::Flip)
                {
                    continue;
                }
                return Err("An action chain names an object outside this block.");
            };
            if all[next].3 != *owner || !seen.insert(next) {
                continue;
            }
            successors[index].push(next);
            predecessors[next] += 1;
        }
    }
    // A Rotate that carries a parameter turns what that parameter's own
    // actions produced, so it runs after them. Only the run order takes this
    // edge; the chain list stays as the file names it.
    let parameters = all_parameters(doc, definition);
    let mut ordering = successors.clone();
    for (rotate, (_, binding, kind, rotate_id)) in all.iter().enumerate() {
        if *kind != Kind::Rotate {
            continue;
        }
        for (before, (_, _, _, id)) in all.iter().enumerate() {
            if before != rotate
                && !ordering[before].contains(&rotate)
                && carry::carries_parameter_of(&parameters, binding, *rotate_id, *id)
            {
                ordering[before].push(rotate);
                predecessors[rotate] += 1;
            }
        }
    }
    // A Stretch that carries another parameter (its `codes`, or a parameter
    // its selection holds) moves that parameter's frame, so it runs before the
    // parameter's own actions measure from that frame. Run the other way, a
    // Point stretch carrying a Polar arm turned the selection about the
    // arm's moved pivot before moving it there (#4965).
    for (stretch, (handle, _, kind, source)) in all.iter().enumerate() {
        if *kind != Kind::Stretch {
            continue;
        }
        let Some(ObjectType::DynamicBlock(object)) = doc.objects.get(handle) else {
            continue;
        };
        let DynamicBlockData::StretchAction(action) = &object.data else {
            continue;
        };
        let carried = stretch_transports(doc, definition, action, *source);
        for (after, (_, _, _, id)) in all.iter().enumerate() {
            if after != stretch
                && *id != *source
                && carried.iter().any(|(code, _, _)| code == id)
                && !ordering[stretch].contains(&after)
            {
                ordering[stretch].push(after);
                predecessors[after] += 1;
            }
        }
    }
    let mut order = Vec::with_capacity(all.len());
    let heads: Vec<_> = predecessors
        .iter()
        .enumerate()
        .filter_map(|(index, count)| (*count == 0).then_some(index))
        .collect();
    for head in heads {
        let mut queue = std::collections::VecDeque::from([head]);
        while let Some(index) = queue.pop_front() {
            order.push(index);
            // A join runs once all named predecessors have run. When a
            // branch releases several actions together, keep its list order.
            for &next in &ordering[index] {
                predecessors[next] -= 1;
                if predecessors[next] == 0 {
                    queue.push_back(next);
                }
            }
        }
    }
    if order.len() < all.len() {
        chain::append_retained_cycles(&ordering, &predecessors, &mut order);
    }
    Ok((order, successors))
}

pub fn constrain_value_set(
    value: f64,
    set: &document::objects::BlockParameterValueSet,
) -> f64 {
    let minimum = (set.flags & 1 != 0).then_some(set.minimum);
    let maximum = (set.flags & 2 != 0).then_some(set.maximum);
    let clamp = |value: f64| {
        value
            .max(minimum.unwrap_or(f64::NEG_INFINITY))
            .min(maximum.unwrap_or(f64::INFINITY))
    };
    let value = clamp(value);
    if set.flags & 8 != 0 {
        return set
            .values
            .iter()
            .copied()
            .filter(|candidate| {
                minimum.is_none_or(|min| *candidate >= min)
                    && maximum.is_none_or(|max| *candidate <= max)
            })
            .min_by(|a, b| {
                (a - value)
                    .abs()
                    .total_cmp(&(b - value).abs())
                    .then_with(|| a.total_cmp(b))
            })
            .unwrap_or(value);
    }
    if set.flags & 4 != 0 {
        let origin = minimum.unwrap_or(0.0);
        let steps = ((value - origin) / set.increment).round();
        return clamp(origin + steps * set.increment);
    }
    value
}

/// An XY parameter's value sets bound its distances measured from the base
/// toward the side the definition's end lies on, so a minimum of 0 keeps a
/// parameter drawn down or left on that side.
pub fn constrain_xy_distance(
    value: f64,
    definition: f64,
    set: &document::objects::BlockParameterValueSet,
) -> f64 {
    let sign = if definition < 0.0 { -1.0 } else { 1.0 };
    constrain_value_set(value * sign, set) * sign
}

pub fn constrain_angle(value: f64, set: &document::objects::BlockParameterValueSet) -> f64 {
    if set.flags == 0 {
        return value;
    }
    let origin = if set.flags & 1 != 0 { set.minimum } else { 0.0 };
    let angle = origin + (value - origin).rem_euclid(std::f64::consts::TAU);
    if set.flags & 8 != 0 {
        return set
            .values
            .iter()
            .copied()
            .filter(|candidate| {
                (set.flags & 1 == 0 || *candidate >= set.minimum)
                    && (set.flags & 2 == 0 || *candidate <= set.maximum)
            })
            .min_by(|a, b| {
                angle_distance(*a, angle)
                    .total_cmp(&angle_distance(*b, angle))
                    .then_with(|| a.total_cmp(b))
            })
            .unwrap_or(angle);
    }
    constrain_value_set(angle, set)
}

pub(super) fn constrain_parameter_position(
    doc: &Document,
    p: &Parameter,
    mut position: DVec3,
) -> Result<DVec3, &'static str> {
    let Some(ObjectType::DynamicBlock(object)) = doc.objects.get(&p.handle) else {
        return Ok(position);
    };
    match &object.data {
        DynamicBlockData::LinearParameter(parameter) => {
            let axis = (p.end - p.base).normalize();
            let length = (position - p.base).dot(axis);
            let length = constrain_value_set(length, &parameter.value_set);
            position = p.base + axis * length;
        }
        DynamicBlockData::LinearConstraintParameter(parameter)
        | DynamicBlockData::HorizontalConstraintParameter(parameter)
        | DynamicBlockData::VerticalConstraintParameter(parameter)
        | DynamicBlockData::AlignedConstraintParameter(parameter) => {
            let axis = (p.end - p.base).normalize();
            let length = (position - p.base).dot(axis);
            let length = constrain_value_set(length, &parameter.value_set);
            position = p.base + axis * length;
        }
        DynamicBlockData::PolarParameter(parameter) => {
            let delta = position - p.base;
            let length = delta.length();
            let distance = constrain_value_set(length, &parameter.distance_value_set);
            let input_angle = delta.y.atan2(delta.x);
            let angle = constrain_angle(input_angle, &parameter.angle_value_set);
            if angle_distance(angle, input_angle) > 1e-14 {
                position = p.base + DVec3::new(angle.cos(), angle.sin(), 0.0) * distance;
            } else if distance != length && length > 1e-12 {
                position = p.base + delta * (distance / length);
            }
        }
        DynamicBlockData::XYParameter(parameter) => {
            let delta = position - p.base;
            position = p.base
                + DVec3::new(
                    constrain_xy_distance(delta.x, p.end.x - p.base.x, &parameter.x_value_set),
                    constrain_xy_distance(delta.y, p.end.y - p.base.y, &parameter.y_value_set),
                    delta.z,
                );
        }
        DynamicBlockData::RotationParameter(parameter) => {
            let delta = position - p.base;
            let angle = constrain_angle(delta.y.atan2(delta.x), &parameter.value_set);
            position = p.base + DVec3::new(angle.cos(), angle.sin(), 0.0) * delta.length();
        }
        _ => {}
    }
    Ok(position)
}
