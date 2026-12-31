//! Solved parameters back into the entities they came from.

use super::*;
use document::entities;

/// `entity` with the values the solver gave its geometry, or None where it
/// stays as it is.
pub(super) fn solved_entity(
    entity: &EntityType,
    geom: &EntityGeom,
    store: &ParamStore,
) -> Option<EntityType> {
    match (entity, geom) {
        (EntityType::Point(point), EntityGeom::Point(geometry)) => {
            solved_point(point, geometry, store)
        }
        (EntityType::Insert(insert), EntityGeom::Point(geometry)) => {
            solved_insert(insert, geometry, store)
        }
        (EntityType::Text(text), EntityGeom::TextLine(geometry)) => {
            solved_text(text, geometry, store)
        }
        (EntityType::MText(text), EntityGeom::TextLine(geometry)) => {
            solved_mtext(text, geometry, store)
        }
        (EntityType::AttributeDefinition(attribute), EntityGeom::Point(geometry)) => {
            solved_attribute_definition(attribute, geometry, store)
        }
        (EntityType::AttributeEntity(attribute), EntityGeom::Point(geometry)) => {
            solved_attribute(attribute, geometry, store)
        }
        (EntityType::Table(table), EntityGeom::Point(geometry)) => {
            solved_table(table, geometry, store)
        }
        (EntityType::Line(l), EntityGeom::Line(g)) => solved_line(l, g, store),
        (EntityType::Ray(ray), EntityGeom::Ray(g)) => solved_ray(ray, g, store),
        (EntityType::XLine(line), EntityGeom::XLine(g)) => solved_xline(line, g, store),
        (EntityType::LwPolyline(polyline), EntityGeom::Polyline { points, .. }) => {
            solved_lwpolyline(polyline, points, store)
        }
        (EntityType::Polyline2D(polyline), EntityGeom::Polyline { points, .. }) => {
            solved_polyline(polyline, points, store)
        }
        (EntityType::Circle(c), EntityGeom::Circle(g)) => solved_circle(c, g, store),
        (EntityType::Arc(a), EntityGeom::Arc(g)) => solved_arc(a, g, store),
        (EntityType::Ellipse(el), EntityGeom::Ellipse(g)) => solved_ellipse(el, g, store),
        (EntityType::Spline(spline), EntityGeom::Spline { curve, control_z }) => {
            solved_spline(spline, curve, control_z, store)
        }
        _ => None,
    }
}

fn solved_point(
    point: &entities::Point,
    geometry: &GPoint,
    store: &ParamStore,
) -> Option<EntityType> {
    let x = store.get(geometry.x);
    let y = store.get(geometry.y);
    if (x - point.location.x).abs() > MOVE_EPS
        || (y - point.location.y).abs() > MOVE_EPS
    {
        let mut updated = point.clone();
        updated.location.x = x;
        updated.location.y = y;
        return Some(EntityType::Point(updated));
    }
    None
}

fn solved_insert(
    insert: &entities::Insert,
    geometry: &GPoint,
    store: &ParamStore,
) -> Option<EntityType> {
    let mut updated = insert.clone();
    let next = Vector3::new(
        store.get(geometry.x),
        store.get(geometry.y),
        insert.insert_point.z,
    );
    if (next - insert.insert_point).length() > MOVE_EPS {
        updated.insert_point = next;
        return Some(EntityType::Insert(Box::new(updated)));
    }
    None
}

fn solved_text(
    text: &entities::Text,
    geometry: &GLine,
    store: &ParamStore,
) -> Option<EntityType> {
    let mut updated = text.clone();
    let next = Vector3::new(
        store.get(geometry.p1.x),
        store.get(geometry.p1.y),
        text.insertion_point.z,
    );
    let end = Vector3::new(
        store.get(geometry.p2.x),
        store.get(geometry.p2.y),
        text.insertion_point.z,
    );
    let delta = next - text.insertion_point;
    let direction = end - next;
    let rotation = direction.y.atan2(direction.x);
    let aligned = matches!(
        text.horizontal_alignment,
        entities::TextHorizontalAlignment::Aligned
            | entities::TextHorizontalAlignment::Fit
    );
    let current_rotation = if aligned {
        text.alignment_point
            .filter(|point| (*point - text.insertion_point).length_squared() > 1.0e-18)
            .map(|point| {
                (point.y - text.insertion_point.y)
                    .atan2(point.x - text.insertion_point.x)
            })
            .unwrap_or(text.rotation)
    } else {
        text.rotation
    };
    if delta.length() > MOVE_EPS || (rotation - current_rotation).abs() > MOVE_EPS {
        updated.insertion_point = next;
        if aligned {
            updated.alignment_point = Some(end);
        } else {
            if let Some(alignment) = &mut updated.alignment_point {
                *alignment = *alignment + delta;
            }
            updated.rotation = rotation;
        }
        return Some(EntityType::Text(Box::new(updated)));
    }
    None
}

fn solved_mtext(
    text: &entities::MText,
    geometry: &GLine,
    store: &ParamStore,
) -> Option<EntityType> {
    let mut updated = text.clone();
    let next = Vector3::new(
        store.get(geometry.p1.x),
        store.get(geometry.p1.y),
        text.insertion_point.z,
    );
    let dx = store.get(geometry.p2.x) - next.x;
    let dy = store.get(geometry.p2.y) - next.y;
    let rotation = dy.atan2(dx);
    if (next - text.insertion_point).length() > MOVE_EPS
        || (rotation - text.rotation).abs() > MOVE_EPS
    {
        updated.insertion_point = next;
        updated.rotation = rotation;
        updated.dwg_x_direction =
            Some(Vector3::new(rotation.cos(), rotation.sin(), 0.0));
        return Some(EntityType::MText(Box::new(updated)));
    }
    None
}

fn solved_attribute_definition(
    attribute: &entities::AttributeDefinition,
    geometry: &GPoint,
    store: &ParamStore,
) -> Option<EntityType> {
    let mut updated = attribute.clone();
    let next = Vector3::new(
        store.get(geometry.x),
        store.get(geometry.y),
        attribute.insertion_point.z,
    );
    let delta = next - attribute.insertion_point;
    if delta.length() > MOVE_EPS {
        updated.insertion_point = next;
        updated.alignment_point = updated.alignment_point + delta;
        return Some(EntityType::AttributeDefinition(Box::new(updated)));
    }
    None
}

fn solved_attribute(
    attribute: &entities::AttributeEntity,
    geometry: &GPoint,
    store: &ParamStore,
) -> Option<EntityType> {
    let mut updated = attribute.clone();
    let next = Vector3::new(
        store.get(geometry.x),
        store.get(geometry.y),
        attribute.insertion_point.z,
    );
    let delta = next - attribute.insertion_point;
    if delta.length() > MOVE_EPS {
        updated.insertion_point = next;
        updated.alignment_point = updated.alignment_point + delta;
        return Some(EntityType::AttributeEntity(Box::new(updated)));
    }
    None
}

fn solved_table(
    table: &entities::Table,
    geometry: &GPoint,
    store: &ParamStore,
) -> Option<EntityType> {
    let mut updated = table.clone();
    let next = Vector3::new(
        store.get(geometry.x),
        store.get(geometry.y),
        table.insertion_point.z,
    );
    if (next - table.insertion_point).length() > MOVE_EPS {
        updated.insertion_point = next;
        return Some(EntityType::Table(Box::new(updated)));
    }
    None
}

fn solved_line(l: &entities::Line, g: &GLine, store: &ParamStore) -> Option<EntityType> {
    let (x1, y1, x2, y2) = (
        store.get(g.p1.x),
        store.get(g.p1.y),
        store.get(g.p2.x),
        store.get(g.p2.y),
    );
    if (x1 - l.start.x).abs() > MOVE_EPS
        || (y1 - l.start.y).abs() > MOVE_EPS
        || (x2 - l.end.x).abs() > MOVE_EPS
        || (y2 - l.end.y).abs() > MOVE_EPS
    {
        let mut updated = l.clone();
        updated.start.x = x1;
        updated.start.y = y1;
        updated.end.x = x2;
        updated.end.y = y2;
        return Some(EntityType::Line(updated));
    }
    None
}

fn solved_ray(ray: &entities::Ray, g: &GLine, store: &ParamStore) -> Option<EntityType> {
    let (x1, y1, x2, y2) = (
        store.get(g.p1.x),
        store.get(g.p1.y),
        store.get(g.p2.x),
        store.get(g.p2.y),
    );
    let length = (x2 - x1).hypot(y2 - y1);
    let direction = if length > MOVE_EPS {
        Vector3::new((x2 - x1) / length, (y2 - y1) / length, 0.0)
    } else {
        ray.direction
    };
    if (x1 - ray.base_point.x).abs() > MOVE_EPS
        || (y1 - ray.base_point.y).abs() > MOVE_EPS
        || (direction - ray.direction).length() > MOVE_EPS
    {
        let mut updated = ray.clone();
        updated.base_point.x = x1;
        updated.base_point.y = y1;
        updated.direction = direction;
        return Some(EntityType::Ray(updated));
    }
    None
}

fn solved_xline(
    line: &entities::XLine,
    g: &GLine,
    store: &ParamStore,
) -> Option<EntityType> {
    let (x1, y1, x2, y2) = (
        store.get(g.p1.x),
        store.get(g.p1.y),
        store.get(g.p2.x),
        store.get(g.p2.y),
    );
    let length = (x2 - x1).hypot(y2 - y1);
    let direction = if length > MOVE_EPS {
        Vector3::new((x2 - x1) / length, (y2 - y1) / length, 0.0)
    } else {
        line.direction
    };
    if (x1 - line.base_point.x).abs() > MOVE_EPS
        || (y1 - line.base_point.y).abs() > MOVE_EPS
        || (direction - line.direction).length() > MOVE_EPS
    {
        let mut updated = line.clone();
        updated.base_point.x = x1;
        updated.base_point.y = y1;
        updated.direction = direction;
        return Some(EntityType::XLine(updated));
    }
    None
}

fn solved_lwpolyline(
    polyline: &entities::LwPolyline,
    points: &[GPoint],
    store: &ParamStore,
) -> Option<EntityType> {
    let mut updated = polyline.clone();
    let mut changed = false;
    for (vertex, point) in updated.vertices.iter_mut().zip(points.iter()) {
        let x = store.get(point.x);
        let y = store.get(point.y);
        if (x - vertex.location.x).abs() > MOVE_EPS
            || (y - vertex.location.y).abs() > MOVE_EPS
        {
            vertex.location.x = x;
            vertex.location.y = y;
            changed = true;
        }
    }
    if changed {
        return Some(EntityType::LwPolyline(updated));
    }
    None
}

fn solved_polyline(
    polyline: &entities::Polyline2D,
    points: &[GPoint],
    store: &ParamStore,
) -> Option<EntityType> {
    let mut updated = polyline.clone();
    let mut changed = false;
    for (vertex, point) in updated.vertices.iter_mut().zip(points.iter()) {
        let x = store.get(point.x);
        let y = store.get(point.y);
        if (x - vertex.location.x).abs() > MOVE_EPS
            || (y - vertex.location.y).abs() > MOVE_EPS
        {
            vertex.location.x = x;
            vertex.location.y = y;
            changed = true;
        }
    }
    if changed {
        return Some(EntityType::Polyline2D(Box::new(updated)));
    }
    None
}

fn solved_circle(
    c: &entities::Circle,
    g: &GCircle,
    store: &ParamStore,
) -> Option<EntityType> {
    let (cx, cy, r) = (
        store.get(g.center.x),
        store.get(g.center.y),
        store.get(g.rad),
    );
    if (cx - c.center.x).abs() > MOVE_EPS
        || (cy - c.center.y).abs() > MOVE_EPS
        || (r - c.radius).abs() > MOVE_EPS
    {
        let mut updated = c.clone();
        updated.center.x = cx;
        updated.center.y = cy;
        updated.radius = r;
        return Some(EntityType::Circle(updated));
    }
    None
}

fn solved_arc(a: &entities::Arc, g: &GArc, store: &ParamStore) -> Option<EntityType> {
    // Center/radius/angles only — `start`/`end` are derived
    // (document's `Arc` has no separate stored fields for them;
    // `start_point()`/`end_point()` compute them from these
    // same four), so nothing further needs writing back for
    // them specifically.
    let (cx, cy, r) = (
        store.get(g.circle.center.x),
        store.get(g.circle.center.y),
        store.get(g.circle.rad),
    );
    let (new_start_angle, new_end_angle) =
        (store.get(g.start_angle), store.get(g.end_angle));
    if (cx - a.center.x).abs() > MOVE_EPS
        || (cy - a.center.y).abs() > MOVE_EPS
        || (r - a.radius).abs() > MOVE_EPS
        || (new_start_angle - a.start_angle).abs() > MOVE_EPS
        || (new_end_angle - a.end_angle).abs() > MOVE_EPS
    {
        let mut updated = a.clone();
        updated.center.x = cx;
        updated.center.y = cy;
        updated.radius = r;
        updated.start_angle = new_start_angle;
        updated.end_angle = new_end_angle;
        return Some(EntityType::Arc(updated));
    }
    None
}

fn solved_ellipse(
    el: &entities::Ellipse,
    g: &GEllipse,
    store: &ParamStore,
) -> Option<EntityType> {
    // Converting back to document's center + major-axis-vector +
    // minor/major-ratio parametrization — the inverse of
    // `register_entity`'s `Ellipse` arm. `rad_maj_at` (already
    // provided by `ocs_constraints::geo::Ellipse`) does the a²=b²+c²
    // algebra; only the major-axis *direction* needs deriving
    // here, from the (possibly moved) focus relative to center.
    let (cx, cy) = (store.get(g.center.x), store.get(g.center.y));
    let (fx, fy) = (store.get(g.focus1.x), store.get(g.focus1.y));
    let minor_radius = store.get(g.radmin);
    let (major_radius, _) = g.rad_maj_at(store, None);
    let focus_dist = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
    // Direction is ill-defined once the ellipse is (near)
    // circular — keep whatever direction it already had rather
    // than snapping to an arbitrary axis.
    let unit_major = if focus_dist > 1e-9 {
        document::types::Vector3::new(fx - cx, fy - cy, 0.0).normalize()
    } else {
        el.major_axis.normalize()
    };
    let new_major_axis = unit_major * major_radius;
    let new_ratio = if major_radius > 1e-9 {
        minor_radius / major_radius
    } else {
        0.0
    };
    if (cx - el.center.x).abs() > MOVE_EPS
        || (cy - el.center.y).abs() > MOVE_EPS
        || (new_major_axis.x - el.major_axis.x).abs() > MOVE_EPS
        || (new_major_axis.y - el.major_axis.y).abs() > MOVE_EPS
        || (new_ratio - el.minor_axis_ratio).abs() > MOVE_EPS
    {
        let mut updated = el.clone();
        updated.center.x = cx;
        updated.center.y = cy;
        updated.major_axis = new_major_axis;
        updated.minor_axis_ratio = new_ratio;
        return Some(EntityType::Ellipse(Box::new(updated)));
    }
    None
}

fn solved_spline(
    spline: &entities::Spline,
    curve: &GBSpline,
    control_z: &[f64],
    store: &ParamStore,
) -> Option<EntityType> {
    let mut changed = crate::entities::spline::uses_fit_method(spline)
        || spline.control_points.len() != curve.poles.len();
    let control_points: Vec<_> = curve
        .poles
        .iter()
        .zip(control_z.iter())
        .enumerate()
        .map(|(index, (point, z))| {
            let next = Vector3::new(store.get(point.x), store.get(point.y), *z);
            changed |= spline
                .control_points
                .get(index)
                .is_none_or(|old| (next - *old).length() > MOVE_EPS);
            next
        })
        .collect();
    if changed {
        let mut updated = spline.clone();
        if crate::entities::spline::uses_fit_method(spline) {
            updated.cv_frame_visible = true;
        }
        updated.degree = curve.degree as i32;
        updated.knots = curve.knots.clone();
        updated.control_points = control_points;
        updated.weights = curve.weights.iter().map(|id| store.get(*id)).collect();
        if !updated.fit_points.is_empty() {
            if let (Some(first), Some(point)) = (
                updated.fit_points.first_mut(),
                updated.control_points.first(),
            ) {
                *first = *point;
            }
            if let (Some(last), Some(point)) =
                (updated.fit_points.last_mut(), updated.control_points.last())
            {
                *last = *point;
            }
        }
        updated.begin_tangent = Vector3::ZERO;
        updated.end_tangent = Vector3::ZERO;
        updated.flags.rational = updated
            .weights
            .windows(2)
            .any(|pair| (pair[0] - pair[1]).abs() > 1.0e-12);
        updated.flags.closed = curve.periodic;
        updated.flags.periodic = curve.periodic;
        return Some(EntityType::Spline(Box::new(updated)));
    }
    None
}
