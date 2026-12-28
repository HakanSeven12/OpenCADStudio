//! Native Move/Scale/Stretch/Rotate/Flip/Array authoring and deterministic block evaluation.
use super::block_authoring::{self as authoring, *};
use document::objects::{
    BlockAction, BlockActionOffsets, BlockActionWithBasePoint, BlockArrayAction,
    BlockBasePointAction, BlockConnection, BlockElement, BlockEvalValue, BlockFlipAction,
    BlockMoveAction, BlockPolarStretchAction, BlockStretchAction, DynamicBlockData, ObjectType,
};
use document::types::{Transform, Vector3};
use document::{Document, EntityType, Handle};
use glam::DVec3;
mod array;
pub mod association;
pub mod chain;
mod chains;
mod carry;
pub mod feedback;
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
    let Some((solved, _, _, _)) = super::parametric_solve::solve_scope(
        baseline,
        &drawing_params,
        &set.local_parameters,
        &view,
        &[],
        false,
        false,
        &empty,
        &[],
        &empty,
        false,
    ) else {
        return Ok(std::collections::HashMap::new());
    };
    Ok(solved.into_iter().collect())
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
        let grip_id = if p.rotation || p.flip {
            let Some(ObjectType::DynamicBlock(o)) = doc.objects.get(&p.handle) else {
                return false;
            };
            match &o.data {
                DynamicBlockData::RotationParameter(p) => p.parameter.property_states[1],
                DynamicBlockData::FlipParameter(p) => p.flags_96,
                _ => return false,
            }
        } else if p.point {
            super::block_point_parameter::parameters(doc, definition)
                .into_iter()
                .find(|(h, _)| *h == p.handle)
                .unwrap()
                .1
                .parameter
                .property_count
        } else {
            super::block_distance_parameter::parameters(doc, definition)
                .into_iter()
                .find(|q| q.handle == p.handle)
                .unwrap()
                .native
                .properties[2]
                .connections
                .first()
                .map(|c| c.code)
                .unwrap_or(-1)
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
    create_with_options(
        doc, definition, kind, parameter, None, targets, location, None, None,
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
    create_with_options(
        doc,
        definition,
        Kind::Array,
        parameter,
        None,
        targets,
        location,
        None,
        Some((column_offset, row_offset)),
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
    (1..)
        .map(|number| {
            if number == 1 {
                kind.to_string()
            } else {
                format!("{kind}{number}")
            }
        })
        .find(|name| !taken.iter().any(|old| old.eq_ignore_ascii_case(name)))
        .unwrap()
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
        location,
        frame.as_ref().map(|points| points.as_slice()),
        None,
    )
}

#[cfg(any(test, feature = "test-hooks"))]
pub fn create_with_options(
    doc: &mut Document,
    definition: Handle,
    kind: Kind,
    parameter: Handle,
    xy_key_point: Option<XyKeyPoint>,
    targets: &[Handle],
    location: DVec3,
    frame: Option<[DVec3; 2]>,
    array_offsets: Option<(f64, f64)>,
) -> Result<Handle, &'static str> {
    create_with_frame_points(
        doc,
        definition,
        kind,
        parameter,
        xy_key_point,
        targets,
        location,
        frame.as_ref().map(|points| points.as_slice()),
        array_offsets,
    )
}

pub fn create_with_frame_points(
    doc: &mut Document,
    definition: Handle,
    kind: Kind,
    parameter: Handle,
    xy_key_point: Option<XyKeyPoint>,
    targets: &[Handle],
    location: DVec3,
    frame: Option<&[DVec3]>,
    array_offsets: Option<(f64, f64)>,
) -> Result<Handle, &'static str> {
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
    if targets.iter().any(|h| {
        if let Some(entity) = doc.get_entity(*h) {
            !members.contains(h) || !supported_for(kind, entity) || entity.common().owner_handle != definition
        } else {
            match kind {
                Kind::Move => chains::frame_target(doc, definition, p.id, *h).is_none(),
                Kind::Flip => !flip_parameter_target(doc, definition, p.id, *h),
                Kind::Stretch => !stretch_parameter_target(doc, definition, p.id, *h),
                _ => true,
            }
        }
    }) {
        return Err(if matches!(kind, Kind::Move | Kind::Flip | Kind::Stretch) {
            "Select supported targets belonging to this block."
        } else {
            "Select lines, lightweight polylines, arcs, circles, ellipses, points or text belonging to this block."
        });
    }
    let (column_offset, row_offset) = if kind == Kind::Array {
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
    let stretch_binding = if kind == Kind::Stretch {
        if (location.z - p.end.z).abs() > 1e-8 {
            return Err("Place the Stretch marker in the parameter's XY plane.");
        }
        Some(stretch::bind_frame(
            doc,
            &entity_targets(doc, targets),
            frame.ok_or("Specify a stretch frame before selecting objects.")?,
            p.end.z,
        )?)
    } else {
        None
    };
    let polar_binding = if kind == Kind::PolarStretch {
        if (location.z - p.end.z).abs() > 1e-8 {
            return Err("Place the Polar Stretch marker in the parameter's XY plane.");
        }
        Some(stretch::bind_frame(
            doc,
            targets,
            frame.ok_or("Specify a Polar Stretch frame before selecting objects.")?,
            p.end.z,
        )?)
    } else {
        None
    };
    let mut staged = doc.clone();
    let (graph, slots) = authoring::prepare(&mut staged, definition)?;
    let (dxf, cpp) = match kind {
        Kind::Move => ("BLOCKMOVEACTION", "AcDbBlockMoveAction"),
        Kind::Scale => ("BLOCKSCALEACTION", "AcDbBlockScaleAction"),
        Kind::Rotate => ("BLOCKROTATEACTION", "AcDbBlockRotateAction"),
        Kind::Flip => ("BLOCKFLIPACTION", "AcDbBlockFlipAction"),
        Kind::Stretch => ("BLOCKSTRETCHACTION", "AcDbBlockStretchAction"),
        Kind::PolarStretch => ("BLOCKPOLARSTRETCHACTION", "AcDbBlockPolarStretchAction"),
        Kind::Array => ("BLOCKARRAYACTION", "AcDbBlockArrayAction"),
    };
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
    let connection = |name: &str| BlockConnection {
        code: p.id,
        name: name.into(),
    };
    let data = match kind {
        Kind::Array => DynamicBlockData::ArrayAction(Box::new(BlockArrayAction {
            action,
            connections: [
                connection("Base"),
                connection("End"),
                connection("UpdatedBase"),
                connection("UpdatedEnd"),
            ],
            column_offset,
            row_offset,
        })),
        Kind::Stretch => {
            let (points, handles) = stretch_binding.unwrap();
            let mut stretch = BlockStretchAction {
                action,
                connections: move_connections(&p, xy_key_point),
                points,
                handles,
                codes: vec![],
                offsets: BlockActionOffsets {
                    distance_multiplier: 1.,
                    angle_offset: 0.,
                    flags: 0,
                },
            };
            stretch.codes = stretch_parameter_codes(doc, definition, p.id, &stretch, targets);
            DynamicBlockData::StretchAction(Box::new(stretch))
        }
        Kind::PolarStretch => {
            let (points, bindings) = polar_binding.unwrap();
            DynamicBlockData::PolarStretchAction(Box::new(BlockPolarStretchAction {
                action,
                connections: polar_connections(&p, xy_key_point),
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
            connections: move_connections(&p, xy_key_point),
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
    };
    staged.objects.insert(
        handle,
        ObjectType::DynamicBlock(dynamic(handle, graph, dxf, cpp, data)),
    );
    authoring::append_single(&mut staged, graph, slots, handle);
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
    if targets.iter().any(|h| {
        if let Some(entity) = doc.get_entity(*h) {
            !members.contains(h) || entity.common().owner_handle != definition || !supported_for(kind, entity)
        } else {
            match kind {
                Kind::Move => chains::frame_target(doc, definition, id, *h).is_none(),
                Kind::Flip => !flip_parameter_target(doc, definition, id, *h),
                Kind::Stretch => !stretch_parameter_target(doc, definition, id, *h),
                _ => true,
            }
        }
    }) {
        return Err("Select supported targets belonging to this block.");
    }
    let old_targets = action.dependencies.clone();
    let flip_links = kind == Kind::Flip
        && targets.iter().chain(&old_targets).any(|h| {
            doc.get_entity(*h).is_none() && flip_parameter_target(doc, definition, id, *h)
        });
    if flip_links {
        let dependencies =
            flip_graph::authored_dependencies(doc, definition, id, &targets, &old_targets)?;
        if dependencies == old_targets {
            return Ok(false);
        }
        if frame.is_some() {
            return Err("Only Stretch actions have an action frame.");
        }
        let mut staged = doc.clone();
        let ObjectType::DynamicBlock(object) = staged.objects.get_mut(&handle).unwrap() else {
            unreachable!()
        };
        targets::action_mut(&mut object.data)
            .unwrap()
            .dependencies
            .clone_from(&dependencies);
        flip_graph::validate_authored_selection(&staged, definition, handle, id, &dependencies)?;
        flip_graph::preserve_authored_selection(doc, &staged, definition)?;
        *doc = staged;
        return Ok(true);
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
    let ObjectType::DynamicBlock(o) = staged.objects.get_mut(&handle).unwrap() else {
        unreachable!()
    };
    match &mut o.data {
        DynamicBlockData::StretchAction(a) => {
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
        }
        DynamicBlockData::PolarStretchAction(a) => {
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
        let action = targets::action_mut(&mut o.data).unwrap();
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
        let ObjectType::DynamicBlock(o) = doc.objects.get_mut(h).unwrap() else {
            unreachable!()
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

/// An action ready to run: its parameter, the frame it acts on and what it does.
type Prepared = (Parameter, DVec3, DVec3, crate::entities::transform::EntityTransform);

#[derive(Default)]
struct Evaluation<'a> {
    rebuild: bool,
    discard_on_error: bool,
    bases: Option<&'a std::collections::BTreeMap<Handle, DVec3>>,
    action_bases: Option<&'a std::collections::BTreeMap<Handle, DVec3>>,
    base_changed: bool,
    previous_bases: Option<&'a std::collections::BTreeMap<Handle, DVec3>>,
    previous_graph: Option<&'a Document>,
    previous_values: Option<&'a std::collections::BTreeMap<Handle, DVec3>>,
    migrated_inputs: Option<&'a std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
    requested: Option<&'a std::collections::BTreeSet<Handle>>,
    resolved_frames: Option<&'a mut std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
    resolved_active: Option<&'a mut std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
    frames: Option<&'a std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
    managed_flip: Option<Handle>,
    managed_flips: &'a [Handle],
}

/// Evaluates a private draft. The caller must discard the draft on error.
pub fn evaluate_framed(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    parameter: Handle,
    input: Value,
    frames: &std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    action_bases: Option<&std::collections::BTreeMap<Handle, DVec3>>,
    base_changed: bool,
    previous_frames: &std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    resolved_frames: &mut std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    resolved_active: &mut std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    managed_flip: Option<Handle>,
    managed_flips: &[Handle],
) -> Result<bool, &'static str> {
    let bases = frames
        .iter()
        .map(|(handle, frame)| (*handle, frame.base))
        .collect();
    let previous_bases = previous_frames
        .iter()
        .map(|(handle, frame)| (*handle, frame.base))
        .collect();
    let previous_values = previous_frames
        .iter()
        .map(|(handle, frame)| (*handle, frame.end))
        .collect();
    evaluate_impl(
        doc,
        baseline,
        definition,
        parameter,
        input,
        Evaluation {
            bases: Some(&bases),
            action_bases,
            previous_bases: Some(&previous_bases),
            previous_values: Some(&previous_values),
            base_changed,
            resolved_frames: Some(resolved_frames),
            resolved_active: Some(resolved_active),
            frames: Some(frames),
            managed_flip,
            managed_flips,
            discard_on_error: true,
            rebuild: false,
            ..Evaluation::default()
        },
    )
}

/// Effective input before a bulk update, with the graph that produced it.
#[derive(Clone, Copy)]
pub struct RebuildInputs<'a> {
    pub document: &'a Document,
    pub frames: &'a std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    pub values: &'a std::collections::BTreeMap<Handle, DVec3>,
    pub requested: &'a std::collections::BTreeSet<Handle>,
    pub migrated_inputs: Option<&'a std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
}

pub fn rebuild_framed(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    frames: &std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    action_bases: Option<&std::collections::BTreeMap<Handle, DVec3>>,
    previous: Option<RebuildInputs<'_>>,
) -> Result<std::collections::BTreeMap<Handle, instance::ParameterFrame>, &'static str> {
    rebuild_framed_with_flips(
        doc,
        baseline,
        definition,
        frames,
        action_bases,
        previous,
        &[],
        None,
    )
}

fn rebuild_framed_with_flips(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    frames: &std::collections::BTreeMap<Handle, instance::ParameterFrame>,
    action_bases: Option<&std::collections::BTreeMap<Handle, DVec3>>,
    previous: Option<RebuildInputs<'_>>,
    managed_flips: &[Handle],
    resolved_active: Option<&mut std::collections::BTreeMap<Handle, instance::ParameterFrame>>,
) -> Result<std::collections::BTreeMap<Handle, instance::ParameterFrame>, &'static str> {
    let Some(p) = all_parameters(baseline, definition).into_iter().next() else {
        return Ok(std::collections::BTreeMap::new());
    };
    let bases = frames
        .iter()
        .map(|(handle, frame)| (*handle, frame.base))
        .collect();
    let previous_bases = previous.map(|p| p.frames.iter().map(|(h, f)| (*h, f.base)).collect());
    let mut resolved_frames = std::collections::BTreeMap::new();
    evaluate_impl(
        doc,
        baseline,
        definition,
        p.handle,
        value(doc, &p)?,
        Evaluation {
            bases: Some(&bases),
            action_bases,
            frames: Some(frames),
            rebuild: true,
            discard_on_error: false,
            base_changed: false,
            previous_bases: previous_bases.as_ref().or(Some(&bases)),
            previous_graph: previous.map(|p| p.document),
            previous_values: previous.map(|p| p.values),
            migrated_inputs: previous.and_then(|p| p.migrated_inputs),
            requested: previous.map(|p| p.requested),
            resolved_frames: Some(&mut resolved_frames),
            resolved_active,
            managed_flip: None,
            managed_flips,
        },
    )?;
    Ok(resolved_frames)
}

fn evaluate_impl(
    doc: &mut Document,
    baseline: &Document,
    definition: Handle,
    parameter: Handle,
    input: Value,
    mut evaluation: Evaluation<'_>,
) -> Result<bool, &'static str> {
    let force = evaluation.rebuild;
    let base_for = |p: &Parameter| {
        evaluation
            .bases
            .and_then(|bases| bases.get(&p.handle))
            .copied()
            .unwrap_or(p.base)
    };
    if authoring::graph(baseline, definition)?.is_none() {
        return Err("The block authoring graph is unavailable.");
    }
    let mut p = all_parameters(baseline, definition)
        .into_iter()
        .find(|p| p.handle == parameter)
        .ok_or("The block parameter is unavailable.")?;
    let base = base_for(&p);
    if !base.is_finite() || (base.z - p.base.z).abs() > 1e-8 {
        return Err("Specify a finite parameter base in the definition plane.");
    }
    p.end += base - p.base;
    p.base = base;
    let input = match input {
        Value::Frame { .. } => {
            return Err("Evaluate complete parameter frames in a reference context.")
        }
        Value::Flip(_) if !p.flip => return Err("Select a Flip parameter."),
        Value::Point(_) if p.flip => return Err("Use the Flip grip to toggle its state."),
        Value::Point(mut position) => {
            if !position.is_finite() {
                return Err("Specify a finite parameter position.");
            }
            position.z = p.end.z;
            if !force {
                position = constrain_parameter_position(baseline, &p, position)?;
            }
            if p.linear {
                let axis = (p.end - p.base).normalize();
                let length = (position - p.base).dot(axis);
                if length < 1e-9 {
                    return Err("Specify a positive parameter length.");
                }
                let mut snapped_length = length;
                if !force {
                    if let Some(table) = super::block_properties_table::table(baseline, definition)?
                    {
                        if table.must_match
                            && table.columns.iter().any(|column| {
                                column.handle == p.handle
                                    && column
                                        .connection_name
                                        .eq_ignore_ascii_case("UpdatedDistance")
                            })
                        {
                            let values = table
                                .columns
                                .iter()
                                .position(|column| {
                                    column.handle == p.handle
                                        && column
                                            .connection_name
                                            .eq_ignore_ascii_case("UpdatedDistance")
                                })
                                .map(|i| {
                                    table
                                        .rows
                                        .iter()
                                        .filter_map(|r| r.get(i).copied())
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            if let Some(nearest) = values.iter().copied().min_by(|a, b| {
                                (a - length)
                                    .abs()
                                    .total_cmp(&(b - length).abs())
                                    .then_with(|| a.total_cmp(b))
                            }) {
                                snapped_length = nearest;
                            }
                        }
                    }
                }
                position = p.base + axis * snapped_length;
            }
            if p.rotation {
                let delta = position - p.base;
                if delta.length() < 1e-9 {
                    return Err("Specify a rotation direction away from the parameter base.");
                }
                let mut angle = delta.y.atan2(delta.x);
                if !force {
                    if let Some(table) = super::block_properties_table::table(baseline, definition)?
                    {
                        if table.must_match {
                            if let Some(col) = table.columns.iter().position(|column| {
                                column.handle == p.handle
                                    && column.connection_name.eq_ignore_ascii_case("UpdatedAngle")
                            }) {
                                if let Some(nearest) = table
                                    .rows
                                    .iter()
                                    .filter_map(|row| row.get(col).copied())
                                    .min_by(|a, b| {
                                        angle_distance(*a, angle)
                                            .total_cmp(&angle_distance(*b, angle))
                                            .then_with(|| a.total_cmp(b))
                                    })
                                {
                                    angle = nearest;
                                }
                            }
                        }
                    }
                }
                position =
                    p.base + DVec3::new(angle.cos(), angle.sin(), 0.0) * p.end.distance(p.base);
            }
            Value::Point(position)
        }
        value => value,
    };
    let chain = chains::Graph::new(baseline, definition)?;
    let previous = value(doc, &p)?;
    if !force
        && !evaluation.base_changed
        && match (previous, input) {
            (Value::Flip(a), Value::Flip(b)) => a == b,
            (Value::Point(a), Value::Point(b)) => a.distance(b) < 1e-10,
            _ => false,
        }
    {
        return Ok(false);
    }
    let previous_chain =
        chains::Graph::new(evaluation.previous_graph.unwrap_or(baseline), definition)?;
    let mut autonomous = previous_chain.autonomous(
        doc,
        evaluation.previous_values,
        evaluation.previous_bases.or(evaluation.bases),
    )?;
    if let Some(migrated) = evaluation.migrated_inputs {
        autonomous.extend(migrated.iter().map(|(handle, frame)| (*handle, *frame)));
    }
    let previous_endpoints = chain.previous_endpoints(doc, evaluation.previous_values);
    // Reference and test edits already own a private draft. All other callers
    // still get an atomic change to their input document.
    let mut staged_copy = (!evaluation.discard_on_error).then(|| doc.clone());
    let staged = staged_copy.as_mut().unwrap_or(doc);
    set_value(staged, &p, input)?;
    let requested = if let Some(requested) = evaluation.requested {
        requested.clone()
    } else if force {
        std::collections::BTreeSet::new()
    } else {
        std::collections::BTreeSet::from([parameter])
    };
    let mut detached_points = Vec::new();
    for p in previous_chain
        .receivers()
        .filter(|p| !chain.contains(p.handle))
    {
        if let Some(current) = all_parameters(baseline, definition)
            .into_iter()
            .find(|q| q.handle == p.handle && (q.point || q.linear || q.flip))
        {
            let frame = autonomous[&p.handle];
            if !current.flip {
                set_value(staged, &current, Value::Point(frame.end))?;
            }
            detached_points.push((current, frame));
        }
    }
    let mut active_frames = detached_points
        .iter()
        .map(|(parameter, frame)| (parameter.handle, *frame))
        .collect();
    let chain_values = chain.resolve(
        staged,
        &requested,
        &autonomous,
        &previous_endpoints,
        evaluation.bases,
        &mut active_frames,
    )?;
    if let Some(resolved) = evaluation.resolved_active.as_deref_mut() {
        resolved.extend(
            active_frames
                .iter()
                .map(|(handle, frame)| (*handle, *frame)),
        );
    }
    let base_for = |p: &Parameter| {
        active_frames
            .get(&p.handle)
            .map(|f| f.base)
            .or_else(|| {
                evaluation
                    .bases
                    .and_then(|bases| bases.get(&p.handle))
                    .copied()
            })
            .unwrap_or(p.base)
    };
    let baseline_members = authoring::members(baseline, definition)
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let extra_handles = staged
        .entities()
        .filter(|e| {
            e.common().owner_handle == definition && !baseline_members.contains(&e.common().handle)
        })
        .map(|e| e.common().handle)
        .collect::<Vec<_>>();
    for h in extra_handles {
        staged.remove_entity(h);
    }
    if let Some(record) = staged
        .block_records
        .iter_mut()
        .find(|b| b.handle == definition)
    {
        record.entity_handles.retain(|h| {
            baseline_members.contains(h)
                || *h == record.block_entity_handle
                || *h == record.block_end_handle
        });
    }
    let all = actions(baseline, definition);
    let (mut order, successors) = action_schedule(baseline, definition, &all)?;
    flip_graph::order_linked_scales(
        baseline,
        definition,
        &all,
        evaluation.managed_flips,
        &mut order,
    );
    let ordered_arrays = array::Sequence::new(&all, &successors);
    // A Stretch action's secondary (`codes`) bindings transport another
    // parameter's frame points by this action's delta, so that parameter's
    // own actions must be prepared after it. Prepare in schedule order
    // extended with those edges (stable by schedule position; cyclic
    // leftovers keep schedule order for single-pass evaluation).
    let prepare_order = {
        let position: std::collections::BTreeMap<usize, usize> =
            order.iter().copied().enumerate().map(|(i, x)| (x, i)).collect();
        let mut edges: std::collections::BTreeMap<usize, Vec<usize>> =
            std::collections::BTreeMap::new();
        let mut indegree = vec![0usize; all.len()];
        let mut seen_edges = std::collections::BTreeSet::new();
        for (i, (handle, _, kind, _)) in all.iter().enumerate() {
            if *kind != Kind::Stretch {
                continue;
            }
            let Some(ObjectType::DynamicBlock(o)) = baseline.objects.get(handle) else {
                continue;
            };
            let DynamicBlockData::StretchAction(s) = &o.data else {
                continue;
            };
            for (code, _, _) in stretch_transports(baseline, definition, s, all[i].3) {
                for (j, (_, _, _, owner_id)) in all.iter().enumerate() {
                    if j != i && *owner_id == code && seen_edges.insert((i, j)) {
                        edges.entry(i).or_default().push(j);
                        indegree[j] += 1;
                    }
                }
            }
        }
        let key = |i: usize| (*position.get(&i).unwrap_or(&i), i);
        let mut ready: std::collections::BTreeSet<(usize, usize)> = (0..all.len())
            .filter(|&i| indegree[i] == 0)
            .map(key)
            .collect();
        let mut out = Vec::with_capacity(all.len());
        while let Some(&k) = ready.iter().next() {
            ready.remove(&k);
            let i = k.1;
            out.push(i);
            if let Some(js) = edges.get(&i) {
                for &j in js {
                    indegree[j] -= 1;
                    if indegree[j] == 0 {
                        ready.insert(key(j));
                    }
                }
            }
        }
        if out.len() == all.len() {
            out
        } else {
            order.clone()
        }
    };
    let mut affected = std::collections::BTreeSet::new();
    let mut directions = std::collections::BTreeMap::new();
    for (handle, _, kind, owner) in &all {
        if *kind != Kind::Stretch {
            continue;
        }
        if let Some(ObjectType::DynamicBlock(o)) = baseline.objects.get(handle) {
            if let DynamicBlockData::StretchAction(s) = &o.data {
                let (sin, cos) = s.offsets.angle_offset.sin_cos();
                if sin.abs() < 1e-9 {
                    *directions.entry(*owner).or_insert(0u8) |= if cos < 0.0 { 1 } else { 2 };
                }
            }
        }
    }
    let opposed: std::collections::BTreeSet<_> = all.iter()
        .filter(|(h, _, kind, owner)| {
            *kind == Kind::Scale && directions.get(owner) == Some(&3)
                && options::base(baseline, *h).is_some_and(|b| b.dependent)
        })
        .map(|a| a.3)
        .collect();
    let mut stretch_origins = std::collections::BTreeMap::new();
    let mut geometric_targets = std::collections::BTreeMap::new();
    let mut prepared = std::collections::BTreeMap::new();
    let mut array_plans = std::collections::BTreeMap::new();
    let mut remaining_array_entities = array::MAX_GENERATED_ENTITIES;
    // Frame offsets transported onto each parameter by earlier Stretch
    // actions' `codes` bindings: (base point, end point) displacements.
    let mut transported: std::collections::BTreeMap<Handle, (DVec3, DVec3)> =
        std::collections::BTreeMap::new();
    // Parameters a Stretch carries whole (both frame points).
    let mut carried_whole = std::collections::BTreeSet::new();
    for &action_idx in &prepare_order {
        let (action_handle, a, kind, id) = &all[action_idx];
        if *kind == Kind::Stretch {
            let ObjectType::DynamicBlock(o) = &baseline.objects[action_handle] else {
                unreachable!()
            };
            let DynamicBlockData::StretchAction(s) = &o.data else {
                unreachable!()
            };
            stretch::validate(baseline, definition, s)?;
        } else if *kind == Kind::PolarStretch {
            let ObjectType::DynamicBlock(o) = &baseline.objects[action_handle] else {
                unreachable!()
            };
            let DynamicBlockData::PolarStretchAction(s) = &o.data else {
                unreachable!()
            };
            stretch::validate_polar(baseline, definition, s)?;
        }
        // An inactive Flip has no effect on its targets. Retained drawings may
        // include action/parameter dependencies we cannot transform yet; do not
        // let those inactive links prevent another parameter from evaluating.
        let inactive_flip = *kind == Kind::Flip
            && parameters(baseline, definition, *kind)
                .into_iter()
                .find(|p| p.id == *id)
                .is_some_and(|p| value(staged, &p) == Ok(Value::Flip(false)));
        let active_dependencies;
        let dependencies = if inactive_flip
            || evaluation.managed_flip == Some(*action_handle)
            || evaluation.managed_flips.contains(action_handle)
        {
            active_dependencies = a
                .dependencies
                .iter()
                .copied()
                .filter(|h| baseline.get_entity(*h).is_some())
                .collect::<Vec<_>>();
            &active_dependencies
        } else {
            &a.dependencies
        };
        let geometric = targets::geometry(baseline, definition, *kind, *id, dependencies)?;
        affected.extend(geometric.iter().copied());
        let target_count = geometric.len();
        geometric_targets.insert(*action_handle, geometric);
        if *kind == Kind::Array {
            let ObjectType::DynamicBlock(object) = &baseline.objects[action_handle] else {
                unreachable!()
            };
            let DynamicBlockData::ArrayAction(arr) = &object.data else {
                unreachable!()
            };
            let q = parameters(baseline, definition, Kind::Array)
                .into_iter()
                .find(|p| p.id == *id)
                .ok_or("An action has an unsupported parameter binding.")?;
            if !supported_parameter(baseline, q.handle) {
                return Err("This parameter uses value constraints not supported yet.");
            }
            if arr.column_offset <= 1e-6
                || !arr.column_offset.is_finite()
                || (q.xy && (arr.row_offset <= 1e-6 || !arr.row_offset.is_finite()))
                || grip_roles::scalar_mask(&q, &object.data) == Some(0)
            {
                return Err("This Array action uses options not supported yet.");
            }
            array_plans.insert(
                *action_handle,
                array::Plan::new(
                    &q,
                    base_for(&q),
                    current(staged, &q),
                    arr,
                    target_count,
                    &mut remaining_array_entities,
                )?,
            );
            continue;
        }
        if a.dependencies.is_empty() {
            continue;
        }
        let q = parameters(baseline, definition, *kind)
            .into_iter()
            .find(|p| p.id == *id)
            .ok_or("An action has an unsupported parameter binding.")?;
        if !supported_parameter(baseline, q.handle) {
            return Err("This parameter uses value constraints not supported yet.");
        }
        let end = current(staged, &q);
        let base = base_for(&q);
        // When earlier Stretch actions transported this parameter's frame
        // through their `codes` bindings, measure this action's delta
        // against the transported frame: the staged frame's own shape
        // change only. The same applies to a codes-targeted parameter
        // whose cached frame is a pure translation of the definition
        // frame (the transport already baked into the file cache), even
        // when the transporting action runs later in schedule order.
        // Parameters without incoming transports keep the plain
        // definition-relative delta.
        // Opposed stretches sharing a scale pivot act on the change in
        // span. Rotating the base translation with each stretch would
        // shear members selected by more than one of those actions.
        let shared_pivot = q.linear && *kind == Kind::Stretch && opposed.contains(id);
        if shared_pivot {
            for target in &a.dependencies {
                stretch_origins.insert(*target, base - q.base);
            }
        }
        let codes_target = all.iter().any(|(h, _, k, source)| {
            *k == Kind::Stretch
                && matches!(
                    baseline.objects.get(h),
                    Some(ObjectType::DynamicBlock(o)) if matches!(
                        &o.data,
                        DynamicBlockData::StretchAction(s)
                            if stretch_transports(baseline, definition, s, *source)
                                .iter()
                                .any(|(code, _, _)| *code == q.id)
                    )
                )
        });
        let transported_off = transported.get(&q.handle).copied().unwrap_or_default();
        // Chain Actions: a parameter an earlier Stretch carried fires its
        // own actions with that movement (#5344); without it, they act on
        // the parameter's own change only.
        let chained = (transported_off.0 != DVec3::ZERO || transported_off.1 != DVec3::ZERO)
            && chains_actions(baseline, q.handle);
        let (q_ctx, own_base, own_end) = if chained {
            let own_base = base + transported_off.0;
            (q.clone(), own_base, own_base + (end - base) + transported_off.1 - transported_off.0)
        } else if transported_off.0 != DVec3::ZERO
                || transported_off.1 != DVec3::ZERO
                || shared_pivot
                || codes_target
            {
                let mut c = q.clone();
                c.base += transported_off.0;
                c.end += transported_off.1;
                let own_base = c.base;
                let own_end = own_base + (end - base);
                (c, own_base, own_end)
            } else {
                (q.clone(), base, end)
            };
        let ObjectType::DynamicBlock(action_object) = &baseline.objects[action_handle] else {
            unreachable!()
        };
        let move_translation = match &action_object.data {
            DynamicBlockData::MoveAction(move_action) => Some(
                action_move_delta(&q_ctx, own_base, own_end, &move_action.connections)
                    .map(|delta| options::displacement(&move_action.offsets, delta))
                    .transpose()?,
            ),
            _ => None,
        };
        let transform = match kind {
            Kind::Move => crate::entities::transform::EntityTransform::Translate(
                move_translation
                    .flatten()
                    .ok_or("This Move action uses unsupported parameter connections.")?,
            ),
            Kind::Stretch => {
                let DynamicBlockData::StretchAction(action) = &action_object.data else {
                    unreachable!()
                };
                let delta = action_move_delta(&q_ctx, own_base, own_end, &action.connections)
                    .ok_or("This Stretch action uses unsupported parameter connections.")?;
                crate::entities::transform::EntityTransform::Translate(options::displacement(
                    &action.offsets,
                    delta,
                )?)
            }
            Kind::PolarStretch => {
                crate::entities::transform::EntityTransform::Translate(own_end - q_ctx.end)
            }
            Kind::Rotate => {
                let a = own_end - own_base;
                let b = q_ctx.end - q_ctx.base;
                crate::entities::transform::EntityTransform::Rotate {
                    center: options::pivot(
                        options::base(baseline, *action_handle)
                            .ok_or("The Rotate action base is unavailable.")?,
                        q_ctx.base,
                    )?,
                    axis: DVec3::Z,
                    angle_rad: a.y.atan2(a.x) - b.y.atan2(b.x),
                }
            }
            Kind::Flip => {
                if value(staged, &q)? == Value::Flip(false) {
                    crate::entities::transform::EntityTransform::Translate(DVec3::ZERO)
                } else {
                    let (p1, p2) = if let Some(frame) = active_frames
                        .get(&q.handle)
                        .or_else(|| evaluation.frames.and_then(|f| f.get(&q.handle)))
                    {
                        (frame.base, frame.end)
                    } else {
                        (q_ctx.base, q_ctx.end)
                    };
                    crate::entities::transform::EntityTransform::Mirror {
                        p1,
                        p2,
                        working_normal: DVec3::Z,
                    }
                }
            }
            Kind::Scale => {
                let factor = own_end.distance(own_base) / q_ctx.end.distance(q_ctx.base);
                if !factor.is_finite() || factor < 1e-9 {
                    return Err("Specify a positive scale distance.");
                }
                crate::entities::transform::EntityTransform::Scale {
                    center: options::pivot(
                        options::base(baseline, *action_handle)
                            .ok_or("The Scale action base is unavailable.")?,
                        q_ctx.base,
                    )?,
                    factor,
                }
            }
            Kind::Array => unreachable!(),
        };
        let o = action_object;
        match &o.data {
            DynamicBlockData::MoveAction(m)
                if action_move_delta(&q_ctx, own_base, own_end, &m.connections).is_none() =>
            {
                return Err("This Move action uses options not supported yet.");
            }
            DynamicBlockData::FlipAction(_)
            | DynamicBlockData::RotateAction(_)
            | DynamicBlockData::ScaleAction(_)
                if grip_roles::scalar_mask(&q, &o.data) == Some(0) =>
            {
                return Err(match &o.data {
                    DynamicBlockData::FlipAction(_) => {
                        "This Flip action uses options not supported yet."
                    }
                    DynamicBlockData::RotateAction(_) => {
                        "This Rotate action uses options not supported yet."
                    }
                    _ => "This Scale action uses options not supported yet.",
                });
            }
            _ => {}
        }
        if *kind == Kind::PolarStretch {
            let (old_length, new_length) =
                (q_ctx.end.distance(q_ctx.base), own_end.distance(own_base));
            if !old_length.is_finite()
                || !new_length.is_finite()
                || old_length <= 1e-9
                || new_length <= 1e-9
            {
                return Err("The Polar parameter needs a nonzero distance.");
            }
        }
        // Secondary Stretch bindings (`codes`) carry this action's delta
        // onto another parameter's frame points (0 = base, 1 = end), so
        // that parameter's own actions measure against the transported
        // frame instead of double-counting this movement.
        if *kind == Kind::Stretch {
            if let crate::entities::transform::EntityTransform::Translate(delta) = &transform {
                let delta = *delta;
                if let DynamicBlockData::StretchAction(s) = &action_object.data {
                    let params = all_parameters(baseline, definition);
                    for (code, base, end) in stretch_transports(baseline, definition, s, *id) {
                        let Some(tp) = params.iter().find(|p| p.id == code) else {
                            continue;
                        };
                        let entry = transported.entry(tp.handle).or_default();
                        if base {
                            entry.0 += delta;
                        }
                        if end {
                            entry.1 += delta;
                        }
                        if base && end {
                            carried_whole.insert(tp.handle);
                        }
                    }
                }
            }
        }
        prepared.insert(*action_handle, (q_ctx, own_base, own_end, transform));
    }
    // Polar Stretch actions on the two grips of one parameter that carry
    // shared objects, in the order they run (#3570).
    let polar_key = |action: Handle| match baseline.objects.get(&action) {
        Some(ObjectType::DynamicBlock(object)) => match &object.data {
            DynamicBlockData::PolarStretchAction(polar) => stretch::polar_key_point(polar).ok(),
            _ => None,
        },
        _ => None,
    };
    let mut polar_partners = std::collections::BTreeMap::new();
    for (position, &index) in order.iter().enumerate() {
        let (action, binding, kind, id) = all[index];
        if kind != Kind::PolarStretch {
            continue;
        }
        let key = polar_key(action);
        let partner = |&i: &usize| {
            let (other, other_binding, kind, other_id) = all[i];
            kind == Kind::PolarStretch
                && other_id == id
                && polar_key(other) != key
                && other_binding
                    .dependencies
                    .iter()
                    .any(|h| binding.dependencies.contains(h))
        };
        let partner = if order[..position].iter().any(partner) {
            stretch::PolarPartner::Moved
        } else if order[position + 1..].iter().any(partner) {
            stretch::PolarPartner::Stays
        } else {
            stretch::PolarPartner::Follows
        };
        polar_partners.insert(action, partner);
    }
    let parameters_now = all_parameters(baseline, definition);
    for &index in &order {
        let (action, _, kind, _) = all[index];
        if kind != Kind::PolarStretch {
            continue;
        }
        if let Some(ObjectType::DynamicBlock(object)) = baseline.objects.get(&action) {
            if let DynamicBlockData::PolarStretchAction(polar) = &object.data {
                for code in &polar.codes {
                    if code.indexes.contains(&0) && code.indexes.contains(&1) {
                        if let Some(p) = parameters_now.iter().find(|p| p.id == code.code) {
                            carried_whole.insert(p.handle);
                        }
                    }
                }
            }
        }
    }
    // Where the carrying actions put the definition base of a parameter they
    // carry whole, and by how much a carrying Polar Stretch turns it now.
    let carried_base = |p: &Parameter, prepared: &std::collections::BTreeMap<Handle, Prepared>| -> Result<(DVec3, f64), &'static str> {
        // The definition base goes through the carrying actions in the
        // order they run; the frame's span turns by what each carrying Polar
        // Stretch turns now, against the turn it had before this edit.
        let mut base = p.base;
        let mut turn = 0.;
        for &index in &order {
            let (action, _, kind, source) = all[index];
            let Some((q, own_base, own_end, transform)) = prepared.get(&action) else {
                continue;
            };
            let Some(ObjectType::DynamicBlock(object)) = baseline.objects.get(&action) else {
                continue;
            };
            match &object.data {
                DynamicBlockData::StretchAction(s) if kind == Kind::Stretch => {
                    let holds = stretch_transports(baseline, definition, s, source)
                        .iter()
                        .any(|(code, base, _)| *code == p.id && *base);
                    if let (true, crate::entities::transform::EntityTransform::Translate(d)) =
                        (holds, transform)
                    {
                        base += *d;
                    }
                }
                DynamicBlockData::PolarStretchAction(polar)
                    if kind == Kind::PolarStretch
                        && polar.codes.iter().any(|c| c.code == p.id) =>
                {
                    base = stretch::polar_point(
                        polar,
                        p.id,
                        base,
                        q.base,
                        q.end,
                        *own_base,
                        *own_end,
                        polar_partners[&action],
                    )?;
                    let before = match (
                        evaluation.previous_bases.and_then(|b| b.get(&q.handle)),
                        evaluation.previous_values.and_then(|v| v.get(&q.handle)),
                    ) {
                        (Some(b), Some(e)) => *e - *b,
                        _ => q.end - q.base,
                    };
                    let after = *own_end - *own_base;
                    turn += before.cross(after).z.atan2(before.dot(after));
                }
                _ => {}
            }
        }
        // Opposed stretches sharing a scale pivot also shift what they carry
        // by their pivot's move (`stretch_origins`), the parameter included.
        base += stretch_origins.get(&p.handle).copied().unwrap_or_default();
        Ok((base, turn))
    };
    // A Flip whose axis another action carries reflects across the axis where
    // this edit puts it. The saved frame still has it where the last edit
    // left it, and members went to the wrong side of the move (#5309).
    for p in parameters_now.iter().filter(|p| {
        p.flip
            && p.handle != parameter
            && carried_whole.contains(&p.handle)
            && !active_frames.contains_key(&p.handle)
    }) {
        let Some(frame) = evaluation.frames.and_then(|frames| frames.get(&p.handle)) else {
            continue;
        };
        let (base, turn) = carried_base(p, &prepared)?;
        let end = base + glam::DQuat::from_rotation_z(turn) * (frame.end - frame.base);
        for (_, _, _, transform) in prepared.values_mut().filter(|(q, ..)| q.handle == p.handle) {
            if let crate::entities::transform::EntityTransform::Mirror { p1, p2, .. } = transform {
                (*p1, *p2) = (base, end);
            }
        }
    }
    if let Some((handle, baseline_point)) = super::block_basepoint::parameter(baseline, definition)
    {
        let node = baseline_point.parameter.parameter.element.eval.node_id;
        let mut point = v(baseline_point.point);
        for &index in &order {
            let (action, binding, kind, _) = all[index];
            if !matches!(kind, Kind::Stretch | Kind::Flip | Kind::PolarStretch)
                || !binding.dependencies.contains(&handle)
                || !binding.action_ids.contains(&node)
            {
                continue;
            }
            // A Stretch carries the base point when it binds it explicitly
            // with a (node, [0]) secondary binding, or when its frame holds
            // the point, as it moves any selected object it holds whole.
            // Reference files may list the parameter in dependencies and
            // action_ids with the point outside the frame; it stays put then.
            if kind == Kind::Stretch {
                let bound = matches!(
                    baseline.objects.get(&action),
                    Some(ObjectType::DynamicBlock(o)) if matches!(
                        &o.data,
                        DynamicBlockData::StretchAction(s)
                            if s.codes.iter().any(|c| c.code == node && c.indexes == [0])
                                || stretch::frame_holds(s, v(baseline_point.point))
                    )
                );
                if !bound {
                    continue;
                }
            }
            let (q, base, end, transform) = &prepared[&action];
            if kind == Kind::PolarStretch {
                let Some(ObjectType::DynamicBlock(object)) = baseline.objects.get(&action) else {
                    unreachable!()
                };
                let DynamicBlockData::PolarStretchAction(polar) = &object.data else {
                    unreachable!()
                };
                point = stretch::polar_point(
                    polar,
                    node,
                    point,
                    q.base,
                    q.end,
                    *base,
                    *end,
                    polar_partners[&action],
                )?;
                continue;
            }
            match transform {
                crate::entities::transform::EntityTransform::Translate(delta) => point += *delta,
                crate::entities::transform::EntityTransform::Mirror {
                    p1,
                    p2,
                    working_normal,
                } => {
                    point =
                        crate::entities::transform::reflected_point(point, *p1, *p2, *working_normal);
                }
                _ => unreachable!(),
            }
        }
        let Some(ObjectType::DynamicBlock(object)) = staged.objects.get_mut(&handle) else {
            unreachable!()
        };
        let DynamicBlockData::BasePointParameter(basepoint) = &mut object.data else {
            unreachable!()
        };
        if !point.is_finite() {
            return Err("The parameter value produces non-finite geometry.");
        }
        basepoint.point = native(point);
    }
    ordered_arrays.reserve_nested(
        &all,
        &order,
        &geometric_targets,
        &array_plans,
        &mut remaining_array_entities,
    )?;
    let mut tags = (!array_plans.is_empty()).then(|| array::Tags::new(staged, definition));
    let apply = |entity: &mut EntityType,
                 action_handle: Handle,
                 kind: Kind|
     -> Result<(), &'static str> {
        let (q, base, end, transform) = &prepared[&action_handle];
        let (base, end) = (*base, *end);
        let ObjectType::DynamicBlock(object) = &baseline.objects[&action_handle] else {
            unreachable!()
        };
        match &object.data {
            DynamicBlockData::StretchAction(action) => {
                let crate::entities::transform::EntityTransform::Translate(delta) = transform
                else {
                    unreachable!()
                };
                stretch::apply(entity, action, *delta)?;
            }
            DynamicBlockData::PolarStretchAction(action) => {
                if action.connections.iter().any(|c| c.code != q.id) {
                    return Err("This Polar Stretch action uses a different parameter binding.");
                }
                stretch::apply_polar_frame(
                    entity,
                    action,
                    q.base,
                    q.end,
                    base,
                    end,
                    polar_partners[&action_handle],
                )?;
            }
            DynamicBlockData::RotateAction(rotation) if rotation.action.dependent => {
                // A preceding Move may have translated both this entity and
                // the rotation parameter. Rotate around the carried center.
                let mut carried = DVec3::ZERO;
                for &index in &order {
                    let (handle, action, kind, _) = all[index];
                    if handle == action_handle {
                        break;
                    }
                    if kind == Kind::Move
                        && action.dependencies.contains(&entity.common().handle)
                        && (action.dependencies.contains(&q.handle)
                            || action.dependencies.contains(&q.grip))
                    {
                        if let Some((_, _, _, crate::entities::transform::EntityTransform::Translate(d))) =
                            prepared.get(&handle)
                        {
                            carried += *d;
                        }
                    }
                }
                let mut moved = transform.clone();
                if let crate::entities::transform::EntityTransform::Rotate { center, .. } = &mut moved {
                    *center += carried;
                }
                crate::entities::dispatch::apply_transform(entity, &moved);
            }
            // A Flip puts text where the mirror puts its box but keeps it
            // reading the right way, as MIRROR does with MIRRTEXT off (#4965).
            DynamicBlockData::FlipAction(_)
                if matches!(
                    transform,
                    crate::entities::transform::EntityTransform::Mirror { .. }
                ) && !baseline.header.mirror_text =>
            {
                let orient = match entity {
                    EntityType::AttributeDefinition(a) => {
                        let mut shown = a.clone();
                        if let Some(text) = reference_text(&a.tag) {
                            shown.default_value = text;
                        }
                        ocs_session::copy_entities::capture_text_orient(
                            &EntityType::AttributeDefinition(shown),
                            baseline,
                        )
                    }
                    _ => ocs_session::copy_entities::capture_text_orient(entity, baseline),
                };
                crate::entities::dispatch::apply_transform(entity, transform);
                if let Some(orient) = orient {
                    ocs_session::copy_entities::restore_text_orient(entity, &orient, transform);
                }
            }
            _ => crate::entities::dispatch::apply_transform(entity, transform),
        }
        if matches!(kind, Kind::Rotate | Kind::Scale)
            && options::base(baseline, action_handle).is_some_and(|action| action.dependent)
        {
            let translation = if kind == Kind::Scale {
                let action_opt = options::base(baseline, action_handle)
                    .ok_or("The action base is unavailable.")?;
                let pivot_def = options::pivot(action_opt, q.base)?;
                let action_base = evaluation
                    .action_bases
                    .and_then(|m| m.get(&action_handle))
                    .copied()
                    .unwrap_or(base + (pivot_def - q.base));
                let mut translation = action_base - pivot_def;
                // A Move action that also drives this parameter's frame
                // (its action_ids list the parameter node) transports the
                // pivot base in this same evaluation and applies its own
                // translate to the entity; the cached base already
                // includes that transport at cache time, so subtract the
                // previous-frame delta and add back the part a driver
                // scheduled before this Scale still needs.
                let factor = match transform {
                    crate::entities::transform::EntityTransform::Scale { factor, .. } => *factor,
                    _ => 1.0,
                };
                let scale_pos = order
                    .iter()
                    .position(|&i| all[i].0 == action_handle);
                for (other_idx, (other_handle, other_action, other_kind, other_owner)) in
                    all.iter().enumerate()
                {
                    if *other_handle == action_handle
                        || *other_kind != Kind::Move
                        || *other_owner == q.id
                    {
                        continue;
                    }
                    if !other_action.action_ids.contains(&q.id) {
                        continue;
                    }
                    let Some((driver_q, _, _, driver_transform)) =
                        prepared.get(other_handle)
                    else {
                        continue;
                    };
                    let crate::entities::transform::EntityTransform::Translate(delta) =
                        driver_transform
                    else {
                        continue;
                    };
                    let prev_delta = evaluation
                        .previous_values
                        .and_then(|values| {
                            all_parameters(baseline, definition)
                                .iter()
                                .find(|p| p.id == *other_owner)
                                .and_then(|driver| values.get(&driver.handle))
                                .map(|prev_end| *prev_end - driver_q.end)
                        })
                        .unwrap_or(*delta);
                    translation -= prev_delta;
                    let before = order
                        .iter()
                        .position(|&i| i == other_idx)
                        .zip(scale_pos)
                        .is_some_and(|(o, s)| o < s);
                    if before {
                        translation += *delta * (1.0 - factor);
                    }
                }
                translation
            } else {
                base - q.base
            };
            crate::entities::dispatch::apply_transform(
                entity,
                &crate::entities::transform::EntityTransform::Translate(translation),
            );
        }
        let bounds = entity.as_entity().bounding_box();
        if !v(bounds.min).is_finite() || !v(bounds.max).is_finite() {
            return Err("The parameter value produces non-finite geometry.");
        }
        Ok(())
    };
    // Definition members present before this evaluation, for array
    // publishing to skip copies the authoring CAD already materialized.
    let preexisting: Vec<_> = baseline_members
        .iter()
        .filter_map(|h| baseline.get_entity(*h))
        .map(|e| {
            (
                std::mem::discriminant(e),
                e.as_entity().bounding_box(),
            )
        })
        .collect();
    let solved_constraints =
        solve_block_constraint_parameters(baseline, definition, staged, evaluation.bases)?;
    for (h, mut solved_entity) in solved_constraints.iter().map(|(h, e)| (*h, e.clone())) {
        if !affected.contains(&h) {
            if let Some(existing) = staged.get_entity_mut(h) {
                solved_entity.common_mut().invisible = existing.common().invisible;
                *existing = solved_entity;
            }
        }
    }
    for h in affected {
        let mut entity = solved_constraints
            .get(&h)
            .cloned()
            .or_else(|| baseline.get_entity(h).cloned())
            .ok_or("An action target is unavailable.")?;
        // State flags may have changed through the existing visibility grip.
        if let Some(e) = staged.get_entity(h) {
            entity.common_mut().invisible = e.common().invisible;
        }
        let source_id = authoring::element_id(&entity).map_or(h.value(), |id| id as u64);
        let mut copies: Vec<array::Copy> = Vec::new();
        for &index in &order {
            let (action_handle, a, kind, _) = all[index];
            // An associative Hatch follows a stretched boundary object even
            // when the action does not list the hatch itself.
            let associated = kind == Kind::Stretch
                && matches!(&entity, EntityType::Hatch(hatch)
                    if hatch.paths.iter().any(|path| {
                        path.boundary_handles
                            .iter()
                            .any(|handle| a.dependencies.contains(handle))
                    }));
            if !a.dependencies.contains(&h) && !associated {
                continue;
            }
            if !supported_for(kind, &entity) {
                return Err("This action contains an unsupported object type.");
            }
            if kind == Kind::Array {
                if !ordered_arrays.contains(index)
                    || !geometric_targets[&action_handle].contains(&h)
                {
                    continue;
                }
                let tags = tags.as_mut().expect("array plans have a tag allocator");
                let parents: Vec<_> = copies
                    .iter()
                    .enumerate()
                    .filter(|(_, copy)| ordered_arrays.follows(copy.producer, index))
                    .map(|(i, _)| i)
                    .collect();
                for (cell, delta) in array_plans[&action_handle].displacements() {
                    copies.push(array::Copy {
                        entity: array::displaced(&entity, delta)?,
                        producer: index,
                        id: tags.ordered(source_id, action_handle, cell),
                    });
                    for &parent in &parents {
                        let copy = &copies[parent];
                        let generated = array::Copy {
                            entity: array::displaced(&copy.entity, delta)?,
                            producer: index,
                            id: tags.ordered(copy.id as u64, action_handle, cell),
                        };
                        copies.push(generated);
                    }
                }
            } else {
                apply(&mut entity, action_handle, kind)?;
                for copy in copies
                    .iter_mut()
                    .filter(|copy| ordered_arrays.follows(copy.producer, index))
                {
                    apply(&mut copy.entity, action_handle, kind)?;
                }
            }
        }
        if let Some(delta) = stretch_origins.get(&h) {
            crate::entities::dispatch::apply_transform(
                &mut entity,
                &crate::entities::transform::EntityTransform::Translate(*delta),
            );
        }
        *staged
            .get_entity_mut(h)
            .ok_or("An action target was removed.")? = entity;
        for copy in copies {
            array::publish(staged, definition, copy.entity, Some(copy.id), &preexisting)?;
        }
    }
    for (index, (action_handle, _, kind, _)) in all.iter().enumerate() {
        if *kind != Kind::Array || ordered_arrays.contains(index) {
            continue;
        }
        for (cell, delta) in array_plans[action_handle].displacements() {
            for target in &geometric_targets[action_handle] {
                let source = staged
                    .get_entity(*target)
                    .ok_or("An array target is unavailable.")?;
                let copy = array::displaced(source, delta)?;
                let id = tags
                    .as_mut()
                    .expect("array plans have a tag allocator")
                    .legacy(source, *action_handle, cell);
                array::publish(staged, definition, copy, id, &preexisting)?;
            }
        }
    }
    // A parameter carried whole by Stretch or Polar Stretch bindings keeps
    // its own shape and sits where those actions put its definition frame,
    // as they put the geometry they measure; publish that frame, or its
    // grips stay behind. That holds for every kind a selection can carry: a
    // Polar arm, a Rotation or a Flip axis moves along with the Point that
    // stretches it, and turns with the Polar arm that carries it (#4965).
    let mut carried_frames = Vec::new();
    for handle in &carried_whole {
        if *handle == parameter
            || evaluation
                .resolved_frames
                .as_deref()
                .is_some_and(|frames| frames.contains_key(handle))
        {
            continue;
        }
        let Some(p) = parameters_now
            .iter()
            .find(|p| p.handle == *handle && !p.point)
            .cloned()
        else {
            continue;
        };
        let (base, turn) = carried_base(&p, &prepared)?;
        // A Rotation or Flip frame keeps the shape it has now, turned only
        // with the arm that carries it: its angle or axis is its own value.
        let span = if p.rotation || p.flip {
            let Some(frame) = evaluation.frames.and_then(|frames| frames.get(handle)) else {
                continue;
            };
            frame.end - frame.base
        } else {
            current(staged, &p) - base_for(&p)
        };
        let span = glam::DQuat::from_rotation_z(turn) * span;
        carried_frames.push((p, instance::ParameterFrame { base, end: base + span }));
    }
    for (p, frame) in carried_frames {
        if !p.flip {
            set_value(staged, &p, Value::Point(frame.end))?;
        }
        if let Some(frames) = evaluation.resolved_frames.as_deref_mut() {
            frames.insert(p.handle, frame);
        }
    }
    for (p, frame) in detached_points {
        if !p.flip {
            set_value(staged, &p, Value::Point(frame.end))?;
        }
        if let Some(frames) = evaluation.resolved_frames.as_deref_mut() {
            frames.insert(p.handle, frame);
        }
    }
    for (handle, frame) in chain_values {
        if let Some(frames) = evaluation.resolved_frames.as_deref_mut() {
            frames.insert(handle, frame);
        }
        let p = chain.parameter(handle);
        if !p.flip {
            set_value(staged, p, Value::Point(frame.end))?;
        }
    }
    if let Some(staged) = staged_copy {
        *doc = staged;
    }
    Ok(true)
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
    let graph_nodes: std::collections::BTreeSet<_> = authoring::graph(doc, definition)?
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
