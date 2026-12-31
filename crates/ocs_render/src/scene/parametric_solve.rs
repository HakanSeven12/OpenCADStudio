//! Builds and solves two-dimensional parametric constraints through the geometry kernel.
//! Unsupported entity shapes, invalid target values, and incompatible planes are skipped.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use document::entities::EntityType;
use document::types::{Handle, Vector3};

use ocs_constraints::constraints::angle_distance::L2LAngle;
use ocs_constraints::constraints::bspline::{Coord as SplineCoord, PointOnBSpline};
use ocs_constraints::constraints::circle_arc::{C2LDistance, P2CDistance, TangentCircumf};
use ocs_constraints::constraints::conic::{
    EqualMajorAxesConic, PointOnEllipse, TangentEllipseLine,
};
use ocs_constraints::constraints::curve_generic::{BoundedArcValue, CurveValue};
use ocs_constraints::constraints::point_line::{
    CenterOfGravity, Difference, Equal, EqualLineLength, MidpointOnLine, P2PDistance,
    Parallel as ParallelConstraint, Perpendicular as PerpendicularConstraint, PointOnLine,
    ProjectedDistance, ProjectedDistanceAlongLine, SymmetricLineDirections,
};
use ocs_constraints::constraints::Constraint;
use ocs_constraints::geo::{
    Arc as GArc, BSpline as GBSpline, Circle as GCircle, Conic as GConic, Ellipse as GEllipse,
    Line as GLine, Point as GPoint,
};
use ocs_constraints::diagnosis::RedundancyKind;
use ocs_constraints::solvers::dogleg::solve_dl;
use ocs_constraints::solvers::lm::solve_lm;
use ocs_constraints::solvers::SolveStatus;
use ocs_constraints::subsystem::SubSystem;
use ocs_constraints::system::System;
use ocs_constraints::util::{ParamId, ParamStore};

use super::named_parameters::ParameterTable;
use super::parametric_constraints::{
    angle_sector, distance_direction_type, ConstraintId, ConstraintKind, DirectionalAxis,
    ParametricConstraint, ParametricRef,
};
use super::{ChangeKind, Scene};

mod geom;
use geom::{as_circle_or_line, register_entity, register_entity_geom, CircleOrLine, EntityGeom};

mod sketch;
use sketch::{retain_segment_length, Sketch};

mod build;
use build::BuildInputs;

mod scope;
pub(super) use scope::{solve_scope, SolveRequest};

mod write_back;

mod smooth;
use smooth::{apply_smooth_constraints, smooth_refs, smooth_refs_share_plane, smooth_target_jet};

pub mod status;

const PLANE_EPS: f64 = 1e-9;

fn is_world_z(normal: document::types::Vector3) -> bool {
    normal.x.abs() <= PLANE_EPS
        && normal.y.abs() <= PLANE_EPS
        && (normal.z - 1.0).abs() <= PLANE_EPS
}

/// Returns the world-XY plane elevation supported by the current 2D bridge.
fn entity_plane_z(entity: &EntityType) -> Option<f64> {
    let z = match entity {
        EntityType::Point(point) if is_world_z(point.normal) => point.location.z,
        EntityType::Insert(insert) if is_world_z(insert.normal) => insert.insert_point.z,
        EntityType::Text(text) if is_world_z(text.normal) => text.insertion_point.z,
        EntityType::MText(text) if is_world_z(text.normal) => text.insertion_point.z,
        EntityType::AttributeDefinition(attribute) if is_world_z(attribute.normal) => {
            attribute.insertion_point.z
        }
        EntityType::AttributeEntity(attribute) if is_world_z(attribute.normal) => {
            attribute.insertion_point.z
        }
        EntityType::Table(table) if is_world_z(table.normal) => table.insertion_point.z,
        EntityType::Line(line)
            if is_world_z(line.normal) && (line.start.z - line.end.z).abs() <= PLANE_EPS =>
        {
            line.start.z
        }
        EntityType::Ray(ray)
            if ray.direction.z.abs() <= PLANE_EPS && ray.base_point.z.is_finite() =>
        {
            ray.base_point.z
        }
        EntityType::XLine(line)
            if line.direction.z.abs() <= PLANE_EPS && line.base_point.z.is_finite() =>
        {
            line.base_point.z
        }
        EntityType::Circle(circle) if is_world_z(circle.normal) => circle.center.z,
        EntityType::Arc(arc) if is_world_z(arc.normal) => arc.center.z,
        EntityType::Ellipse(ellipse)
            if is_world_z(ellipse.normal) && ellipse.major_axis.z.abs() <= PLANE_EPS =>
        {
            ellipse.center.z
        }
        EntityType::Spline(spline) => {
            let curve = crate::entities::spline::nurbs3(spline)?;
            let first = *curve.control_points().first()?;
            if !curve
                .control_points()
                .iter()
                .all(|point| (point[2] - first[2]).abs() <= PLANE_EPS)
            {
                return None;
            }
            first[2]
        }
        EntityType::LwPolyline(polyline) if is_world_z(polyline.normal) => {
            let points = super::dimension_assoc::source_points(entity);
            let first = *points.first()?;
            if !points
                .iter()
                .all(|point| (point.z - first.z).abs() <= PLANE_EPS)
            {
                return None;
            }
            first.z
        }
        EntityType::Polyline2D(polyline) if is_world_z(polyline.normal) => {
            let points = super::dimension_assoc::source_points(entity);
            let first = *points.first()?;
            if !points
                .iter()
                .all(|point| (point.z - first.z).abs() <= PLANE_EPS)
            {
                return None;
            }
            first.z
        }
        _ => return None,
    };
    z.is_finite().then_some(z)
}

fn refs_share_supported_plane(document: &document::Document, refs: &[ParametricRef]) -> bool {
    let mut plane_z = None;
    for reference in refs {
        let Some(entity) = document.get_entity(reference.entity) else {
            return false;
        };
        let Some(z) = entity_plane_z(entity) else {
            return false;
        };
        if plane_z.is_some_and(|expected: f64| (expected - z).abs() > PLANE_EPS) {
            return false;
        }
        plane_z = Some(z);
    }
    plane_z.is_some()
}

fn concentric_reference_geometry(
    document: &document::Document,
    reference: ParametricRef,
) -> Option<(Vector3, ocs_geom::space::Plane)> {
    let marker = reference.marker?;
    if marker != -3 && reference.segment_center_index().is_none() {
        return None;
    }
    let entity = document.get_entity(reference.entity)?;
    let center = super::parametric_constraints::resolve_point(entity, marker)?;
    let plane = crate::entities::curve::entity_curve(entity)?.plane;
    Some((center, plane))
}

fn concentric_refs_share_plane(document: &document::Document, refs: &[ParametricRef]) -> bool {
    let [first, second] = refs else {
        return false;
    };
    if first == second {
        return false;
    }
    let Some((first_center, first_plane)) = concentric_reference_geometry(document, *first) else {
        return false;
    };
    let Some((second_center, second_plane)) = concentric_reference_geometry(document, *second)
    else {
        return false;
    };
    let (Some(first_normal), Some(second_normal)) = (first_plane.normal(), second_plane.normal())
    else {
        return false;
    };
    let parallel = (first_normal[0] * second_normal[0]
        + first_normal[1] * second_normal[1]
        + first_normal[2] * second_normal[2])
        .abs()
        >= 1.0 - 1.0e-9;
    let points = [
        first_plane.origin,
        second_plane.origin,
        [first_center.x, first_center.y, first_center.z],
        [second_center.x, second_center.y, second_center.z],
    ];
    let tolerance = ocs_geom::space::coplanarity_tolerance(&points);
    parallel
        && first_plane
            .distance_to(second_plane.origin)
            .is_some_and(|distance| distance.abs() <= tolerance)
        && first_plane
            .distance_to([second_center.x, second_center.y, second_center.z])
            .is_some_and(|distance| distance.abs() <= tolerance)
}

fn ref_is_driven(driven: &[ParametricRef], reference: ParametricRef) -> bool {
    driven.iter().any(|candidate| {
        candidate.entity == reference.entity
            && (candidate.marker == reference.marker || candidate.marker.is_none())
    })
}

fn apply_spatial_concentric_constraints(
    document: &document::Document,
    constraints: &[&ParametricConstraint],
    driven_refs: &[ParametricRef],
    initial_fixed_refs: &[ParametricRef],
    results: &mut Vec<(Handle, EntityType)>,
) {
    let current_entity = |handle: Handle, results: &[(Handle, EntityType)]| {
        results
            .iter()
            .rev()
            .find(|(candidate, _)| *candidate == handle)
            .map(|(_, entity)| entity.clone())
            .or_else(|| document.get_entity(handle).cloned())
    };

    let mut handles = Vec::<Handle>::new();
    let mut relations = Vec::new();
    let mut fixed = Vec::new();
    let mut points = Vec::new();
    for constraint in constraints.iter().filter(|constraint| {
        constraint.enabled
            && constraint.kind == ConstraintKind::Concentric
            && !refs_share_supported_plane(document, &constraint.refs)
            && concentric_refs_share_plane(document, &constraint.refs)
    }) {
        let [first, second] = constraint.refs.as_slice() else {
            continue;
        };
        if first.entity == second.entity {
            continue;
        }
        let (Some(first_entity), Some(second_entity)) = (
            current_entity(first.entity, results),
            current_entity(second.entity, results),
        ) else {
            continue;
        };
        let (Some(first_marker), Some(second_marker)) = (first.marker, second.marker) else {
            continue;
        };
        let (Some(first_center), Some(second_center)) = (
            super::parametric_constraints::resolve_point(&first_entity, first_marker),
            super::parametric_constraints::resolve_point(&second_entity, second_marker),
        ) else {
            continue;
        };
        let first_index = handles
            .iter()
            .position(|handle| *handle == first.entity)
            .unwrap_or_else(|| {
                handles.push(first.entity);
                handles.len() - 1
            });
        let second_index = handles
            .iter()
            .position(|handle| *handle == second.entity)
            .unwrap_or_else(|| {
                handles.push(second.entity);
                handles.len() - 1
            });
        let first_point = [first_center.x, first_center.y, first_center.z];
        let second_point = [second_center.x, second_center.y, second_center.z];
        relations.push((first_index, first_point, second_index, second_point));
        points.extend([first_point, second_point]);
        if ref_is_driven(driven_refs, *first) || ref_is_driven(initial_fixed_refs, *first) {
            fixed.push(first_index);
        }
        if ref_is_driven(driven_refs, *second) || ref_is_driven(initial_fixed_refs, *second) {
            fixed.push(second_index);
        }
    }
    if relations.is_empty() {
        return;
    }
    fixed.sort_unstable();
    fixed.dedup();
    let tolerance = ocs_geom::space::coplanarity_tolerance(&points).max(MOVE_EPS);
    let Some(translations) =
        ocs_geom::space::solve_rigid_point_coincidence(handles.len(), &relations, &fixed, tolerance)
    else {
        return;
    };
    for (handle, translation) in handles.into_iter().zip(translations) {
        let translation = glam::DVec3::from_array(translation);
        if translation.length() <= tolerance {
            continue;
        }
        let Some(mut entity) = current_entity(handle, results) else {
            continue;
        };
        crate::entities::dispatch::apply_transform(
            &mut entity,
            &crate::entities::transform::EntityTransform::Translate(translation),
        );
        if let Some((_, current)) = results
            .iter_mut()
            .find(|(candidate, _)| *candidate == handle)
        {
            *current = entity;
        } else {
            results.push((handle, entity));
        }
    }
}

fn resolved_target(params: &ParameterTable, constraint: &ParametricConstraint) -> Option<f64> {
    let value = constraint.driving_param.as_ref()?.resolve(params).ok()?;
    if !value.is_finite() {
        return None;
    }
    // A dimensional distance keeps its sign in the parameter but measures
    // its magnitude, as the reference does (`d1=-50` shortens the line to
    // 50; `0` folds the points together).
    // A radius or diameter likewise (`rad1=-20` is a radius of 20); zero is
    // no circle at all.
    match constraint.kind {
        ConstraintKind::Distance => Some(value.abs()),
        ConstraintKind::Radius | ConstraintKind::Diameter => (value != 0.0).then(|| value.abs()),
        _ => Some(value),
    }
}

fn oriented_distance(target: f64, current_projection: f64) -> f64 {
    if target >= 0.0 && current_projection < 0.0 {
        -target
    } else {
        target
    }
}

fn retained_tangent_side(
    document: &document::Document,
    retained_before: &HashMap<Handle, std::sync::Arc<EntityType>>,
    constraint: &ParametricConstraint,
) -> Option<bool> {
    let [a, b] = constraint.refs.as_slice() else {
        return None;
    };
    if constraint.kind != ConstraintKind::Tangent
        || !retained_before.contains_key(&a.entity) && !retained_before.contains_key(&b.entity)
    {
        return None;
    }
    let curve = |reference: ParametricRef| {
        let entity = retained_before
            .get(&reference.entity)
            .map(|entity| entity.as_ref())
            .or_else(|| document.get_entity(reference.entity))?;
        let curve = crate::entities::curve::entity_curve_xy(entity)?;
        reference
            .segment_index()
            .map(|index| curve.segments().into_iter().nth(index))
            .unwrap_or(Some(curve))
    };
    let circle_center = |curve: &ocs_geom::geom2d::Curve| match curve {
        ocs_geom::geom2d::Curve::Circle(circle) => Some(circle.centre),
        ocs_geom::geom2d::Curve::Arc(arc) => Some(arc.centre),
        _ => None,
    };
    let (a, b) = (curve(*a)?, curve(*b)?);
    let (line, center) = a
        .as_ray()
        .zip(circle_center(&b))
        .or_else(|| b.as_ray().zip(circle_center(&a)))?;
    let ([x1, y1], [dx, dy]) = line;
    Some(dx * (center[1] - y1) - dy * (center[0] - x1) >= 0.0)
}

/// A solve result with no extent left — the only way the solver could
/// honour every constraint after an edit that contradicted them.
fn collapsed_by_solve(entity: &EntityType) -> bool {
    const EPS: f64 = 1.0e-9;
    match entity {
        EntityType::Line(line) => (line.end - line.start).length() <= EPS,
        EntityType::Circle(circle) => circle.radius <= EPS,
        EntityType::Arc(arc) => arc.radius <= EPS,
        _ => false,
    }
}

const MOVE_EPS: f64 = 1e-9;
/// The fixpoint gate for `solve_scope`: a scope whose every constraint row
/// already evaluates to zero at the current values is not iterated at all.
/// Mirrors the kernel solvers' own convergence tolerance (`TOLF = 1e-10` in
/// `ocs_constraints::solvers::dogleg`, the bound `solve_dl` exits on) so
/// "already converged" means exactly what the solver itself would conclude.
const FIXPOINT_TOLF: f64 = 1.0e-10;
/// How far a constraint may be off after a solve and still count as held.
const SATISFIED_TOL: f64 = 1.0e-7;

fn retained_line_length(entity: &EntityType, segment: Option<usize>) -> Option<f64> {
    match (entity, segment) {
        (EntityType::Line(line), None) => Some((line.end - line.start).length()),
        (EntityType::Text(_) | EntityType::MText(_), None) => {
            let reference = ParametricRef::text_baseline(entity.common().handle);
            let [start, end] =
                super::parametric_constraints::directional_axis_endpoints(entity, reference)?;
            Some((end - start).length())
        }
        (EntityType::LwPolyline(polyline), Some(index)) => {
            let world = crate::entities::curve::lwpolyline_world_xy(polyline)?;
            let a = world.vertices.get(index)?.location;
            let b = if let Some(vertex) = world.vertices.get(index + 1) {
                vertex.location
            } else if world.is_closed {
                world.vertices.first()?.location
            } else {
                return None;
            };
            Some((b - a).length())
        }
        (EntityType::Polyline2D(polyline), Some(index)) => {
            let a = polyline.vertices.get(index)?.location;
            let b = if let Some(vertex) = polyline.vertices.get(index + 1) {
                vertex.location
            } else if polyline.is_closed() {
                polyline.vertices.first()?.location
            } else {
                return None;
            };
            Some((b - a).length())
        }
        _ => None,
    }
}

fn retained_radius(entity: &EntityType) -> Option<f64> {
    match entity {
        EntityType::Circle(circle) => Some(circle.radius),
        EntityType::Arc(arc) => Some(arc.radius),
        _ => None,
    }
}

/// Visit vertices and segments in stored drawing order, including the closing edge last.
fn polyline_ref_order(
    document: &document::Document,
    reference: ParametricRef,
) -> Option<(u64, usize)> {
    if !matches!(
        document.get_entity(reference.entity),
        Some(EntityType::LwPolyline(_) | EntityType::Polyline2D(_))
    ) {
        return None;
    }
    let position = if let Some(index) = reference
        .segment_index()
        .or_else(|| reference.segment_midpoint_index())
        .or_else(|| reference.segment_center_index())
    {
        2 * index + 1
    } else {
        2 * usize::try_from(reference.marker?).ok()?
    };
    Some((reference.entity.value(), position))
}

fn constraints_in_drawing_order<'a>(
    document: &document::Document,
    constraints: &[&'a ParametricConstraint],
) -> Vec<&'a ParametricConstraint> {
    let mut constraints: Vec<_> = constraints.to_vec();
    // A relation is visited when its last referenced element is reached.
    // Keep reference roles and persisted constraint IDs unchanged.
    constraints.sort_by_cached_key(|constraint| {
        constraint
            .refs
            .iter()
            .filter_map(|reference| polyline_ref_order(document, *reference))
            .max()
    });
    constraints
}

/// Replays sweeping `pairs` in order until a sweep changes nothing, where a
/// pair with exactly one side in `known` teaches it the other side. Returns
/// the firings in sweep order as `(pair index, the second side was learned)`.
/// A pair is revisited only when one of its sides is learned, at the place
/// the next sweep would reach it, so a chain running against the sweep costs
/// one visit per link instead of one sweep per link.
fn propagate_in_sweep_order<K: Copy + Eq + std::hash::Hash>(
    pairs: &[(K, K)],
    known: &mut HashSet<K>,
) -> Vec<(usize, bool)> {
    use std::cmp::Reverse;
    let mut incident: HashMap<K, Vec<usize>> = HashMap::new();
    let mut due = std::collections::BinaryHeap::new();
    for (index, &(a, b)) in pairs.iter().enumerate() {
        incident.entry(a).or_default().push(index);
        if b != a {
            incident.entry(b).or_default().push(index);
        }
        if known.contains(&a) != known.contains(&b) {
            due.push(Reverse((0usize, index)));
        }
    }
    let mut fired = Vec::new();
    while let Some(Reverse((sweep, index))) = due.pop() {
        let (a, b) = pairs[index];
        let (learned, second) = match (known.contains(&a), known.contains(&b)) {
            (true, false) => (b, true),
            (false, true) => (a, false),
            _ => continue,
        };
        known.insert(learned);
        fired.push((index, second));
        for &next in &incident[&learned] {
            let at = if next > index { sweep } else { sweep + 1 };
            due.push(Reverse((at, next)));
        }
    }
    fired
}

/// Propagate explicit axis constraints through parallel/perpendicular relations.
fn constrained_line_axes(constraints: &[&ParametricConstraint]) -> HashMap<ParametricRef, bool> {
    let mut axes = HashMap::new();
    for c in constraints.iter().filter(|c| c.enabled) {
        if let [reference] = c.refs.as_slice() {
            if matches!(
                c.kind,
                ConstraintKind::Horizontal | ConstraintKind::Vertical
            ) {
                let fallback = if c.kind == ConstraintKind::Vertical {
                    Vector3::UNIT_Y
                } else {
                    Vector3::UNIT_X
                };
                let direction = c.axis_direction.unwrap_or(fallback);
                let length = direction.x.hypot(direction.y);
                if length > 1.0e-12 {
                    let (x, y) = (direction.x.abs() / length, direction.y.abs() / length);
                    if x >= 1.0 - 1.0e-10 {
                        axes.insert(*reference, false);
                    } else if y >= 1.0 - 1.0e-10 {
                        axes.insert(*reference, true);
                    }
                }
            }
        }
    }
    let relations: Vec<(ParametricRef, ParametricRef, bool)> = constraints
        .iter()
        .filter(|c| {
            c.enabled
                && matches!(
                    c.kind,
                    ConstraintKind::Parallel
                        | ConstraintKind::Perpendicular
                        | ConstraintKind::Colinear
                )
        })
        .filter_map(|c| match c.refs.as_slice() {
            [a, b] => Some((*a, *b, c.kind == ConstraintKind::Perpendicular)),
            _ => None,
        })
        .collect();
    let pairs: Vec<_> = relations.iter().map(|&(a, b, _)| (a, b)).collect();
    let mut known: HashSet<ParametricRef> = axes.keys().copied().collect();
    for (index, second) in propagate_in_sweep_order(&pairs, &mut known) {
        let (a, b, perpendicular) = relations[index];
        let (from, to) = if second { (a, b) } else { (b, a) };
        let axis = axes[&from] ^ perpendicular;
        axes.entry(to).or_insert(axis);
    }
    axes
}

impl Scene {
    /// Rejects constraints the 2D kernel bridge cannot represent before they
    /// are persisted or reported as applied.
    pub fn validate_parametric_constraint(
        &self,
        kind: ConstraintKind,
        refs: &[ParametricRef],
        driving_param: Option<&super::named_parameters::DrivingValue>,
    ) -> Result<(), &'static str> {
        if kind == ConstraintKind::Smooth {
            let Some((source_ref, target_ref, target_curve_ref)) = smooth_refs(refs) else {
                return Err("Smooth requires one spline endpoint and one target endpoint.");
            };
            if source_ref.entity == target_ref.entity {
                return Err("Smooth requires two different entities.");
            }
            let Some(EntityType::Spline(spline)) = self.session.document.get_entity(source_ref.entity)
            else {
                return Err("Smooth requires an open spline as its first reference.");
            };
            if spline.flags.closed || spline.flags.periodic {
                return Err("Smooth requires an open spline.");
            }
            let endpoint = match source_ref.marker {
                Some(0) => ocs_geom::space::SplineEnd::Start,
                Some(1) => ocs_geom::space::SplineEnd::End,
                _ => return Err("Smooth requires a spline endpoint."),
            };
            let Some(_) = target_ref.marker else {
                return Err("Smooth requires a target endpoint.");
            };
            let Some(target) = self.session.document.get_entity(target_ref.entity) else {
                return Err("Smooth target does not exist.");
            };
            if !smooth_refs_share_plane(&self.session.document, source_ref, target_curve_ref) {
                return Err("Smooth requires both curves to lie on the same plane.");
            }
            let Some(target_jet) = smooth_target_jet(target, target_ref, target_curve_ref) else {
                return Err("The selected target does not support endpoint smoothing.");
            };
            let Some(curve) = crate::entities::spline::nurbs3(spline) else {
                return Err("The selected spline cannot be evaluated.");
            };
            if ocs_geom::space::smooth_nurbs_endpoint(&curve, endpoint, target_jet).is_none() {
                return Err("The selected spline cannot satisfy curvature continuity.");
            }
            return Ok(());
        }
        if kind == ConstraintKind::Concentric {
            if !concentric_refs_share_plane(&self.session.document, refs) {
                return Err("Concentric requires two supported circular curves on the same plane.");
            }
            if !refs_share_supported_plane(&self.session.document, refs) {
                if refs[0].entity == refs[1].entity {
                    return Err(
                        "Concentric cannot move two curved segments of the same object on this plane.",
                    );
                }
                return Ok(());
            }
        }
        if !refs_share_supported_plane(&self.session.document, refs) {
            return Err(
                "Constraint references must be supported entities on the same world-XY plane.",
            );
        }
        let validation_target = match driving_param {
            Some(super::named_parameters::DrivingValue::Named(name))
                if !self.session.named_parameters.contains(name) =>
            {
                Some(super::named_parameters::DrivingValue::Literal(1.0))
            }
            value => value.cloned(),
        };
        let candidate = ParametricConstraint {
            id: 0,
            kind,
            refs: refs.to_vec(),
            driving_param: validation_target,
            enabled: true,
            native_origin: None,
            rigid_points: Vec::new(),
            distance_direction_type: 0,
            distance_direction: None,
            axis_direction: None,
            angle_sector: angle_sector::PARALLEL_COUNTERCLOCKWISE,
        };
        let mut sketch = Sketch::new(&self.session.document);
        if sketch
            .equations(&candidate, &BuildInputs::of(&self.session.named_parameters))
            .is_empty()
        {
            return Err("The selected entities or target value do not support this constraint.");
        }
        Ok(())
    }

    /// Re-solves every constraint scope touched by `changes`. Returns
    /// the resulting `(Handle, ChangeKind::Modified)` entries the same way
    /// `refresh_associative_dimensions`/`_hatches` do, for `bump_entities`
    /// to fold into its own `changes` vec.
    #[allow(dead_code)]
    pub fn refresh_parametric_constraints(
        &mut self,
        changes: &[(Handle, ChangeKind)],
    ) -> Vec<(Handle, ChangeKind)> {
        let refreshed = self.refresh_parametric_constraints_with_policy(changes, &[], false);
        // This entry point reports nothing, so it leaves no moved record for
        // a later solve to inherit.
        self.parametrics.solve_moved.clear();
        refreshed
    }

    #[allow(dead_code)]
    pub fn refresh_parametric_constraints_with_driven(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[ParametricRef],
    ) -> Vec<(Handle, ChangeKind)> {
        self.refresh_parametric_constraints_with_policy(changes, driven_refs, false)
    }

    pub fn refresh_parametric_constraints_with_policy(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[ParametricRef],
        retain_size: bool,
    ) -> Vec<(Handle, ChangeKind)> {
        self.refresh_parametric_constraints_with_originals(changes, driven_refs, retain_size, &[])
    }

    pub fn refresh_parametric_constraints_with_originals(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[ParametricRef],
        retain_size: bool,
        retained_originals: &[(Handle, EntityType)],
    ) -> Vec<(Handle, ChangeKind)> {
        self.refresh_parametric_constraints_with_initial_policy(
            changes,
            driven_refs,
            retain_size,
            retained_originals,
            &[],
        )
    }

    /// `doc(hidden)` public only so `benches/parametric_constraint_refresh.rs`
    /// can time the real per-command-commit production entry point.
    #[doc(hidden)]
    pub fn refresh_parametric_constraints_with_initial_policy(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        driven_refs: &[ParametricRef],
        retain_size: bool,
        retained_originals: &[(Handle, EntityType)],
        initial_fixed_refs: &[ParametricRef],
    ) -> Vec<(Handle, ChangeKind)> {
        self.parametrics.solve_moved.clear();
        let removed_handles: rustc_hash::FxHashSet<Handle> = changes
            .iter()
            .filter_map(|(handle, kind)| (*kind == ChangeKind::Removed).then_some(*handle))
            .collect();
        if !removed_handles.is_empty() {
            self.drop_constraints_of_erased(changes, &removed_handles);
            self.drop_erased_dimensions(&removed_handles);
        }

        // Pre-edit images of everything this transaction touched: what a
        // persistent Fixed pins to, and (under CONSTRAINTSOLVEMODE) what
        // sizes are retained from.
        let mut originals: HashMap<Handle, std::sync::Arc<EntityType>> = self
            .session.undo_recording
            .as_ref()
            .into_iter()
            .flat_map(|recording| recording.before.iter())
            .filter_map(|(handle, entity)| {
                entity
                    .as_ref()
                    .map(|entity| (*handle, std::sync::Arc::clone(entity)))
            })
            .collect();
        for (handle, entity) in retained_originals {
            originals.insert(*handle, std::sync::Arc::new(entity.clone()));
        }
        let retained_before: HashMap<Handle, std::sync::Arc<EntityType>> = if retain_size {
            originals.clone()
        } else {
            HashMap::new()
        };
        let mut result = Vec::new();
        // Inverted touched check: a small change set (the common
        // single-entity edit) still probes each scope's touch index once
        // per change as before, but a bulk change set walks the scope's
        // constraint list once against a hashed change set — O(total refs)
        // per scope instead of O(changes × scope). The two probes are
        // equivalent: `constraints_touching(h).next().is_some()` exists
        // iff some enabled constraint in the scope references `h`.
        let mut changed: Option<rustc_hash::FxHashSet<Handle>> = None;
        for i in 0..self.session.parametric_constraints.len() {
            let set = &self.session.parametric_constraints[i];
            let touched = if changes.len() <= set.constraints.len() {
                changes
                    .iter()
                    .any(|(handle, _)| set.constraints_touching(*handle).next().is_some())
            } else {
                let changed = changed
                    .get_or_insert_with(|| changes.iter().map(|(handle, _)| *handle).collect());
                set.constraints.iter().any(|constraint| {
                    constraint.enabled
                        && constraint
                            .refs
                            .iter()
                            .any(|reference| changed.contains(&reference.entity))
                })
            };
            if !touched {
                continue;
            }
            let view: Vec<&ParametricConstraint> = set.constraints.iter().collect();
            let solve = |retain_lengths: bool| {
                solve_scope(&SolveRequest {
                    document: &self.session.document,
                    drawing_params: &self.session.named_parameters,
                    local_parameters: &set.local_parameters,
                    constraints: &view,
                    driven_refs,
                    retain_size,
                    retain_lengths,
                    retained_before: &retained_before,
                    initial_fixed_refs,
                    originals: &originals,
                    diagnostics: true,
                })
            };
            // Kept lengths are a preference: when holding every edge length
            // leaves the constraints unmet (a second perpendicular on a
            // closed polyline), the edges give way rather than nothing
            // moving at all.
            let Some(solved) = (match solve(true) {
                Some(result) if !result.satisfied => {
                    solve(false).filter(|loose| loose.satisfied).or(Some(result))
                }
                other => other,
            }) else {
                continue;
            };
            let found = (solved.dof, solved.conflicts);
            self.store_diagnosis(i, initial_fixed_refs.is_empty().then_some(found));
            let zero_collapse = self.entities_folded_to_zero(i);
            for (handle, new_entity) in solved.entities {
                // An edit the constraints can only satisfy by collapsing the
                // entity (a rotated line whose start is fixed and direction
                // constrained) is refused: the entity goes back to its
                // pre-edit shape, as the reference does.
                let new_entity = match originals.get(&handle) {
                    Some(original)
                        if collapsed_by_solve(&new_entity)
                            && !collapsed_by_solve(original.as_ref())
                            && !zero_collapse.contains(&handle) =>
                    {
                        original.as_ref().clone()
                    }
                    _ => new_entity,
                };
                self.write_solved(handle, new_entity);
                result.push((handle, ChangeKind::Modified));
            }
        }
        result
    }

    /// Keep what a scope holds for the undo transaction that is open, unless an
    /// earlier change of the same transaction has kept it already.
    fn record_constraints_before(&mut self, index: usize) {
        let scope = self.session.parametric_constraints[index].scope;
        let missing_before = self.session.undo_recording.as_ref().is_some_and(|recording| {
            !recording.parametric_constraints_before.contains_key(&scope)
        });
        if missing_before {
            let before = self.session.parametric_constraints[index].clone();
            self.record_undo_parametric_constraints_before(scope, before);
        }
    }

    /// An erased entity takes its constraints with it instead of leaving
    /// dangling references. Done first,
    /// and unconditionally over every scope (not just ones a `touched`
    /// check would catch), so a scope left with zero constraints after
    /// this doesn't attempt a pointless resolve below.
    ///
    /// Recorded into the *same* undo transaction as the entity removal
    /// that caused it (audit finding: ERASE undo silently lost constraint
    /// state, since `parametric_constraints` lives outside `document`/
    /// `document.objects` and neither of those directories ever saw this
    /// mutation) — one undo press now restores both the entity and its
    /// constraints together.
    ///
    /// The removed-handle → scope-indices map inverts the old per-handle
    /// × per-scope `constraints.iter().any(...)` scans: one pass over
    /// every constraint's refs against a hashed removed-handle set,
    /// replacing O(removed × scopes × constraints) predicate evaluations
    /// with O(constraints + removed + hits). The per-(handle, scope)
    /// record/remove/bump sequence below is unchanged, so the undo
    /// before-image ordering and the epoch-bump count match the scan
    /// exactly. The before-image clone happens only when the recording is
    /// open and this scope has not been recorded yet:
    /// `record_undo_parametric_constraints_before` is first-touch-wins,
    /// so every later hit would have dropped the clone anyway.
    fn drop_constraints_of_erased(
        &mut self,
        changes: &[(Handle, ChangeKind)],
        removed_handles: &rustc_hash::FxHashSet<Handle>,
    ) {
        let mut touching_removed: rustc_hash::FxHashMap<Handle, Vec<usize>> =
            rustc_hash::FxHashMap::default();
        for (index, set) in self.session.parametric_constraints.iter().enumerate() {
            for constraint in set.constraints.iter() {
                for reference in constraint.refs.iter() {
                    if removed_handles.contains(&reference.entity) {
                        let scopes = touching_removed.entry(reference.entity).or_default();
                        if scopes.last() != Some(&index) {
                            scopes.push(index);
                        }
                    }
                }
            }
        }
        let mut orphaned_dimensions: Vec<Handle> = Vec::new();
        let mut orphaned_parameters: Vec<String> = Vec::new();
        for (handle, kind) in changes {
            if *kind != ChangeKind::Removed {
                continue;
            }
            let Some(scopes) = touching_removed.get(handle) else {
                continue;
            };
            for &index in scopes {
                self.record_constraints_before(index);
                self.note_orphans(index, *handle, &mut orphaned_dimensions, &mut orphaned_parameters);
                let removed = self.session.parametric_constraints[index].remove_all_touching(*handle);
                // Erasing an entity deletes its constraints with it — the
                // glyph set changed. Bumped exactly when the removal took
                // something, which is precisely when the old raw-ref
                // predicate held for this (handle, scope) pair.
                if !removed.is_empty() {
                    self.bump_constraints_epoch();
                }
            }
        }
        // The constraint's own records go with it: its dimension is erased
        // and its parameter is dropped only when no surviving constraint
        // reads it. The erase re-enters this refresh, which finds no
        // constraint naming a dimension; its `solve_moved` clear is
        // harmless because this purge runs before the outer solve.
        self.drop_unread_named_parameters(orphaned_parameters);
        if !orphaned_dimensions.is_empty() {
            self.erase_constraint_owned(&orphaned_dimensions);
        }
    }

    /// What the erase of `handle` orphans: the dimension each constraint
    /// drew (not a participant, so nothing else deletes it) and
    /// the parameter it drives.
    fn note_orphans(
        &self,
        index: usize,
        handle: Handle,
        orphaned_dimensions: &mut Vec<Handle>,
        orphaned_parameters: &mut Vec<String>,
    ) {
        let set = &self.session.parametric_constraints[index];
        for constraint in &set.constraints {
            if !constraint
                .refs
                .iter()
                .any(|reference| reference.entity == handle)
            {
                continue;
            }
            if let Some(dimension) = set.dimensions.get(&constraint.id).copied() {
                if !orphaned_dimensions.contains(&dimension) {
                    orphaned_dimensions.push(dimension);
                }
            }
            if let Some(crate::scene::named_parameters::DrivingValue::Named(name)) =
                &constraint.driving_param
            {
                if !orphaned_parameters.contains(name) {
                    orphaned_parameters.push(name.clone());
                }
            }
        }
    }

    /// A dimension erased on its own leaves its set pointing at a handle
    /// that is gone; a later block save rejects a dimension it cannot find.
    fn drop_erased_dimensions(&mut self, removed_handles: &rustc_hash::FxHashSet<Handle>) {
        let stale: Vec<usize> = self
            .session.parametric_constraints
            .iter()
            .enumerate()
            .filter(|(_, set)| {
                set.dimensions
                    .values()
                    .any(|dimension| removed_handles.contains(dimension))
            })
            .map(|(index, _)| index)
            .collect();
        for index in stale {
            self.record_constraints_before(index);
            self.session.parametric_constraints[index]
                .dimensions
                .retain(|_, dimension| !removed_handles.contains(dimension));
            // The glyph set counts constraints without a dimension, so a
            // dropped entry changes which badges are drawn.
            self.bump_constraints_epoch();
        }
    }

    /// Set the degrees of freedom and the conflicts of a scope; None where the
    /// solve held an entity only for its first placement.
    fn store_diagnosis(
        &mut self,
        i: usize,
        found: Option<(usize, Vec<(ConstraintId, RedundancyKind)>)>,
    ) {
        let set = &mut self.session.parametric_constraints[i];
        let (dof, conflicts) = match found {
            Some((dof, conflicts)) => (Some(dof), conflicts),
            None => (None, Vec::new()),
        };
        set.dof = dof;
        if set.conflicts != conflicts {
            set.conflicts = conflicts;
            // Conflict badges render on the glyphs themselves.
            self.bump_constraints_epoch();
        }
    }

    /// The entities a dimensional constraint set to zero means to collapse.
    fn entities_folded_to_zero(&self, i: usize) -> HashSet<Handle> {
        let set = &self.session.parametric_constraints[i];
        let params = if set.local_parameters.is_empty() {
            &self.session.named_parameters
        } else {
            &set.local_parameters
        };
        set.constraints
            .iter()
            .filter(|c| {
                c.enabled
                    && c.kind == ConstraintKind::Distance
                    && resolved_target(params, c).is_some_and(|v| v.abs() <= f64::EPSILON)
            })
            .flat_map(|c| c.refs.iter().map(|r| r.entity))
            .collect()
    }

    fn write_solved(&mut self, handle: Handle, new_entity: EntityType) {
        let before = self.session.document.get_entity_arc(handle);
        // A handle the solve names but the document no longer holds is
        // not geometry the solve moved.
        let moved = before
            .as_deref()
            .is_some_and(|before| before != &new_entity);
        if let Some(before) = before {
            self.record_undo_before(handle, Some(before));
        }
        if let Some(slot) = self.session.document.get_entity_mut(handle) {
            *slot = new_entity;
        }
        if moved {
            self.parametrics.solve_moved.push(handle);
        }
    }

    /// Re-solves touched scopes during a grip drag without mutating the
    /// document or recording undo. The caller owns preview write-back and the
    /// final gesture history entry.
    ///
    /// `doc(hidden)` public only so `benches/parametric_preview_solve.rs`
    /// can time the real per-move production entry point.
    #[doc(hidden)]
    pub fn solve_parametric_constraints_preview(
        &self,
        touched: &[Handle],
        driven_refs: &[ParametricRef],
        retain_size: bool,
        retained_originals: &[(Handle, EntityType)],
    ) -> Vec<(Handle, EntityType)> {
        if self.session.parametric_constraints.is_empty() || touched.is_empty() {
            return Vec::new();
        }
        let retained_before: HashMap<Handle, std::sync::Arc<EntityType>> = retained_originals
            .iter()
            .map(|(handle, entity)| (*handle, std::sync::Arc::new(entity.clone())))
            .collect();
        let mut result = Vec::new();
        for set in &self.session.parametric_constraints {
            let is_touched = touched
                .iter()
                .any(|handle| set.constraints_touching(*handle).next().is_some());
            if !is_touched {
                continue;
            }
            let connected = self.parametric_connected_handles(set.scope, touched, true);
            // Borrowed view of just the connected component — `solve_scope`
            // takes the constraint slice directly, so the previous deep
            // clone of the whole `ParametricConstraintSet` per mouse move is
            // gone.
            let component: Vec<&ParametricConstraint> = set
                .constraints
                .iter()
                .filter(|constraint| {
                    constraint
                        .refs
                        .iter()
                        .any(|reference| connected.contains(&reference.entity))
                })
                .collect();
            // `diagnostics = false`: the preview discards DOF/conflicts (the
            // commit path recomputes and stores them for the badges), so the
            // per-move `diagnose`/`classify_redundant` work is skipped.
            let Some(solved) = solve_scope(&SolveRequest {
                document: &self.session.document,
                drawing_params: &self.session.named_parameters,
                local_parameters: &set.local_parameters,
                constraints: &component,
                driven_refs,
                retain_size,
                retain_lengths: false,
                retained_before: &retained_before,
                initial_fixed_refs: &[],
                originals: &retained_before,
                diagnostics: false,
            }) else {
                continue;
            };
            result.extend(solved.entities);
        }
        result
    }
}

#[cfg(test)]
mod tests;
