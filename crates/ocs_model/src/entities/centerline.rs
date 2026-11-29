//! The source a centre line follows: the two lines (or the line and the
//! arc) it was drawn between, resolved from the drawing.

use document::entities::{CenterLineSource, CenterLineSourceKind, EntityType};
use document::Handle;
use document::types::Vector3;
use glam::DVec3;
use ocs_geom::geom2d::{closest_point, Curve, Line as KernelLine};

pub fn vector(point: DVec3) -> Vector3 {
    Vector3::new(point.x, point.y, point.z)
}

pub fn dvec(point: Vector3) -> DVec3 {
    DVec3::new(point.x, point.y, point.z)
}

pub fn ocs_point(point: (f64, f64, f64), normal: Vector3) -> DVec3 {
    let point =
        crate::entities::transform::ocs_point_to_wcs(point, (normal.x, normal.y, normal.z));
    DVec3::new(point.0, point.1, point.2)
}

pub fn segment_distance(point: [f64; 2], start: [f64; 2], end: [f64; 2]) -> f64 {
    closest_point(&Curve::Line(KernelLine { start, end }), point).distance
}

pub fn segment_indices(vertex_count: usize, closed: bool) -> impl Iterator<Item = (usize, usize)> {
    let count = if closed && vertex_count > 2 {
        vertex_count
    } else {
        vertex_count.saturating_sub(1)
    };
    (0..count).map(move |start| (start, (start + 1) % vertex_count.max(1)))
}

/// Resolve a user pick to a line or the closest linear polyline segment.
pub fn picked_source(
    entity: &EntityType,
    handle: Handle,
    pick: DVec3,
) -> Option<(CenterLineSource, DVec3, DVec3)> {
    match entity {
        EntityType::Line(line) if line.length() > 1.0e-10 => Some((
            CenterLineSource {
                handle,
                kind: CenterLineSourceKind::Line,
                segment_index: -1,
                pick_point: vector(pick),
            },
            dvec(line.start),
            dvec(line.end),
        )),
        EntityType::LwPolyline(polyline) => {
            let local_pick = crate::entities::transform::wcs_point_to_ocs(
                (pick.x, pick.y, pick.z),
                (polyline.normal.x, polyline.normal.y, polyline.normal.z),
            );
            let pick_2d = [local_pick.0, local_pick.1];
            segment_indices(polyline.vertices.len(), polyline.is_closed)
                .filter(|(start, _)| polyline.vertices[*start].bulge.abs() <= 1.0e-12)
                .filter_map(|(start, end)| {
                    let a = polyline.vertices[start].location;
                    let b = polyline.vertices[end].location;
                    ((a.x - b.x).hypot(a.y - b.y) > 1.0e-10).then_some((start, a, b))
                })
                .min_by(|(_, a, b), (_, c, d)| {
                    segment_distance(pick_2d, [a.x, a.y], [b.x, b.y]).total_cmp(&segment_distance(
                        pick_2d,
                        [c.x, c.y],
                        [d.x, d.y],
                    ))
                })
                .map(|(index, a, b)| {
                    let start = ocs_point((a.x, a.y, polyline.elevation), polyline.normal);
                    let end = ocs_point((b.x, b.y, polyline.elevation), polyline.normal);
                    (
                        CenterLineSource {
                            handle,
                            kind: CenterLineSourceKind::LwPolylineSegment,
                            segment_index: index as i32,
                            pick_point: vector(pick),
                        },
                        start,
                        end,
                    )
                })
        }
        EntityType::Polyline2D(polyline) => {
            let local_pick = crate::entities::transform::wcs_point_to_ocs(
                (pick.x, pick.y, pick.z),
                (polyline.normal.x, polyline.normal.y, polyline.normal.z),
            );
            let pick_2d = [local_pick.0, local_pick.1];
            segment_indices(polyline.vertices.len(), polyline.is_closed())
                .filter(|(start, _)| polyline.vertices[*start].bulge.abs() <= 1.0e-12)
                .filter_map(|(start, end)| {
                    let a = polyline.vertices[start].location;
                    let b = polyline.vertices[end].location;
                    ((a.x - b.x).hypot(a.y - b.y) > 1.0e-10).then_some((start, a, b))
                })
                .min_by(|(_, a, b), (_, c, d)| {
                    segment_distance(pick_2d, [a.x, a.y], [b.x, b.y]).total_cmp(&segment_distance(
                        pick_2d,
                        [c.x, c.y],
                        [d.x, d.y],
                    ))
                })
                .map(|(index, a, b)| {
                    let start = ocs_point((a.x, a.y, polyline.elevation), polyline.normal);
                    let end = ocs_point((b.x, b.y, polyline.elevation), polyline.normal);
                    (
                        CenterLineSource {
                            handle,
                            kind: CenterLineSourceKind::Polyline2DSegment,
                            segment_index: index as i32,
                            pick_point: vector(pick),
                        },
                        start,
                        end,
                    )
                })
        }
        _ => None,
    }
}

/// The current endpoints of a centre-line source edge.
pub fn source_segment(
    document: &document::Document,
    source: &CenterLineSource,
) -> Option<(DVec3, DVec3)> {
    resolve_source(document, source)
}

pub fn resolve_source(
    document: &document::Document,
    source: &CenterLineSource,
) -> Option<(DVec3, DVec3)> {
    let entity = document.get_entity(source.handle)?;
    let (_, start, end) = picked_source(entity, source.handle, dvec(source.pick_point))?;
    match source.kind {
        CenterLineSourceKind::Line => matches!(entity, EntityType::Line(_)).then_some((start, end)),
        CenterLineSourceKind::LwPolylineSegment => {
            let EntityType::LwPolyline(polyline) = entity else {
                return None;
            };
            let index = usize::try_from(source.segment_index).ok()?;
            let end_index = if index + 1 < polyline.vertices.len() {
                index + 1
            } else if polyline.is_closed {
                0
            } else {
                return None;
            };
            if polyline.vertices.get(index)?.bulge.abs() > 1.0e-12 {
                return None;
            }
            let a = polyline.vertices[index].location;
            let b = polyline.vertices[end_index].location;
            Some((
                ocs_point((a.x, a.y, polyline.elevation), polyline.normal),
                ocs_point((b.x, b.y, polyline.elevation), polyline.normal),
            ))
        }
        CenterLineSourceKind::Polyline2DSegment => {
            let EntityType::Polyline2D(polyline) = entity else {
                return None;
            };
            let index = usize::try_from(source.segment_index).ok()?;
            let end_index = if index + 1 < polyline.vertices.len() {
                index + 1
            } else if polyline.is_closed() {
                0
            } else {
                return None;
            };
            if polyline.vertices.get(index)?.bulge.abs() > 1.0e-12 {
                return None;
            }
            let a = polyline.vertices[index].location;
            let b = polyline.vertices[end_index].location;
            Some((
                ocs_point((a.x, a.y, polyline.elevation), polyline.normal),
                ocs_point((b.x, b.y, polyline.elevation), polyline.normal),
            ))
        }
    }
}
