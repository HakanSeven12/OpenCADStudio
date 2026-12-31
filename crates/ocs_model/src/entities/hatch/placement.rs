//! Hatch loops must have the same shape when drawn through an INSERT,
//! checked out by REFEDIT, and mapped back to the definition.
use document::entities::hatch::{BoundaryEdge, EllipticArcEdge};
use document::entities::Hatch;
use document::types::{Matrix3, Transform, Vector2, Vector3};
use document::Entity;
use std::f64::consts::TAU;

use crate::entities::transform::split_bulged_boundaries;

/// The native transform is also responsible for the pattern origin, line
/// families, seeds, and the plane. Keep those, replacing only the conics
/// whose axes cannot be mapped independently.
pub fn place_hatch(hatch: &mut Hatch, map: &Transform) {
    let plane = Matrix3::arbitrary_axis(hatch.normal);
    let normal = map.apply_rotation(hatch.normal);
    if normal.length() <= 1e-12 {
        hatch.apply_transform(map);
        return;
    }
    let to_local = Matrix3::arbitrary_axis(normal.normalize()).transpose();
    let axis = |v| {
        let q = to_local * map.apply_rotation(plane * v);
        Vector2::new(q.x, q.y)
    };
    let x = axis(Vector3::UNIT_X);
    let y = axis(Vector3::UNIT_Y);
    let size = x.length().max(y.length());
    let stretched =
        (x.length() - y.length()).abs() > 1e-10 * size || x.dot(&y).abs() > 1e-10 * size * size;
    if !stretched && x.x * y.y >= x.y * y.x {
        hatch.apply_transform(map);
        return;
    }
    if stretched {
        split_bulged_boundaries(hatch, map);
    }
    let mut mapped = Vec::new();
    for (i, path) in hatch.paths.iter().enumerate() {
        for (j, edge) in path.edges.iter().enumerate() {
            let (major, ratio, start, end, ccw) = match edge {
                BoundaryEdge::EllipticArc(e) => (
                    e.major_axis_endpoint,
                    e.minor_axis_ratio,
                    e.start_angle,
                    e.end_angle,
                    e.counter_clockwise,
                ),
                BoundaryEdge::CircularArc(e) if stretched => (
                    Vector2::new(e.radius, 0.),
                    1.,
                    e.start_angle,
                    e.end_angle,
                    e.counter_clockwise,
                ),
                _ => continue,
            };
            // Stored parameters increase even for a clockwise edge. Put
            // that sign in the second column before applying the map.
            let a = x * major.x + y * major.y;
            let b = (y * major.x - x * major.y) * if ccw { ratio } else { -ratio };
            if let Some(arc) = principal_axes(a, b, start, end) {
                mapped.push((i, j, arc));
            }
        }
    }
    hatch.apply_transform(map);
    for (i, j, mut arc) in mapped {
        let edge = &mut hatch.paths[i].edges[j];
        arc.center = match edge {
            BoundaryEdge::EllipticArc(e) => e.center,
            BoundaryEdge::CircularArc(e) => e.center,
            _ => continue,
        };
        *edge = BoundaryEdge::EllipticArc(arc);
    }
}

/// Rotate the parameter frame of A cos(t) + B sin(t) until the two
/// columns are perpendicular. The larger one is the DWG major axis.
fn principal_axes(a: Vector2, b: Vector2, start: f64, end: f64) -> Option<EllipticArcEdge> {
    let area = a.x * b.y - a.y * b.x;
    let aa = a.dot(&a);
    let bb = b.dot(&b);
    let twice_ab = 2. * a.dot(&b);
    if !area.is_finite() || area == 0. {
        return None;
    }
    // A circle has no preferred direction. Do not let roundoff choose
    // a different axis when reversing a stretch.
    let phase = if (aa - bb).hypot(twice_ab) <= 1e-13 * (aa + bb) {
        0.
    } else {
        0.5 * twice_ab.atan2(aa - bb)
    };
    let (sin, cos) = phase.sin_cos();
    let major = a * cos + b * sin;
    let start_angle = (start - phase).rem_euclid(TAU);
    let sweep = end - start;
    Some(EllipticArcEdge {
        center: Vector2::new(0., 0.),
        major_axis_endpoint: major,
        minor_axis_ratio: (area.abs() / major.dot(&major)).min(1.),
        start_angle,
        end_angle: start_angle + if sweep < 0. { sweep + TAU } else { sweep },
        counter_clockwise: area > 0.,
    })
}
