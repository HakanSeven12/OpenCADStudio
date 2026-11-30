use crate::scene::parametric_solve::*;
use crate::scene::named_parameters::DrivingValue;
use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricConstraint, ParametricConstraintSet, ParametricRef,
        ParametricScope,
    };
use crate::scene::{ChangeKind, Scene};
use document::entities::EntityType;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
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
use ocs_constraints::solvers::dogleg::solve_dl;
use ocs_constraints::solvers::lm::solve_lm;
use ocs_constraints::solvers::SolveStatus;
use ocs_constraints::system::System;
use ocs_constraints::util::ParamId;
use crate::scene::named_parameters::ParameterTable;

/// A constraint addition's solve can move geometry the command never
/// named. The scene records exactly that geometry: never the command's own
/// entities, and never an annotation whose label merely refreshed.
#[test]
fn a_constraint_add_records_only_the_geometry_it_moves_outside_the_command() {
    use crate::modules::annotate::linear_dim::linear_dimension_entity;

    let long = document::Handle::new(1);
    let label = document::Handle::new(2);
    let constrained = document::Handle::new(3);
    let mut scene = Scene::new();
    let mut line = document::entities::Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(200.0, 0.0, 0.0),
    );
    line.common.handle = long;
    scene.session.document.add_entity(EntityType::Line(line)).unwrap();
    let mut other = document::entities::Line::from_points(
        Vector3::new(0.0, 50.0, 0.0),
        Vector3::new(10.0, 60.0, 0.0),
    );
    other.common.handle = constrained;
    scene.session.document.add_entity(EntityType::Line(other)).unwrap();
    // A dynamic dimension on the long line. The solve refreshes its label,
    // but a label is not geometry the solve moved.
    let dimension = linear_dimension_entity(
        glam::DVec3::new(0.0, 0.0, 0.0),
        glam::DVec3::new(200.0, 0.0, 0.0),
        glam::DVec3::new(100.0, -10.0, 0.0),
        glam::DVec3::Y,
        None,
    );
    let mut dimension = match dimension {
        EntityType::Dimension(dimension) => dimension,
        _ => panic!("the builder must return a dimension"),
    };
    dimension.base_mut().common.handle = label;
    dimension.base_mut().common.layer =
        crate::scene::parametric_constraints::DYNAMIC_DIMENSION_LAYER.to_string();
    scene
        .session.document
        .add_entity(EntityType::Dimension(dimension))
        .unwrap();
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    let id = set.add(
        ConstraintKind::DistanceX,
        vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
        Some(DrivingValue::Literal(100.0)),
    );
    set.dimensions.insert(id, label);
    let set = scene.parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(constrained)],
        None,
    );

    scene.bump_entities_after_constraint_added(
        &[(constrained, ChangeKind::Modified)],
        &[],
        false,
        &[],
    );

    // The horizontal constraint moves the named, slanted line as well;
    // only the line nobody named may be reported.
    assert_eq!(
        scene.parametrics.constraint_network_moves,
        vec![long],
        "only the line nobody named is reported"
    );
}
