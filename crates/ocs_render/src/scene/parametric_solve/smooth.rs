//! The smooth (G2) constraint: a spline end that continues another curve.

use super::*;

pub(super) fn smooth_refs(refs: &[ParametricRef]) -> Option<(ParametricRef, ParametricRef, ParametricRef)> {
    match refs {
        [source, target_endpoint] => Some((
            *source,
            *target_endpoint,
            ParametricRef::whole(target_endpoint.entity),
        )),
        [source, target_endpoint, target_curve]
            if target_endpoint.entity == target_curve.entity =>
        {
            Some((*source, *target_endpoint, *target_curve))
        }
        _ => None,
    }
}

fn smooth_target_planar_curve(
    entity: &EntityType,
    curve_reference: ParametricRef,
) -> Option<ocs_geom::space::PlanarCurve> {
    let planar = crate::entities::curve::entity_curve(entity)?;
    let Some(segment) = curve_reference.segment_index() else {
        return (!planar.is_closed()).then_some(planar);
    };
    let curve = planar.curve.segments().into_iter().nth(segment)?;
    Some(ocs_geom::space::PlanarCurve::new(planar.plane, curve))
}

fn smooth_endpoint_parameter(
    entity: &EntityType,
    endpoint_reference: ParametricRef,
    curve: &ocs_geom::space::PlanarCurve,
) -> Option<f64> {
    let marker = endpoint_reference.marker?;
    let endpoint = crate::scene::parametric_constraints::resolve_point(entity, marker)?;
    let endpoint = ocs_geom::space::Vec3::new(endpoint.x, endpoint.y, endpoint.z);
    let start = ocs_geom::space::Vec3::from(curve.point_at(0.0));
    let end = ocs_geom::space::Vec3::from(curve.point_at(1.0));
    Some(if endpoint.distance(start) <= endpoint.distance(end) {
        0.0
    } else {
        1.0
    })
}

pub(super) fn smooth_target_jet(
    entity: &EntityType,
    endpoint_reference: ParametricRef,
    curve_reference: ParametricRef,
) -> Option<ocs_geom::space::CurveJet> {
    if curve_reference.segment_index().is_none() {
        if let EntityType::Spline(spline) = entity {
            let endpoint = match endpoint_reference.marker {
                Some(0) => ocs_geom::space::SplineEnd::Start,
                Some(1) => ocs_geom::space::SplineEnd::End,
                _ => return None,
            };
            let nurbs = crate::entities::spline::nurbs3(spline)?;
            return ocs_geom::space::CurveJet::from_nurbs(&nurbs, endpoint);
        }
    }

    let curve = smooth_target_planar_curve(entity, curve_reference)?;
    let parameter = smooth_endpoint_parameter(entity, endpoint_reference, &curve)?;

    let point = curve.point_at(parameter);
    let tangent = curve.tangent_at(parameter);
    match &curve.curve {
        ocs_geom::geom2d::Curve::Line(_) => ocs_geom::space::CurveJet::linear(point, tangent),
        ocs_geom::geom2d::Curve::Arc(arc) => {
            ocs_geom::space::CurveJet::circular(point, tangent, curve.plane.point_at(arc.centre))
        }
        _ => None,
    }
}

fn smooth_spline_plane(spline: &document::entities::Spline) -> Option<ocs_geom::space::Plane> {
    let source = if crate::entities::spline::uses_fit_method(spline) {
        &spline.fit_points
    } else {
        &spline.control_points
    };
    let origin = source.first()?;
    let origin_vector = ocs_geom::space::Vec3::new(origin.x, origin.y, origin.z);
    let along = source
        .iter()
        .skip(1)
        .map(|point| ocs_geom::space::Vec3::new(point.x, point.y, point.z) - origin_vector)
        .find(|vector| vector.length_squared() > 1.0e-24)?;
    let normal = source
        .iter()
        .skip(1)
        .map(|point| ocs_geom::space::Vec3::new(point.x, point.y, point.z) - origin_vector)
        .map(|vector| along.cross(vector))
        .find(|vector| vector.length_squared() > 1.0e-24)?;
    let plane = ocs_geom::space::Plane::orthonormal(
        origin_vector.to_array(),
        along.to_array(),
        normal.to_array(),
    )?;
    let points: Vec<_> = source
        .iter()
        .map(|point| [point.x, point.y, point.z])
        .collect();
    let tolerance = ocs_geom::space::coplanarity_tolerance(&points);
    source
        .iter()
        .all(|point| plane.contains([point.x, point.y, point.z], tolerance))
        .then_some(plane)
}

fn smooth_entity_plane(
    entity: &EntityType,
    curve_reference: ParametricRef,
) -> Option<ocs_geom::space::Plane> {
    if let EntityType::Spline(spline) = entity {
        return crate::entities::curve::entity_curve(entity)
            .map(|curve| curve.plane)
            .or_else(|| smooth_spline_plane(spline));
    }
    smooth_target_planar_curve(entity, curve_reference).map(|curve| curve.plane)
}

pub(super) fn smooth_refs_share_plane(
    document: &document::Document,
    source_ref: ParametricRef,
    target_curve_ref: ParametricRef,
) -> bool {
    let Some(source_entity) = document.get_entity(source_ref.entity) else {
        return false;
    };
    let Some(source_plane) =
        smooth_entity_plane(source_entity, ParametricRef::whole(source_ref.entity))
    else {
        return false;
    };
    let Some(target_entity) = document.get_entity(target_curve_ref.entity) else {
        return false;
    };
    let Some(target_plane) = smooth_entity_plane(target_entity, target_curve_ref) else {
        return false;
    };
    let points = [source_plane.origin, target_plane.origin];
    let tolerance = ocs_geom::space::coplanarity_tolerance(&points);
    if let EntityType::Line(line) = target_entity {
        return source_plane.contains([line.start.x, line.start.y, line.start.z], tolerance)
            && source_plane.contains([line.end.x, line.end.y, line.end.z], tolerance);
    }
    let (Some(source_normal), Some(target_normal)) = (source_plane.normal(), target_plane.normal())
    else {
        return false;
    };
    ocs_geom::space::Vec3::from(source_normal)
        .cross(ocs_geom::space::Vec3::from(target_normal))
        .length()
        <= 1.0e-9
        && source_plane.contains(target_plane.origin, tolerance)
        && target_plane.contains(source_plane.origin, tolerance)
}

pub(super) fn apply_smooth_constraints(
    document: &document::Document,
    constraints: &[&ParametricConstraint],
    results: &mut Vec<(Handle, EntityType)>,
) {
    for constraint in constraints
        .iter()
        .filter(|constraint| constraint.enabled && constraint.kind == ConstraintKind::Smooth)
    {
        let Some((source_ref, target_ref, target_curve_ref)) = smooth_refs(&constraint.refs) else {
            continue;
        };
        let source = results
            .iter()
            .find(|(handle, _)| *handle == source_ref.entity)
            .map(|(_, entity)| entity.clone())
            .or_else(|| document.get_entity(source_ref.entity).cloned());
        let target = results
            .iter()
            .find(|(handle, _)| *handle == target_ref.entity)
            .map(|(_, entity)| entity.clone())
            .or_else(|| document.get_entity(target_ref.entity).cloned());
        let (Some(EntityType::Spline(mut spline)), Some(target)) = (source, target) else {
            continue;
        };
        let endpoint = match source_ref.marker {
            Some(0) => ocs_geom::space::SplineEnd::Start,
            Some(1) => ocs_geom::space::SplineEnd::End,
            _ => continue,
        };
        let Some(target_jet) = smooth_target_jet(&target, target_ref, target_curve_ref) else {
            continue;
        };
        let Some(curve) = crate::entities::spline::nurbs3(&spline) else {
            continue;
        };
        let Some(smoothed) = ocs_geom::space::smooth_nurbs_endpoint(&curve, endpoint, target_jet)
        else {
            continue;
        };
        crate::entities::spline::replace_with_nurbs(&mut spline, &smoothed);
        let updated = EntityType::Spline(spline);
        if let Some((_, entity)) = results
            .iter_mut()
            .find(|(handle, _)| *handle == source_ref.entity)
        {
            *entity = updated;
        } else {
            results.push((source_ref.entity, updated));
        }
    }
}
