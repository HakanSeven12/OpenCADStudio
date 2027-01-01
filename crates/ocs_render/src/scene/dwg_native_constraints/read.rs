//! A drawing's native constraint networks read into the parametric sets.

use super::*;

pub(super) fn native_scope_network_handle(document: &Document, owner: Handle) -> Option<Handle> {
    let dictionary = crate::scene::block_authoring::definition_dictionary(document, owner)?;
    let ObjectType::Dictionary(dictionary) = document.objects.get(&dictionary)? else {
        return None;
    };
    let mut network_handle = dictionary.get(NETWORK_DICTIONARY_KEY)?;
    while let Some(ObjectType::Dictionary(dictionary)) = document.objects.get(&network_handle) {
        network_handle = dictionary.get(NETWORK_DICTIONARY_KEY)?;
    }
    matches!(
        document.objects.get(&network_handle),
        Some(ObjectType::Associative(AssociativeObject {
            data: AssociativeData::Network(_),
            ..
        }))
    )
    .then_some(network_handle)
}

pub(super) fn geometry_dependency(data: &AssocConstraintNodeData) -> Option<Handle> {
    match data {
        AssocConstraintNodeData::Point {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Line {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::BoundedLine {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Circle {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Arc {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Ellipse {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::BoundedEllipse {
            geometry_dependency,
            ..
        }
        | AssocConstraintNodeData::Spline {
            geometry_dependency,
            ..
        } if !geometry_dependency.is_null() => Some(*geometry_dependency),
        _ => None,
    }
}

fn dependency_entity(
    document: &Document,
    dependency: Handle,
    geometry: &AssocConstraintNodeData,
) -> Option<Handle> {
    let ObjectType::Associative(object) = document.objects.get(&dependency)? else {
        return None;
    };
    let AssociativeData::GeomDependency(dependency) = &object.data else {
        return None;
    };
    let entity = dependency.dependency.dependent_on;
    let supported = match (document.get_entity(entity), geometry) {
        (
            Some(
                EntityType::Point(_)
                | EntityType::Insert(_)
                | EntityType::Text(_)
                | EntityType::MText(_)
                | EntityType::AttributeDefinition(_)
                | EntityType::AttributeEntity(_)
                | EntityType::Table(_),
            ),
            AssocConstraintNodeData::Point { .. },
        ) => true,
        (
            Some(EntityType::Text(_) | EntityType::MText(_) | EntityType::Ellipse(_)),
            AssocConstraintNodeData::BoundedLine { .. },
        ) => true,
        (Some(EntityType::Line(_)), AssocConstraintNodeData::BoundedLine { is_ray, .. }) => !is_ray,
        (
            Some(EntityType::LwPolyline(_) | EntityType::Polyline2D(_)),
            AssocConstraintNodeData::BoundedLine { .. } | AssocConstraintNodeData::Arc { .. },
        ) => true,
        (Some(EntityType::Ray(_)), AssocConstraintNodeData::BoundedLine { is_ray, .. }) => *is_ray,
        (Some(EntityType::XLine(_)), AssocConstraintNodeData::Line { .. }) => true,
        (Some(EntityType::Circle(_)), AssocConstraintNodeData::Circle { .. }) => true,
        (Some(EntityType::Arc(_)), AssocConstraintNodeData::Arc { .. }) => true,
        (
            Some(EntityType::Ellipse(_)),
            AssocConstraintNodeData::Ellipse { .. }
            | AssocConstraintNodeData::BoundedEllipse { .. },
        ) => true,
        (Some(EntityType::Spline(_)), AssocConstraintNodeData::Spline { .. }) => true,
        _ => false,
    };
    supported.then_some(entity)
}

pub(super) fn group_requires_preservation(document: &Document, group: &Assoc2dConstraintGroup) -> bool {
    // Links the rebuild does not write: a dimensional constraint driving a
    // dynamic block's constraint parameter rather than a dimension, and
    // single edges of one polyline each held by a dependency of its own.
    let mut curves = Vec::new();
    let unmodelled = group
        .actions
        .iter()
        .any(|handle| match document.objects.get(handle) {
            Some(ObjectType::Associative(AssociativeObject { data, .. })) => match data {
                AssociativeData::Dependency(dependency) => {
                    document.objects.contains_key(&dependency.dependent_on)
                }
                AssociativeData::GeomDependency(geometry) => {
                    let curve = geometry.dependency.dependent_on;
                    let repeated = curves.contains(&curve);
                    curves.push(curve);
                    repeated
                }
                _ => false,
            },
            _ => false,
        });
    unmodelled
        || group.nodes.iter().any(|node| {
            if matches!(node.data, AssocConstraintNodeData::RigidSet { .. }) {
                return true;
            }
            if let Some(dependency) = geometry_dependency(&node.data) {
                if dependency_entity(document, dependency, &node.data).is_none() {
                    return true;
                }
            }
            let class_name = node.class_name.to_ascii_uppercase();
            class_name.ends_with("CONSTRAINT")
                && constraint_kind(node).is_none()
                && !matches!(
                    class_name.as_str(),
                    "ACEQUALCURVATURECONSTRAINT" | "ACEQUALHELPPARAMETERCONSTRAINT"
                )
        })
}

fn work_plane_vector(work_plane: &[Vector3; 3], local: Vector3) -> Option<Vector3> {
    let [origin, axis_x, axis_y] = *work_plane;
    let plane = ocs_geom::space::Plane::from_axes(
        [origin.x, origin.y, origin.z],
        [axis_x.x, axis_x.y, axis_x.z],
        [axis_y.x, axis_y.y, axis_y.z],
    );
    let mut world = ocs_geom::space::Vec3::from(plane.vector_at([local.x, local.y]));
    if local.z != 0.0 {
        world = world + ocs_geom::space::Vec3::from(plane.normal()?) * local.z;
    }
    let world = world.normalize()?;
    Some(Vector3::new(world.x, world.y, world.z))
}

fn polyline_segment_reference(
    document: &Document,
    entity: Handle,
    data: &AssocConstraintNodeData,
    work_plane: &[Vector3; 3],
) -> Option<ParametricRef> {
    let (start_point, end_point) = match data {
        AssocConstraintNodeData::BoundedLine {
            start_point,
            end_point,
            ..
        }
        | AssocConstraintNodeData::Arc {
            start_point,
            end_point,
            ..
        } => (*start_point, *end_point),
        _ => return None,
    };
    let [origin, axis_x, axis_y] = *work_plane;
    let normal = Vector3::new(
        axis_x.y * axis_y.z - axis_x.z * axis_y.y,
        axis_x.z * axis_y.x - axis_x.x * axis_y.z,
        axis_x.x * axis_y.y - axis_x.y * axis_y.x,
    );
    let to_world = |point: Vector3| origin + axis_x * point.x + axis_y * point.y + normal * point.z;
    let start_point = to_world(start_point);
    let end_point = to_world(end_point);
    let entity_value = document.get_entity(entity)?;
    let closed = match entity_value {
        EntityType::LwPolyline(polyline) => polyline.is_closed,
        EntityType::Polyline2D(polyline) => polyline.is_closed(),
        _ => return None,
    };
    let points = crate::scene::dimension_assoc::source_points(entity_value);
    let segment_count = points.len().saturating_sub(usize::from(!closed));
    (0..segment_count)
        .min_by(|first, second| {
            let score = |index: usize| {
                let a = points[index];
                let b = points[(index + 1) % points.len()];
                let forward = (a - start_point).length_squared() + (b - end_point).length_squared();
                let reverse = (b - start_point).length_squared() + (a - end_point).length_squared();
                forward.min(reverse)
            };
            score(*first).total_cmp(&score(*second))
        })
        .map(|index| ParametricRef::segment(entity, index))
}

fn directional_axis_reference(
    document: &Document,
    entity: Handle,
    data: &AssocConstraintNodeData,
    work_plane: &[Vector3; 3],
) -> Option<ParametricRef> {
    let AssocConstraintNodeData::BoundedLine {
        start_point,
        end_point,
        ..
    } = data
    else {
        return None;
    };
    match document.get_entity(entity)? {
        EntityType::Text(_) | EntityType::MText(_) => Some(ParametricRef::text_baseline(entity)),
        EntityType::Ellipse(ellipse) => {
            let [origin, axis_x, axis_y] = *work_plane;
            let normal = Vector3::new(
                axis_x.y * axis_y.z - axis_x.z * axis_y.y,
                axis_x.z * axis_y.x - axis_x.x * axis_y.z,
                axis_x.x * axis_y.y - axis_x.y * axis_y.x,
            );
            let to_world =
                |point: Vector3| origin + axis_x * point.x + axis_y * point.y + normal * point.z;
            let direction = (to_world(*end_point) - to_world(*start_point)).normalize();
            let major = ellipse.major_axis.normalize();
            let ellipse_normal = ellipse.normal.normalize();
            let minor = Vector3::new(
                ellipse_normal.y * major.z - ellipse_normal.z * major.y,
                ellipse_normal.z * major.x - ellipse_normal.x * major.z,
                ellipse_normal.x * major.y - ellipse_normal.y * major.x,
            );
            if direction.dot(&minor).abs() > direction.dot(&major).abs() {
                Some(ParametricRef::ellipse_minor_axis(entity))
            } else {
                Some(ParametricRef::ellipse_major_axis(entity))
            }
        }
        _ => None,
    }
}

pub(super) fn numeric_value(value: &AssocEvalVariant) -> Option<f64> {
    match value.value {
        AssocEvalValue::Real(value) => Some(value),
        AssocEvalValue::Long(value) => Some(value as f64),
        AssocEvalValue::Short(value) => Some(value as f64),
        AssocEvalValue::Byte(value) => Some(value as f64),
        _ => None,
    }
}

fn driving_value(
    document: &Document,
    dependency: Handle,
    parameters: &mut ParameterTable,
) -> Option<DrivingValue> {
    let ObjectType::Associative(object) = document.objects.get(&dependency)? else {
        return None;
    };
    let AssociativeData::ValueDependency(value_dependency) = &object.data else {
        return None;
    };
    let literal = numeric_value(&value_dependency.value);
    let ObjectType::Associative(variable) = document
        .objects
        .get(&value_dependency.dependency.dependent_on)?
    else {
        return literal.map(DrivingValue::Literal);
    };
    let AssociativeData::Variable(variable) = &variable.data else {
        return literal.map(DrivingValue::Literal);
    };
    let source = if variable.expression.trim().is_empty() {
        numeric_value(&variable.value)?.to_string()
    } else {
        variable.expression.clone()
    };
    if parameters.set(&variable.name, &source).is_ok() {
        parameters.set_description(&variable.name, &variable.description);
        Some(DrivingValue::Named(variable.name.clone()))
    } else {
        literal
            .or_else(|| numeric_value(&variable.value))
            .map(DrivingValue::Literal)
    }
}

/// The dynamic dimension an `AcDbAssocDependency` ties to a dimensional
/// constraint node.
fn dependency_dimension(document: &Document, dependency: Handle) -> Option<Handle> {
    let ObjectType::Associative(object) = document.objects.get(&dependency)? else {
        return None;
    };
    let AssociativeData::Dependency(dependency) = &object.data else {
        return None;
    };
    let target = dependency.dependent_on;
    matches!(document.get_entity(target)?, EntityType::Dimension(_)).then_some(target)
}

pub(super) fn owning_composite(data: &AssocConstraintNodeData) -> Option<i32> {
    match data {
        AssocConstraintNodeData::Geometrical { owner_id, .. }
        | AssocConstraintNodeData::Composite { owner_id, .. }
        | AssocConstraintNodeData::Angle { owner_id, .. }
        | AssocConstraintNodeData::Parallel { owner_id, .. }
        | AssocConstraintNodeData::Distance { owner_id, .. }
        | AssocConstraintNodeData::RadiusDiameter { owner_id, .. } => Some(*owner_id),
        _ => None,
    }
}

pub(super) fn constraint_is_active(data: &AssocConstraintNodeData) -> bool {
    match data {
        AssocConstraintNodeData::Geometrical { is_active, .. }
        | AssocConstraintNodeData::Composite { is_active, .. }
        | AssocConstraintNodeData::Angle { is_active, .. }
        | AssocConstraintNodeData::Parallel { is_active, .. }
        | AssocConstraintNodeData::Distance { is_active, .. }
        | AssocConstraintNodeData::RadiusDiameter { is_active, .. } => *is_active,
        _ => true,
    }
}

pub(super) fn constraint_is_implied(data: &AssocConstraintNodeData) -> bool {
    match data {
        AssocConstraintNodeData::Geometrical { is_implied, .. }
        | AssocConstraintNodeData::Composite { is_implied, .. }
        | AssocConstraintNodeData::Angle { is_implied, .. }
        | AssocConstraintNodeData::Parallel { is_implied, .. }
        | AssocConstraintNodeData::Distance { is_implied, .. }
        | AssocConstraintNodeData::RadiusDiameter { is_implied, .. } => *is_implied,
        _ => false,
    }
}

pub(super) fn constraint_kind(node: &AssocConstraintNode) -> Option<ConstraintKind> {
    Some(match node.class_name.to_ascii_uppercase().as_str() {
        "ACCONSTRAINEDRIGIDSET" => ConstraintKind::RigidSet,
        "ACPOINTCOINCIDENCECONSTRAINT" => ConstraintKind::Coincident,
        "ACHORIZONTALCONSTRAINT" => ConstraintKind::Horizontal,
        "ACVERTICALCONSTRAINT" => ConstraintKind::Vertical,
        "ACPARALLELCONSTRAINT" => ConstraintKind::Parallel,
        "ACPERPENDICULARCONSTRAINT" => ConstraintKind::Perpendicular,
        "ACEQUALLENGTHCONSTRAINT" | "ACEQUALRADIUSCONSTRAINT" => ConstraintKind::Equal,
        "ACANGLECONSTRAINT" => ConstraintKind::Angle,
        "AC3POINTANGLECONSTRAINT" => ConstraintKind::Angle3Point,
        "ACTANGENTCONSTRAINT" => ConstraintKind::Tangent,
        "ACG2SMOOTHCONSTRAINT" => ConstraintKind::Smooth,
        "ACCONCENTRICCONSTRAINT" => ConstraintKind::Concentric,
        "ACCENTERPOINTCONSTRAINT" => ConstraintKind::CenterPoint,
        "ACCOLINEARCONSTRAINT" => ConstraintKind::Colinear,
        "ACMIDPOINTCONSTRAINT" => ConstraintKind::Midpoint,
        "ACFIXEDCONSTRAINT" => ConstraintKind::Fixed,
        "ACPOINTCURVECONSTRAINT" => ConstraintKind::PointOnCurve,
        "ACEQUALDISTANCECONSTRAINT" => ConstraintKind::EqualDistance,
        "ACSYMMETRICCONSTRAINT" => ConstraintKind::Symmetric,
        "ACNORMALCONSTRAINT" => ConstraintKind::Normal,
        "ACRADIUSDIAMETERCONSTRAINT" => {
            let AssocConstraintNodeData::RadiusDiameter { mode, .. } = node.data else {
                return None;
            };
            if mode == 1 {
                ConstraintKind::Diameter
            } else {
                ConstraintKind::Radius
            }
        }
        "ACDISTANCECONSTRAINT" => {
            let AssocConstraintNodeData::Distance {
                direction_type,
                distance,
                ..
            } = &node.data
            else {
                return None;
            };
            if *direction_type == distance_direction_type::UNDIRECTED {
                ConstraintKind::Distance
            } else if *direction_type == distance_direction_type::FIXED
                && distance.is_some_and(|direction| {
                    let length = direction.x.hypot(direction.y);
                    length > f64::EPSILON
                        && (direction.x / length - 1.0).abs() < 1.0e-9
                        && (direction.y / length).abs() < 1.0e-9
                })
            {
                ConstraintKind::DistanceX
            } else if *direction_type == distance_direction_type::FIXED
                && distance.is_some_and(|direction| {
                    let length = direction.x.hypot(direction.y);
                    length > f64::EPSILON
                        && (direction.x / length).abs() < 1.0e-9
                        && (direction.y / length - 1.0).abs() < 1.0e-9
                })
            {
                ConstraintKind::DistanceY
            } else {
                ConstraintKind::DistanceDirected
            }
        }
        _ => return None,
    })
}

fn rigid_set_references(
    document: &Document,
    geometry_ids: &[i32],
    refs: &FxHashMap<i32, ParametricRef>,
) -> (Vec<ParametricRef>, Vec<(ParametricRef, Vector3)>) {
    let mut entities = Vec::new();
    let mut points = Vec::new();
    let mut add_point = |reference: ParametricRef, point: Vector3| {
        if !points.iter().any(|(existing, _)| *existing == reference) {
            points.push((reference, point));
        }
    };
    for geometry_id in geometry_ids {
        let Some(reference) = refs.get(geometry_id).copied() else {
            continue;
        };
        if !entities.contains(&reference) {
            entities.push(reference);
        }
        let Some(entity) = document.get_entity(reference.entity) else {
            continue;
        };
        if let Some(marker) = reference.marker {
            if let Some(point) = crate::scene::parametric_constraints::resolve_point(entity, marker) {
                add_point(reference, point);
            }
            continue;
        }
        for (marker, point) in crate::scene::dimension_assoc::source_points(entity)
            .into_iter()
            .enumerate()
        {
            add_point(ParametricRef::point(reference.entity, marker as i32), point);
        }
        match entity {
            EntityType::Circle(circle) => {
                add_point(ParametricRef::center(reference.entity), circle.center_wcs())
            }
            EntityType::Arc(arc) => {
                add_point(ParametricRef::center(reference.entity), arc.center_wcs())
            }
            _ => {}
        }
    }
    (entities, points)
}

/// The named parameters a block's own network holds.
fn read_local_parameters(document: &Document, network: Handle, parameters: &mut ParameterTable) {
    let mut variables: Vec<_> = document
        .objects
        .iter()
        .filter_map(|(handle, object)| match object {
            ObjectType::Associative(AssociativeObject {
                data: AssociativeData::Variable(variable),
                ..
            }) if variable.action.owning_network == network => Some((*handle, variable)),
            _ => None,
        })
        .collect();
    variables.sort_by_key(|(handle, _)| *handle);
    for (_, variable) in variables {
        let source = if variable.expression.trim().is_empty() {
            numeric_value(&variable.value).map(|value| value.to_string())
        } else {
            Some(variable.expression.clone())
        };
        if let Some(source) = source {
            if parameters.set(&variable.name, &source).is_ok() {
                parameters.set_description(&variable.name, &variable.description);
            }
        }
    }
}

/// What each geometry node of a group stands for, by node id.
fn group_references(
    document: &Document,
    group: &Assoc2dConstraintGroup,
) -> FxHashMap<i32, ParametricRef> {
    let mut refs = FxHashMap::default();
    for node in &group.nodes {
        let Some(dependency) = geometry_dependency(&node.data) else {
            continue;
        };
        if let Some(entity) = dependency_entity(document, dependency, &node.data) {
            let reference =
                polyline_segment_reference(document, entity, &node.data, &group.work_plane)
                    .or_else(|| {
                        directional_axis_reference(
                            document,
                            entity,
                            &node.data,
                            &group.work_plane,
                        )
                    })
                    .unwrap_or_else(|| {
                        if matches!(node.data, AssocConstraintNodeData::Point { .. }) {
                            ParametricRef::point(entity, 0)
                        } else {
                            ParametricRef::whole(entity)
                        }
                    });
            refs.insert(node.node_id, reference);
        }
    }
    for node in &group.nodes {
        if let Some(reference) = implicit_point_reference(document, group, node, &refs) {
            refs.insert(node.node_id, reference);
        }
    }
    refs
}

/// The point an implicit point node names on a curve `refs` already holds.
fn implicit_point_reference(
    document: &Document,
    group: &Assoc2dConstraintGroup,
    node: &AssocConstraintNode,
    refs: &FxHashMap<i32, ParametricRef>,
) -> Option<ParametricRef> {
    let AssocConstraintNodeData::ImplicitPoint {
        point_type,
        point_index,
        curve_id,
        ..
    } = node.data
    else {
        return None;
    };
    let curve = refs.get(&curve_id).copied()?;
    Some(if let Some(segment) = curve.segment_index() {
        let entity = document.get_entity(curve.entity)?;
        let point_count = crate::scene::dimension_assoc::source_points(entity).len();
        match point_type {
            implicit_point_type::START => ParametricRef::point(curve.entity, segment as i32),
            implicit_point_type::END if point_count > 0 => {
                ParametricRef::point(curve.entity, ((segment + 1) % point_count) as i32)
            }
            implicit_point_type::MID => ParametricRef::segment_midpoint(curve.entity, segment),
            implicit_point_type::CENTER => ParametricRef::segment_center(curve.entity, segment),
            _ => return None,
        }
    } else {
        let marker = match point_type {
            implicit_point_type::START => 0,
            implicit_point_type::END => 1,
            implicit_point_type::MID => -2,
            implicit_point_type::CENTER => -3,
            implicit_point_type::DEFINE => {
                let point_count = group.nodes.iter().find_map(|node| {
                    (node.node_id == curve_id)
                        .then_some(&node.data)
                        .and_then(|data| {
                            let AssocConstraintNodeData::Spline { control_points, .. } =
                                data
                            else {
                                return None;
                            };
                            Some(control_points.len())
                        })
                })?;
                if point_index == 0 {
                    0
                } else if usize::try_from(point_index).ok() == point_count.checked_sub(1) {
                    1
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        ParametricRef::point(curve.entity, marker)
    })
}

/// What a constraint node binds, and the points a rigid set holds.
fn constraint_targets(
    document: &Document,
    group: &Assoc2dConstraintGroup,
    node: &AssocConstraintNode,
    kind: ConstraintKind,
    refs: &FxHashMap<i32, ParametricRef>,
) -> (Vec<ParametricRef>, Vec<(ParametricRef, Vector3)>) {
    match &node.data {
        AssocConstraintNodeData::RigidSet { geometry_ids, .. } => {
            rigid_set_references(document, geometry_ids, refs)
        }
        AssocConstraintNodeData::Composite {
            owned_constraint_ids,
            ..
        } if kind == ConstraintKind::Smooth => {
            let mut endpoints: Vec<ParametricRef> = owned_constraint_ids
                .iter()
                .filter_map(|id| group.nodes.iter().find(|child| child.node_id == *id))
                .find(|child| {
                    child
                        .class_name
                        .eq_ignore_ascii_case("AcPointCoincidenceConstraint")
                })
                .map(|child| {
                    child
                        .connections
                        .iter()
                        .filter_map(|id| refs.get(id).copied())
                        .collect()
                })
                .unwrap_or_default();
            if let Some(target) = endpoints.get(1).copied() {
                let segment = owned_constraint_ids
                    .iter()
                    .filter_map(|id| group.nodes.iter().find(|child| child.node_id == *id))
                    .filter(|child| {
                        child.class_name.eq_ignore_ascii_case("AcTangentConstraint")
                    })
                    .flat_map(|child| child.connections.iter())
                    .filter_map(|id| refs.get(id).copied())
                    .find(|reference| {
                        reference.entity == target.entity
                            && reference.segment_index().is_some()
                    });
                if let Some(segment) = segment {
                    endpoints.push(segment);
                }
            }
            (endpoints, Vec::new())
        }
        _ => (
            node.connections
                .iter()
                .filter_map(|id| refs.get(id).copied())
                .collect(),
            Vec::new(),
        ),
    }
}

/// Whether a constraint of `kind` can bind that many targets.
fn valid_target_count(kind: ConstraintKind, targets: usize, rigid_points: usize) -> bool {
    match kind {
        ConstraintKind::Horizontal | ConstraintKind::Vertical => matches!(targets, 1 | 2),
        ConstraintKind::Fixed | ConstraintKind::Radius | ConstraintKind::Diameter => targets == 1,
        ConstraintKind::Symmetric | ConstraintKind::Angle3Point => targets == 3,
        ConstraintKind::DistanceDirected => matches!(targets, 2 | 3),
        ConstraintKind::EqualDistance => targets == 4,
        ConstraintKind::RigidSet => targets > 0 && rigid_points >= 2,
        ConstraintKind::Smooth => matches!(targets, 2 | 3),
        _ => targets == 2,
    }
}

/// The value a dimensional constraint node holds its geometry to.
fn node_driving_value(
    document: &Document,
    data: &AssocConstraintNodeData,
    parameter_table: &mut ParameterTable,
) -> Option<DrivingValue> {
    match data {
        AssocConstraintNodeData::Angle {
            value_dependency, ..
        }
        | AssocConstraintNodeData::Distance {
            value_dependency, ..
        }
        | AssocConstraintNodeData::RadiusDiameter {
            value_dependency, ..
        } => driving_value(document, *value_dependency, parameter_table),
        _ => None,
    }
}

/// The dimension that shows a dimensional constraint node.
fn node_dimension(document: &Document, data: &AssocConstraintNodeData) -> Option<Handle> {
    match data {
        AssocConstraintNodeData::Angle {
            dimension_dependency,
            ..
        }
        | AssocConstraintNodeData::Distance {
            dimension_dependency,
            ..
        }
        | AssocConstraintNodeData::RadiusDiameter {
            dimension_dependency,
            ..
        } => dependency_dimension(document, *dimension_dependency),
        _ => None,
    }
}

/// The world direction a horizontal or vertical constraint node measures along.
fn node_axis_direction(
    group: &Assoc2dConstraintGroup,
    node: &AssocConstraintNode,
) -> Option<Vector3> {
    let datum_id = match &node.data {
        AssocConstraintNodeData::Parallel {
            datum_line_index, ..
        } => *datum_line_index,
        _ => None,
    };
    let local_direction = datum_id.and_then(|datum_id| {
        group.nodes.iter().find_map(|datum| {
            (datum.node_id == datum_id)
                .then_some(&datum.data)
                .and_then(|data| match data {
                    AssocConstraintNodeData::Line { direction, .. } => {
                        Some(*direction)
                    }
                    _ => None,
                })
        })
    });
    local_direction.and_then(|local| work_plane_vector(&group.work_plane, local))
}

pub(in crate::scene) fn native_constraint_set(
    document: &Document,
    owner: Handle,
    parameters: &mut ParameterTable,
) -> Option<ParametricConstraintSet> {
    let groups: Vec<_> = native_group_handles(document, owner)
        .into_iter()
        .filter_map(|handle| match document.objects.get(&handle) {
            Some(ObjectType::Associative(AssociativeObject {
                data: AssociativeData::ConstraintGroup(group),
                ..
            })) => Some((handle, group, group_requires_preservation(document, group))),
            _ => None,
        })
        .collect();
    let scope = if owner == document.header.model_space_block_handle {
        ParametricScope::ModelSpace
    } else {
        ParametricScope::Block(owner)
    };
    let mut set = ParametricConstraintSet::new(scope);
    if matches!(scope, ParametricScope::Block(_)) {
        if let Some(network) = native_scope_network_handle(document, owner) {
            read_local_parameters(document, network, &mut set.local_parameters);
        }
    }
    for (group_handle, group, retained) in groups {
        if retained {
            set.retained_standard_groups.push(group_handle);
        }
        let refs = group_references(document, group);

        for node in &group.nodes {
            let Some(kind) = constraint_kind(node) else {
                continue;
            };
            if owning_composite(&node.data).is_some_and(|owner| owner != 0) {
                continue;
            }
            if constraint_is_implied(&node.data) {
                continue;
            }
            let enabled = constraint_is_active(&node.data);
            let (targets, rigid_points) = constraint_targets(document, group, node, kind, &refs);
            if matches!(
                kind,
                ConstraintKind::PointOnCurve | ConstraintKind::CenterPoint
            ) && targets.len() == 2
                && targets[0].entity == targets[1].entity
            {
                continue;
            }
            let parameter_table = if matches!(scope, ParametricScope::Block(_)) {
                &mut set.local_parameters
            } else {
                &mut *parameters
            };
            let driving = node_driving_value(document, &node.data, parameter_table);
            if !valid_target_count(kind, targets.len(), rigid_points.len()) {
                continue;
            }
            if matches!(
                kind,
                ConstraintKind::Distance
                    | ConstraintKind::DistanceX
                    | ConstraintKind::DistanceY
                    | ConstraintKind::DistanceDirected
                    | ConstraintKind::Angle
                    | ConstraintKind::Angle3Point
                    | ConstraintKind::Radius
                    | ConstraintKind::Diameter
            ) && driving.is_none()
            {
                continue;
            }
            let dimension = node_dimension(document, &node.data);
            let id = set.add(kind, targets, driving);
            if let Some(dimension) = dimension {
                set.dimensions.insert(id, dimension);
            }
            if let Some(constraint) = set.constraints.last_mut() {
                constraint.enabled = enabled;
                constraint.rigid_points = rigid_points;
                if matches!(kind, ConstraintKind::Horizontal | ConstraintKind::Vertical) {
                    if let Some(world) = node_axis_direction(group, node) {
                        constraint.axis_direction = Some(world);
                    }
                }
                if let AssocConstraintNodeData::Distance {
                    direction_type,
                    distance,
                    ..
                } = &node.data
                {
                    constraint.distance_direction_type = *direction_type;
                    constraint.distance_direction = *distance;
                }
                if let AssocConstraintNodeData::Angle { sector_type, .. } = &node.data {
                    constraint.angle_sector = *sector_type;
                }
                if retained {
                    constraint.native_origin = Some(NativeConstraintOrigin {
                        group: group_handle,
                        node: node.node_id,
                    });
                }
            }
        }
    }
    (!set.constraints.is_empty()
        || !set.retained_standard_groups.is_empty()
        || !set.local_parameters.is_empty())
    .then_some(set)
}
