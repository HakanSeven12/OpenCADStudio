// The plane FILLET and CHAMFER work in when an object lies on a side plane.
//
// Both commands solve a corner in plan: they read every object as its XY
// shape. An arc, a circle or a polyline drawn on a wall has another shape in
// plan, or none. The picked objects are then laid flat from the plane the
// curved one lies in, the corner is made there by the same plan code, and the
// result is put back. Two lines need no such plane: they carry none, and are
// handled in the one they share.

use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

use super::trim::ProjectionFrame;
use crate::entities::curve::{entity_curve, entity_with_lwpolyline_world_xy};
use crate::entities::ucs_xform::UcsXform;
use crate::scene::view::transform::ocs_axes;

/// The plane of a curve that is not level, or `None`: the plan code reads
/// lines and level curves as they are.
pub(super) fn side_plane(entity: &EntityType) -> Option<ProjectionFrame> {
    if !matches!(
        entity,
        EntityType::Arc(_)
            | EntityType::Circle(_)
            | EntityType::Ellipse(_)
            | EntityType::Spline(_)
            | EntityType::LwPolyline(_)
    ) {
        return None;
    }
    let plane = entity_curve(entity)?.plane;
    let normal = DVec3::from_array(plane.normal()?).normalize_or_zero();
    if normal == DVec3::ZERO || normal.x.hypot(normal.y) <= 1e-9 {
        return None;
    }
    let vector = |v: DVec3| Vector3::new(v.x, v.y, v.z);
    let (x, y) = ocs_axes((normal.x, normal.y, normal.z));
    let mut ucs = document::tables::Ucs::new("*CORNER*");
    ucs.x_axis = Vector3::new(x.0, x.1, x.2);
    ucs.y_axis = Vector3::new(y.0, y.1, y.2);
    // The world origin dropped onto the plane, so that the plane is level
    // zero in the frame.
    ucs.origin = vector(normal * DVec3::from_array(plane.origin).dot(normal));
    Some(ProjectionFrame::new(UcsXform::from_ucs(&ucs)))
}

/// The objects laid flat in `frame`; `None` when one of them leaves it.
pub(super) fn laid_flat(
    frame: &ProjectionFrame,
    entities: &[&EntityType],
) -> Option<Vec<EntityType>> {
    let flat: Vec<EntityType> = frame
        .entities_in(entities.iter().map(|entity| (*entity).clone()).collect())
        .iter()
        .map(entity_with_lwpolyline_world_xy)
        .collect();
    flat.iter().all(in_plan).then_some(flat)
}

/// Whether an object lies at level zero.
fn in_plan(entity: &EntityType) -> bool {
    let level = |points: &[Vector3]| {
        let size = points
            .iter()
            .fold(1.0_f64, |m, p| m.max(p.x.abs()).max(p.y.abs()));
        points.iter().all(|p| p.z.abs() <= size * 1e-9)
    };
    match entity {
        EntityType::Line(line) => level(&[line.start, line.end]),
        EntityType::Ray(ray) => level(&[ray.base_point]) && ray.direction.z.abs() <= 1e-9,
        EntityType::XLine(line) => level(&[line.base_point]) && line.direction.z.abs() <= 1e-9,
        other => entity_curve(other).is_some_and(|curve| {
            let plane = curve.plane;
            let [x, y, z] = plane.origin;
            level(&[Vector3::new(x, y, z)])
                && plane
                    .normal()
                    .is_some_and(|n| n[0].hypot(n[1]) <= 1e-9 * n[2].abs())
        }),
    }
}
