//! Exact geometry of wires: the curves they are drawn from, and how those meet.

use super::*;

/// Reconstruct the absolute f64 position of wire vertex `i` from its
/// double-single high/low pair. At UTM-scale coordinates the `points` (high)
/// f32 alone is ~0.5 m off; adding the low residual restores f64 precision so
/// computed snaps (nearest/perp/intersection/extension) land on the geometry.
#[inline]
pub(super) fn wp_f64(wire: &WireModel, i: usize) -> glam::DVec3 {
    let h = wire.points[i];
    let l = wire.points_low.get(i).unwrap_or([0.0; 3]);
    glam::DVec3::new(
        h[0] as f64 + l[0] as f64,
        h[1] as f64 + l[1] as f64,
        h[2] as f64 + l[2] as f64,
    )
}

/// Closest point on segment [p0, p1] to `query`.
pub(super) fn nearest_on_segment(query: glam::DVec3, p0: glam::DVec3, p1: glam::DVec3) -> glam::DVec3 {
    let d = p1 - p0;
    let len2 = d.x * d.x + d.y * d.y;
    if len2 < 1e-12 {
        return p0;
    }
    let t = ((query.x - p0.x) * d.x + (query.y - p0.y) * d.y) / len2;
    let t = t.clamp(0.0, 1.0);
    glam::DVec3::new(p0.x + t * d.x, p0.y + t * d.y, p0.z + t * d.z)
}

/// Foot of perpendicular from `query` to the line through [p0, p1] (XY plane, unclamped).
/// Returns `None` if the segment is degenerate.
pub(super) fn perp_foot(query: glam::DVec3, p0: glam::DVec3, p1: glam::DVec3) -> Option<glam::DVec3> {
    let d = p1 - p0;
    let len2 = d.x * d.x + d.y * d.y;
    if len2 < 1e-12 {
        return None;
    }
    let t = ((query.x - p0.x) * d.x + (query.y - p0.y) * d.y) / len2;
    // Reject if the foot is far outside the segment (more than 2× segment length).
    if t < -1.0 || t > 2.0 {
        return None;
    }
    Some(glam::DVec3::new(
        p0.x + t * d.x,
        p0.y + t * d.y,
        p0.z + t * d.z,
    ))
}

/// True 3D intersection of a forward ray and a finite segment.
pub(super) fn ray_segment_intersect_3d(
    ray_origin: glam::DVec3,
    ray_through: glam::DVec3,
    b0: glam::DVec3,
    b1: glam::DVec3,
) -> Option<glam::DVec3> {
    let d1x = ray_through.x - ray_origin.x;
    let d1y = ray_through.y - ray_origin.y;
    let d2x = b1.x - b0.x;
    let d2y = b1.y - b0.y;

    let cross = d1x * d2y - d1y * d2x;
    if cross.abs() < 1e-9 {
        return None;
    }

    let ex = b0.x - ray_origin.x;
    let ey = b0.y - ray_origin.y;

    let t = (ex * d2y - ey * d2x) / cross;
    let s = on_segment_param((ex * d1y - ey * d1x) / cross)?;

    if t < -SEGMENT_PARAM_EPS {
        return None;
    }
    let t = t.max(0.0);

    let za = ray_origin.z + t * (ray_through.z - ray_origin.z);
    let zb = b0.z + s * (b1.z - b0.z);
    let tol = 1e-6_f64.max(1e-9 * za.abs().max(zb.abs()));

    if (za - zb).abs() > tol {
        return None;
    }

    Some(glam::DVec3::new(
        ray_origin.x + t * d1x,
        ray_origin.y + t * d1y,
        0.5 * (za + zb),
    ))
}

// Coordinates for adapting wire geometry to the kernel intersection solver.
pub(super) struct WirePlane {
    pub(super) origin: DVec3,
    pub(super) axis_x: DVec3,
    pub(super) axis_y: DVec3,
    pub(super) normal: DVec3,
}

impl WirePlane {
    pub(super) fn to_2d(&self, p: DVec3) -> [f64; 2] {
        let rel = p - self.origin;
        [rel.dot(self.axis_x), rel.dot(self.axis_y)]
    }

    /// Projects a *direction*, not a location — for re-expressing another
    /// coplanar curve's own axis vector in this plane's 2D basis.
    fn dir_to_2d(&self, d: DVec3) -> [f64; 2] {
        [d.dot(self.axis_x), d.dot(self.axis_y)]
    }

    pub(super) fn to_3d(&self, p: [f64; 2]) -> DVec3 {
        self.origin + self.axis_x * p[0] + self.axis_y * p[1]
    }

    pub(super) fn contains(&self, p: DVec3, tol: f64) -> bool {
        (p - self.origin).dot(self.normal).abs() <= tol
    }
}

pub(super) fn wire_plane(wire: &WireModel) -> Option<WirePlane> {
    for geom in &wire.tangent_geoms {
        let plane_axes = match geom {
            TangentGeom::Circle { center, .. } => Some((
                DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64),
                DVec3::X,
                DVec3::Y,
            )),
            TangentGeom::PlanarCircle {
                center,
                axis_x,
                axis_y,
                ..
            }
            | TangentGeom::Arc {
                center,
                axis_x,
                axis_y,
                ..
            } => Some((
                DVec3::new(center[0], center[1], center[2]),
                DVec3::new(axis_x[0], axis_x[1], axis_x[2]),
                DVec3::new(axis_y[0], axis_y[1], axis_y[2]),
            )),
            TangentGeom::PlanarEllipse {
                center,
                major_axis,
                normal,
                ..
            } => {
                let origin = DVec3::new(center[0], center[1], center[2]);
                let n = DVec3::new(normal[0], normal[1], normal[2]).normalize();
                let major = DVec3::new(major_axis[0], major_axis[1], major_axis[2]);
                if major.length() <= 1e-12 {
                    None
                } else {
                    Some((origin, major.normalize(), n.cross(major.normalize())))
                }
            }
            TangentGeom::Line { .. } => None,
        };
        if let Some((origin, axis_x, axis_y)) = plane_axes {
            return Some(WirePlane {
                origin,
                axis_x,
                axis_y,
                normal: axis_x.cross(axis_y).normalize(),
            });
        }
    }
    None
}

/// Resolve a `TangentGeom::Line`'s f32 endpoints to the wire's f64
/// `key_vertices`. The two lists are not index-aligned in general — a split
/// polyline keeps every vertex but only its straight geoms, a center mark
/// stores two vertices per segment, a block entry appends per entity — so the
/// vertices are found by value. `cursor` carries the slot of the previous
/// match: the geoms come in vertex order, so the next pair sits at or just
/// after it and the scan is amortised linear over the wire rather than
/// quadratic (a dense contour polyline is checked against every curved wire
/// in the aperture on each cursor move).
pub(super) fn tangent_line_endpoints(
    wire: &WireModel,
    p1: [f32; 3],
    p2: [f32; 3],
    cursor: &mut usize,
) -> (DVec3, DVec3) {
    if wire.points.len() == 2 && (wire.tangent_from_points || wire.tangent_geoms.len() == 1) {
        return (wp_f64(wire, 0), wp_f64(wire, 1));
    }

    let matches = |vertex: [f64; 3], point: [f32; 3]| {
        (vertex[0] as f32 - point[0]).abs() < 1e-3
            && (vertex[1] as f32 - point[1]).abs() < 1e-3
            && (vertex[2] as f32 - point[2]).abs() < 1e-3
    };
    let count = wire.key_vertices.len();
    if count >= 2 {
        for step in 0..count {
            let start = (*cursor + step) % count;
            let end = (start + 1) % count;
            if matches(wire.key_vertices[start], p1) && matches(wire.key_vertices[end], p2) {
                *cursor = end;
                return (
                    DVec3::from_array(wire.key_vertices[start]),
                    DVec3::from_array(wire.key_vertices[end]),
                );
            }
        }
    }

    (
        Vec3::from_array(p1).as_dvec3(),
        Vec3::from_array(p2).as_dvec3(),
    )
}

pub(super) fn curves_in_frame(wire: &WireModel, frame: &WirePlane, tol: f64) -> Option<Vec<Curve>> {
    use ocs_geom::geom2d::{
        Arc as KArc, Circle as KCircle, Line as KLine,
    };

    let mut curves = Vec::new();

    if wire.tangent_geoms.is_empty() {
        if wire.points.len() != 2 {
            return None;
        }
        let (p0, p1) = (wp_f64(wire, 0), wp_f64(wire, 1));
        if !frame.contains(p0, tol) || !frame.contains(p1, tol) {
            return None;
        }
        return Some(vec![Curve::Line(KLine {
            start: frame.to_2d(p0),
            end: frame.to_2d(p1),
        })]);
    }

    let angle_in_frame = |world_point: DVec3, centre: DVec3| {
        let (p2, c2) = (frame.to_2d(world_point), frame.to_2d(centre));
        (p2[1] - c2[1]).atan2(p2[0] - c2[0])
    };

    let mut vertex_cursor = 0usize;
    for geom in &wire.tangent_geoms {
        match geom {
            TangentGeom::Line { p1, p2 } => {
                let (p1, p2) = tangent_line_endpoints(wire, *p1, *p2, &mut vertex_cursor);
                if !frame.contains(p1, tol) || !frame.contains(p2, tol) {
                    return None;
                }
                curves.push(Curve::Line(KLine {
                    start: frame.to_2d(p1),
                    end: frame.to_2d(p2),
                }));
            }
            TangentGeom::Circle { center, radius } => {
                let c = DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64);
                if DVec3::Z.cross(frame.normal).length() > tol || !frame.contains(c, tol) {
                    return None;
                }
                curves.push(Curve::Circle(KCircle {
                    centre: frame.to_2d(c),
                    radius: *radius as f64,
                }));
            }
            TangentGeom::PlanarCircle {
                center,
                axis_x,
                axis_y,
                radius,
            } => {
                let c = DVec3::new(center[0], center[1], center[2]);
                let n = DVec3::new(axis_x[0], axis_x[1], axis_x[2])
                    .cross(DVec3::new(axis_y[0], axis_y[1], axis_y[2]))
                    .normalize();
                if n.cross(frame.normal).length() > tol || !frame.contains(c, tol) {
                    return None;
                }
                curves.push(Curve::Circle(KCircle {
                    centre: frame.to_2d(c),
                    radius: *radius,
                }));
            }
            TangentGeom::Arc {
                center,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => {
                let c = DVec3::new(center[0], center[1], center[2]);
                let (ax, ay) = (
                    DVec3::new(axis_x[0], axis_x[1], axis_x[2]),
                    DVec3::new(axis_y[0], axis_y[1], axis_y[2]),
                );
                let n = ax.cross(ay).normalize();
                if n.cross(frame.normal).length() > tol || !frame.contains(c, tol) {
                    return None;
                }
                let arc = KArc {
                    centre: frame.to_2d(c),
                    radius: *radius,
                    start_angle: *start_angle,
                    end_angle: *end_angle,
                };
                let sweep = arc.sweep();
                if (sweep - std::f64::consts::TAU).abs() <= 1e-12 {
                    curves.push(Curve::Circle(KCircle {
                        centre: arc.centre,
                        radius: *radius,
                    }));
                } else {
                    let boundary = if n.dot(frame.normal) < 0.0 {
                        *end_angle
                    } else {
                        *start_angle
                    };
                    let start_angle = angle_in_frame(
                        c + *radius * (boundary.cos() * ax + boundary.sin() * ay),
                        c,
                    );
                    curves.push(Curve::Arc(KArc {
                        start_angle,
                        end_angle: start_angle + sweep,
                        ..arc
                    }));
                }
            }
            TangentGeom::PlanarEllipse { .. } => {
                curves.push(ellipse_in_frame(geom, frame, tol)?);
            }
        }
    }

    Some(curves)
}

/// The ellipse or elliptical arc of `geom` in the frame's plane, or `None` when
/// it does not lie in it.
fn ellipse_in_frame(geom: &TangentGeom, frame: &WirePlane, tol: f64) -> Option<Curve> {
    use ocs_geom::geom2d::{Ellipse as KEllipse, EllipseArc as KEllipseArc};

    let TangentGeom::PlanarEllipse {
        center,
        major_axis,
        normal,
        minor_axis_ratio,
        start_param,
        end_param,
    } = geom
    else {
        return None;
    };
    let c = DVec3::new(center[0], center[1], center[2]);
    let ell_normal = DVec3::new(normal[0], normal[1], normal[2]).normalize();
    if ell_normal.cross(frame.normal).length() > tol || !frame.contains(c, tol) {
        return None;
    }
    let major = DVec3::new(major_axis[0], major_axis[1], major_axis[2]);
    let major_radius = major.length();
    if major_radius <= 1e-12 {
        return None;
    }
    let minor_radius = major_radius * *minor_axis_ratio;
    let dir2d = frame.dir_to_2d(major / major_radius);
    let len = (dir2d[0] * dir2d[0] + dir2d[1] * dir2d[1]).sqrt();
    if len <= 1e-12 {
        return None;
    }
    let major_axis_2d = [dir2d[0] / len, dir2d[1] / len];
    let (start_parameter, end_parameter) = if ell_normal.dot(frame.normal) < 0.0 {
        (-*end_param, -*start_param)
    } else {
        (*start_param, *end_param)
    };
    Some(Curve::Ellipse(KEllipseArc {
        ellipse: KEllipse {
            centre: frame.to_2d(c),
            major_radius,
            minor_radius,
            major_axis: major_axis_2d,
        },
        start_parameter,
        end_parameter,
    }))
}

/// Perpendicular feet from `from` onto a wire's exact curves, or `None` when
/// the wire has no curved geometry and its segments are already exact.
/// The point on a curved wire's exact geometry nearest `to`, or `None` when
/// the wire has no curved geometry and its segments are already exact.
pub(super) fn exact_nearest(wire: &WireModel, to: DVec3) -> Option<DVec3> {
    if wire.tangent_geoms.is_empty() {
        return None;
    }
    let frame = wire_plane(wire)?;
    let curves = curves_in_frame(wire, &frame, 1e-7)?;
    let to2 = frame.to_2d(to);
    let best = curves
        .iter()
        .map(|curve| ocs_geom::geom2d::nearest_to(curve, to2).point)
        .min_by(|a, b| {
            let da = (a[0] - to2[0]).powi(2) + (a[1] - to2[1]).powi(2);
            let db = (b[0] - to2[0]).powi(2) + (b[1] - to2[1]).powi(2);
            da.total_cmp(&db)
        })?;
    Some(frame.to_3d(best))
}

/// Exact curve description plus the point under the cursor, for a deferred
/// TAN/PER pick. `at` is only a hint for choosing among solver solutions.
pub(super) fn deferred_curve_at(
    tg: &TangentGeom,
    wire: &WireModel,
    view: &SnapView,
    vertex_cursor: &mut usize,
    curved_hint: &mut Option<DVec3>,
) -> Option<(DeferredCurve, DVec3)> {
    let curve = match *tg {
        TangentGeom::Line { p1, p2 } => {
            let (a, b) = tangent_line_endpoints(wire, p1, p2, vertex_cursor);
            DeferredCurve::Line { p1: a, p2: b }
        }
        TangentGeom::Circle { center, radius } => DeferredCurve::Circle {
            center: DVec3::from_array(center.map(f64::from)),
            axis_x: DVec3::X,
            axis_y: DVec3::Y,
            radius: radius as f64,
        },
        TangentGeom::PlanarCircle {
            center,
            axis_x,
            axis_y,
            radius,
        } => DeferredCurve::Circle {
            center: DVec3::from_array(center),
            axis_x: DVec3::from_array(axis_x),
            axis_y: DVec3::from_array(axis_y),
            radius,
        },
        TangentGeom::Arc {
            center,
            axis_x,
            axis_y,
            radius,
            start_angle,
            end_angle,
        } => DeferredCurve::Arc {
            center: DVec3::from_array(center),
            axis_x: DVec3::from_array(axis_x),
            axis_y: DVec3::from_array(axis_y),
            radius,
            start: start_angle,
            end: end_angle,
        },
        TangentGeom::PlanarEllipse {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
            start_param,
            end_param,
        } => DeferredCurve::Ellipse {
            center: DVec3::from_array(center),
            major_axis: DVec3::from_array(major_axis),
            normal: DVec3::from_array(normal),
            minor_axis_ratio,
            start: start_param,
            end: end_param,
        },
    };
    let at = if let DeferredCurve::Line { p1, p2 } = curve {
        nearest_on_segment(view.cursor_world, p1, p2)
    } else {
        *curved_hint.get_or_insert_with(|| {
            view.wire_point(wire).unwrap_or(view.cursor_world)
        })
    };
    at.is_finite().then_some((curve, at))
}

/// Where a forward ray from `origin` through `through` crosses a wire's
/// exact curves. `None` when the wire has no curve (its segments are exact),
/// or the ray leaves the wire's plane.
pub(super) fn exact_ray_intersections(wire: &WireModel, origin: DVec3, through: DVec3) -> Option<Vec<DVec3>> {
    const PLANE_TOL: f64 = 1e-7;
    let frame = wire_plane(wire)?;
    if !frame.contains(origin, PLANE_TOL) || !frame.contains(through, PLANE_TOL) {
        return None;
    }
    let curves = curves_in_frame(wire, &frame, PLANE_TOL)?;
    if curves.iter().all(|c| matches!(c, Curve::Line(_))) {
        return None;
    }
    let dir = (through - origin).normalize_or_zero();
    if dir == DVec3::ZERO {
        return None;
    }
    // A segment that runs well past every point of the wire stands in for
    // the ray (a preview wire's bounds are unbounded, so not those).
    let reach = (0..wire.points.len())
        .map(|i| wp_f64(wire, i))
        .filter(|p| p.is_finite())
        .map(|p| (p - origin).length())
        .fold(0.0, f64::max)
        * 2.0
        + 1.0;
    let ray = Curve::Line(ocs_geom::geom2d::Line {
        start: frame.to_2d(origin),
        end: frame.to_2d(origin + dir * reach),
    });
    let tolerance = ocs_geom::geom2d::Tolerance::new(1e-9_f64.max(PLANE_TOL));
    Some(
        curves
            .iter()
            .flat_map(|curve| ocs_geom::geom2d::intersect(&ray, curve, tolerance))
            .map(|crossing| frame.to_3d(crossing.point))
            .collect(),
    )
}

pub(super) fn exact_perpendicular_feet(wire: &WireModel, from: DVec3) -> Option<Vec<DVec3>> {
    let frame = wire_plane(wire)?;
    let curves = curves_in_frame(wire, &frame, 1e-7)?;
    let from = frame.to_2d(from);
    Some(
        curves
            .iter()
            .flat_map(|curve| ocs_geom::geom2d::perpendicular_from(curve, from))
            .map(|foot| frame.to_3d(foot.point))
            .collect(),
    )
}

// Bound the inverse of the orthographic XY map, including a rotated or
// non-square view. The extra pixels cover rounding at the aperture boundary.
pub(super) fn plan_intersection_radius(
    view: Mat4, eye: DVec3, bounds: Rectangle, cursor: DVec3, screen: Point, radius: f32,
) -> Option<f64> {
    if view.row(3) != glam::Vec4::W || view.z_axis.x != 0.0 || view.z_axis.y != 0.0 {
        return None;
    }
    let a = (view.x_axis.x * bounds.width) as f64 * 0.5;
    let b = (view.y_axis.x * bounds.width) as f64 * 0.5;
    let c = (view.x_axis.y * bounds.height) as f64 * 0.5;
    let d = (view.y_axis.y * bounds.height) as f64 * 0.5;
    let det = (a * d - b * c).abs();
    let norm2 = a*a + b*b + c*c + d*d;
    if det <= 1e-6 * norm2 {
        return None;
    }
    let offset = dist2(world_to_screen(cursor, view, eye, bounds), screen).sqrt();
    let r = (radius + offset + 2.0) as f64 * norm2.sqrt() / det;
    let pad = (cursor - eye).truncate().length() * f32::EPSILON as f64 * 8.0;
    let r = r + pad + 1e-5;
    r.is_finite().then_some(r)
}

// A slot lives only for one cursor sample. The reference pass can reorder
// wires or add new ones, so an ordinal alone cannot identify its geometry.
pub(super) struct PreparedPlanCurves<'w> {
    pub(super) wire: &'w WireModel,
    pub(super) origin: DVec3,
    pub(super) radius: f64,
    // None means the wire is not representable in this plane. A valid
    // empty list must still suppress spurious chord crossings.
    pub(super) curves: Option<Vec<Curve>>,
}

pub(super) fn prepare_plan_curves<'w>(
    slot: &mut Option<PreparedPlanCurves<'w>>,
    wire: &'w WireModel,
    frame: &WirePlane,
    radius: f64,
) {
    if slot.as_ref().is_some_and(|cached| {
        std::ptr::eq(cached.wire, wire)
            && cached.origin == frame.origin
            && cached.radius == radius
    }) {
        return;
    }
    let mut curves = curves_in_frame(wire, frame, INTERSECTION_PLANE_TOL);
    if let Some(curves) = &mut curves {
        // Validate the entire wire and recover its f64 vertices before filtering.
        // Keep full rings for arcs so a crossing outside the display chords survives.
        let near_ring = |centre: [f64; 2], r: f64| {
            let distance = centre[0].hypot(centre[1]);
            (distance - r.abs()).abs() <= radius + r.abs() * 1e-9
        };
        curves.retain(|curve| match curve {
            Curve::Line(line) => (0..2).all(|k| {
                line.start[k].min(line.end[k]) <= radius && line.start[k].max(line.end[k]) >= -radius
            }),
            Curve::Arc(arc) => near_ring(arc.centre, arc.radius),
            Curve::Circle(circle) => near_ring(circle.centre, circle.radius),
            _ => true,
        });
    }
    *slot = Some(PreparedPlanCurves {
        wire,
        origin: frame.origin,
        radius,
        curves,
    });
}

const INTERSECTION_PLANE_TOL: f64 = 1e-7;

pub(super) fn exact_curve_pair(
    wire_a: &WireModel,
    wire_b: &WireModel,
) -> Option<(WirePlane, Vec<Curve>, Vec<Curve>)> {
    let frame = wire_plane(wire_a).or_else(|| wire_plane(wire_b))?;

    let curves_a = curves_in_frame(wire_a, &frame, INTERSECTION_PLANE_TOL)?;
    let curves_b = curves_in_frame(wire_b, &frame, INTERSECTION_PLANE_TOL)?;

    // Two lines have nothing this path can improve on (the segment sweep is
    // already exact for a straight pair); avoid the extra work.
    let a_all_lines = curves_a.iter().all(|c| matches!(c, Curve::Line(_)));
    let b_all_lines = curves_b.iter().all(|c| matches!(c, Curve::Line(_)));
    if a_all_lines && b_all_lines {
        return None;
    }

    Some((frame, curves_a, curves_b))
}

pub fn exact_curve_intersections(
    wire_a: &WireModel,
    wire_b: &WireModel,
) -> Option<Vec<DVec3>> {
    let (frame, a, b) = exact_curve_pair(wire_a, wire_b)?;
    Some(intersect_curves_in_frame(&frame, &a, &b))
}

pub(super) fn intersect_curves_in_frame(frame: &WirePlane, curves_a: &[Curve], curves_b: &[Curve]) -> Vec<DVec3> {
    let tolerance = ocs_geom::geom2d::Tolerance::new(INTERSECTION_PLANE_TOL);
    let mut points: Vec<DVec3> = Vec::new();
    for ca in curves_a {
        for cb in curves_b {
            let crossings = ocs_geom::geom2d::intersect(ca, cb, tolerance);
            for c in crossings {
                let pt = frame.to_3d(c.point);
                if !points
                    .iter()
                    .any(|existing| existing.distance_squared(pt) <= 1e-12)
                {
                    points.push(pt);
                }
            }
        }
    }
    points
}

/// How far outside `[0, 1]` a segment parameter may fall from rounding alone.
/// A line drawn to end on another one (a T junction) meets it at exactly 0 or
/// 1, but the division can land a few ulps outside and reject the crossing.
const SEGMENT_PARAM_EPS: f64 = 1e-9;

/// A segment parameter inside `[0, 1]` up to rounding, clamped onto the
/// segment; `None` when it is truly off it.
pub(super) fn on_segment_param(t: f64) -> Option<f64> {
    (-SEGMENT_PARAM_EPS..=1.0 + SEGMENT_PARAM_EPS)
        .contains(&t)
        .then(|| t.clamp(0.0, 1.0))
}

/// Two segments of the same polyline that merely meet at a shared endpoint
/// are neighbours, not a self-intersection.
///
/// Non-adjacent segments are allowed to intersect even when they belong to
/// the same WireModel.
pub(super) fn segments_share_endpoint(a0: DVec3, a1: DVec3, b0: DVec3, b1: DVec3) -> bool {
    const EPS2: f64 = 1.0e-18;

    a0.distance_squared(b0) <= EPS2
        || a0.distance_squared(b1) <= EPS2
        || a1.distance_squared(b0) <= EPS2
        || a1.distance_squared(b1) <= EPS2
}
/// XY-plane segment-segment intersection.  Returns `None` if parallel or outside.
/// True 3D intersection of two segments: the point where their plan (XY)
/// projections cross **and** both segments are at the same height there. Returns
/// `None` when parallel in plan, out of range, or the segments only *appear* to
/// cross in plan because they sit at different Z — a real Intersection requires
/// the objects to actually meet, so that case is left to Apparent Intersection
/// (the view-space crossing). (#335)
pub(super) fn seg_intersect_3d(
    a0: glam::DVec3,
    a1: glam::DVec3,
    b0: glam::DVec3,
    b1: glam::DVec3,
) -> Option<glam::DVec3> {
    let d1x = a1.x - a0.x;
    let d1y = a1.y - a0.y;
    let d2x = b1.x - b0.x;
    let d2y = b1.y - b0.y;
    let cross = d1x * d2y - d1y * d2x;
    if cross.abs() < 1e-9 {
        return None;
    } // parallel in plan
    let ex = b0.x - a0.x;
    let ey = b0.y - a0.y;
    let t = on_segment_param((ex * d2y - ey * d2x) / cross)?;
    let s = on_segment_param((ex * d1y - ey * d1x) / cross)?;
    // The plans cross; the segments truly meet only if they are at the same
    // height at that crossing. Different Z ⇒ they merely overlap in plan, which
    // is an apparent (view-dependent) intersection, not a real one.
    let za = a0.z + t * (a1.z - a0.z);
    let zb = b0.z + s * (b1.z - b0.z);
    let tol = 1e-6_f64.max(1e-9 * za.abs().max(zb.abs()));
    if (za - zb).abs() > tol {
        return None;
    }
    Some(glam::DVec3::new(
        a0.x + t * d1x,
        a0.y + t * d1y,
        0.5 * (za + zb),
    ))
}

/// Intersection of two infinite lines in the XY plane, each given by an origin
/// and a direction. Returns `None` when the lines are parallel.
pub(super) fn line_intersect_xy(o1: DVec3, d1: DVec3, o2: DVec3, d2: DVec3) -> Option<DVec3> {
    let cross = d1.x * d2.y - d1.y * d2.x;
    if cross.abs() < 1e-15 {
        return None;
    }
    let ex = o2.x - o1.x;
    let ey = o2.y - o1.y;
    let t = (ex * d2.y - ey * d2.x) / cross;
    Some(DVec3::new(o1.x + d1.x * t, o1.y + d1.y * t, o1.z))
}

/// Screen-space 2D segment intersection.  Returns `(t, s)` parameters if found.
pub(super) fn seg_intersect_2d(a0: Point, a1: Point, b0: Point, b1: Point) -> Option<(f32, f32)> {
    let d1x = a1.x - a0.x;
    let d1y = a1.y - a0.y;
    let d2x = b1.x - b0.x;
    let d2y = b1.y - b0.y;
    let cross = d1x * d2y - d1y * d2x;
    if cross.abs() < 1e-6 {
        return None;
    }
    let ex = b0.x - a0.x;
    let ey = b0.y - a0.y;
    let t = (ex * d2y - ey * d2x) / cross;
    let s = (ex * d1y - ey * d1x) / cross;
    if t < 0.0 || t > 1.0 || s < 0.0 || s > 1.0 {
        return None;
    }
    Some((t, s))
}

/// Returns the two external tangent points on an XY circle.
pub(super) fn circle_tangent_points(p: Vec3, center: Vec3, radius: f32) -> Option<(Vec3, Vec3)> {
    let curve = ocs_geom::geom2d::Curve::Circle(ocs_geom::geom2d::Circle {
        centre: [center.x as f64, center.y as f64],
        radius: radius as f64,
    });
    let points = ocs_geom::geom2d::tangent_from(&curve, [p.x as f64, p.y as f64]);
    let [first, second] = points.as_slice() else {
        return None;
    };
    Some((
        Vec3::new(first.point[0] as f32, first.point[1] as f32, center.z),
        Vec3::new(second.point[0] as f32, second.point[1] as f32, center.z),
    ))
}

pub(super) fn planar_circle_tangent_points(
    from: DVec3,
    center: [f64; 3],
    axis_x: [f64; 3],
    axis_y: [f64; 3],
    radius: f64,
) -> Vec<DVec3> {
    let plane = ocs_geom::space::Plane::from_axes(center, axis_x, axis_y);
    let Some(from) = plane.project(from.to_array()) else {
        return Vec::new();
    };
    let curve = ocs_geom::geom2d::Curve::Circle(ocs_geom::geom2d::Circle {
        centre: [0.0, 0.0],
        radius,
    });
    ocs_geom::geom2d::tangent_from(&curve, from)
        .into_iter()
        .map(|point| DVec3::from_array(plane.point_at(point.point)))
        .collect()
}

pub(super) fn arc_tangent_points(
    from: DVec3,
    center: [f64; 3],
    axis_x: [f64; 3],
    axis_y: [f64; 3],
    radius: f64,
    start_angle: f64,
    end_angle: f64,
) -> Vec<DVec3> {
    let plane = ocs_geom::space::Plane::from_axes(center, axis_x, axis_y);
    let Some(from) = plane.project(from.to_array()) else {
        return Vec::new();
    };
    let curve = ocs_geom::geom2d::Curve::Arc(ocs_geom::geom2d::Arc {
        centre: [0.0, 0.0],
        radius,
        start_angle,
        end_angle,
    });
    ocs_geom::geom2d::tangent_from(&curve, from)
        .into_iter()
        .map(|point| DVec3::from_array(plane.point_at(point.point)))
        .collect()
}

/// Whether ellipse parameter `t` lies on the arc running counter-clockwise
/// from `start_param` to `end_param`. A zero or full-turn span is the whole
/// ellipse.
pub(super) fn is_ellipse_param_on_arc(t: f64, start_param: f64, end_param: f64) -> bool {
    use std::f64::consts::TAU;
    let span = end_param - start_param;
    if span.abs() < 1e-9 || span.abs() >= TAU - 1e-9 {
        return true;
    }
    let sweep = span.rem_euclid(TAU);
    let along = (t - start_param).rem_euclid(TAU);
    along <= sweep + 1e-6 || along >= TAU - 1e-6
}

pub(super) fn planar_ellipse_tangent_points(
    from: DVec3,
    center: DVec3,
    major_axis: DVec3,
    normal: DVec3,
    minor_axis_ratio: f64,
    start_param: f64,
    end_param: f64,
) -> Vec<DVec3> {
    let a = major_axis.length();
    let b = a * minor_axis_ratio;
    if a < 1e-9 || b < 1e-9 {
        return Vec::new();
    }
    let u_dir = major_axis / a;
    let n_hat = normal.normalize_or_zero();
    let v_dir = n_hat.cross(u_dir).normalize_or_zero();

    let d = from - center;
    let u0 = d.dot(u_dir);
    let v0 = d.dot(v_dir);
    let u_norm = u0 / a;
    let v_norm = v0 / b;
    let dist = (u_norm * u_norm + v_norm * v_norm).sqrt();
    if dist <= 1.0 + 1e-9 {
        return Vec::new();
    }

    let theta0 = v_norm.atan2(u_norm);
    let delta = (1.0 / dist).acos();
    let t0 = theta0 + delta;
    let t1 = theta0 - delta;

    let mut points = Vec::new();
    if is_ellipse_param_on_arc(t0, start_param, end_param) {
        points.push(center + u_dir * (a * t0.cos()) + v_dir * (b * t0.sin()));
    }
    if is_ellipse_param_on_arc(t1, start_param, end_param) {
        points.push(center + u_dir * (a * t1.cos()) + v_dir * (b * t1.sin()));
    }
    points
}
