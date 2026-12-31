// FILLET and CHAMFER on the segments and corners of a polyline.

use super::*;

// ── LwPolyline helpers ────────────────────────────────────────────────────

/// Find the index of the LwPolyline segment nearest to `click` (DXF XY).
pub(super) fn lwpoly_nearest_seg(poly: &LwPolyline, click: [f64; 2]) -> usize {
    let n = poly.vertices.len();
    let seg_count = if poly.is_closed {
        n
    } else {
        n.saturating_sub(1)
    };
    let mut best_idx = 0;
    let mut best_dist = f64::MAX;
    for i in 0..seg_count {
        let v0 = &poly.vertices[i];
        let v1 = &poly.vertices[(i + 1) % n];
        let px = v0.location.x;
        let py = v0.location.y;
        let end = [v1.location.x, v1.location.y];
        let dist = if let Some(arc) = crate::entities::common::BulgeArc::from_bulge(
            [px, py], end, v0.bulge,
        ) {
            // A nearby straight side can be closer than the chord even
            // when the cursor is directly on the arc.
            let (start, end) = if arc.sweep < 0.0 {
                (arc.end_angle, arc.start_angle)
            } else {
                (arc.start_angle, arc.end_angle)
            };
            let angle = clamp_angle_to_arc(arc_angle_at(arc.center, click), start, end);
            let cx = arc.center[0] + arc.radius * angle.cos() - click[0];
            let cy = arc.center[1] + arc.radius * angle.sin() - click[1];
            cx * cx + cy * cy
        } else {
            let dx = end[0] - px;
            let dy = end[1] - py;
            let len2 = dx * dx + dy * dy;
            let t = if len2 < 1e-24 {
                0.0
            } else {
                ((click[0] - px) * dx + (click[1] - py) * dy) / len2
            }
            .clamp(0.0, 1.0);
            let cx = px + t * dx - click[0];
            let cy = py + t * dy - click[1];
            cx * cx + cy * cy
        };
        if dist < best_dist {
            best_dist = dist;
            best_idx = i;
        }
    }
    best_idx
}

/// A polyline's bulged segment as the counter-clockwise arc it draws, and
/// whether the polyline runs it clockwise (a negative bulge): then the arc
/// starts at the segment's end vertex.
pub(super) fn lwpoly_seg_as_arc(poly: &LwPolyline, seg_idx: usize) -> Option<(ArcEnt, bool)> {
    let n = poly.vertices.len();
    let v0 = poly.vertices.get(seg_idx)?;
    let v1 = poly.vertices.get((seg_idx + 1) % n)?;
    let bulge = crate::entities::common::BulgeArc::from_bulge(
        [v0.location.x, v0.location.y],
        [v1.location.x, v1.location.y],
        v0.bulge,
    )?;
    let reversed = bulge.sweep < 0.0;
    let mut arc = ArcEnt::new();
    arc.common = poly.common.clone();
    arc.common.handle = Handle::NULL;
    arc.center = Vector3::new(bulge.center[0], bulge.center[1], poly.elevation);
    arc.radius = bulge.radius;
    let (start, end) = if reversed {
        (bulge.end_angle, bulge.start_angle)
    } else {
        (bulge.start_angle, bulge.end_angle)
    };
    arc.start_angle = norm_angle(start);
    arc.end_angle = norm_angle(end);
    Some((arc, reversed))
}

/// The polyline with its bulged segment `seg_idx` replaced by `arc`, the
/// segment's arc as the fillet cut it back or extended it: both ends of the
/// segment go to the arc's ends, the bulge follows its new sweep.
pub(super) fn rebuild_poly_from_trimmed_arc(
    poly: &LwPolyline,
    seg_idx: usize,
    reversed: bool,
    arc: &ArcEnt,
) -> LwPolyline {
    let n = poly.vertices.len();
    let mut new_poly = poly.clone();
    new_poly.common.handle = Handle::NULL;
    let at = |angle: f64| {
        (
            arc.center.x + arc.radius * angle.cos(),
            arc.center.y + arc.radius * angle.sin(),
        )
    };
    let (first, last) = if reversed {
        (at(arc.end_angle), at(arc.start_angle))
    } else {
        (at(arc.start_angle), at(arc.end_angle))
    };
    let sweep = arc_span(arc.start_angle, arc.end_angle);
    let vertex = &mut new_poly.vertices[seg_idx];
    vertex.location.x = first.0;
    vertex.location.y = first.1;
    vertex.bulge = (sweep / 4.0).tan() * if reversed { -1.0 } else { 1.0 };
    let end = &mut new_poly.vertices[(seg_idx + 1) % n];
    end.location.x = last.0;
    end.location.y = last.1;
    new_poly
}

/// Extract a LwPolyline segment as a virtual `LineEnt` (ignores bulge).
pub(super) fn lwpoly_seg_as_line(poly: &LwPolyline, seg_idx: usize) -> LineEnt {
    let n = poly.vertices.len();
    let v0 = &poly.vertices[seg_idx];
    let v1 = &poly.vertices[(seg_idx + 1) % n];
    let mut l = LineEnt::new();
    l.common = poly.common.clone();
    l.common.handle = Handle::NULL;
    l.start = Vector3::new(v0.location.x, v0.location.y, poly.elevation);
    l.end = Vector3::new(v1.location.x, v1.location.y, poly.elevation);
    l
}

/// Compute the LwPolyline bulge for the arc from T1 to T2 whose center is `arc_center`.
/// Positive = CCW, negative = CW.
pub(super) fn compute_bulge(t1: [f64; 2], t2: [f64; 2], arc_center: [f64; 2]) -> f64 {
    let a1 = (t1[1] - arc_center[1]).atan2(t1[0] - arc_center[0]);
    let a2 = (t2[1] - arc_center[1]).atan2(t2[0] - arc_center[0]);
    // CCW angular span from T1 to T2
    let span_ccw = ((a2 - a1) % TAU + TAU) % TAU;
    // Determine whether the fillet arc goes CCW (center to left of T1→T2) or CW.
    let chord = [t2[0] - t1[0], t2[1] - t1[1]];
    let mid = [(t1[0] + t2[0]) * 0.5, (t1[1] + t2[1]) * 0.5];
    let to_c = [arc_center[0] - mid[0], arc_center[1] - mid[1]];
    let cross = chord[0] * to_c[1] - chord[1] * to_c[0];
    if cross >= 0.0 {
        (span_ccw / 4.0).tan() // CCW arc
    } else {
        let span_cw = TAU - span_ccw;
        -(span_cw / 4.0).tan() // CW arc
    }
}
#[derive(Clone, Copy)]
struct PolylineCornerFillet {
    incoming: [f64; 2],
    outgoing: [f64; 2],
    bulge: f64,
}

pub(super) fn segment_parameter(point: [f64; 2], start: [f64; 2], end: [f64; 2]) -> Option<f64> {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let len2 = dx * dx + dy * dy;

    if len2 <= 1.0e-20 {
        return None;
    }

    Some(((point[0] - start[0]) * dx + (point[1] - start[1]) * dy) / len2)
}

/// Apply the current FILLET radius to every eligible corner of a 2D polyline.
///
/// Initial scope deliberately handles straight-segment corners only. Corners
/// adjacent to an existing bulge arc are preserved unchanged.
/// Chamfer every corner of an LwPolyline where two straight segments meet:
/// `d1` back along the segment into the corner, `d2` along the one out of it.
/// A corner whose segments are too short for the distances is left as it is,
/// and so is the whole polyline when two chamfers would overlap on a segment.
pub(super) fn chamfer_entire_lwpolyline(poly: &LwPolyline, cut: ChamferCut) -> Option<LwPolyline> {
    let n = poly.vertices.len();
    if n < 3 || cut.is_zero() {
        return None;
    }
    let at = |i: usize| [poly.vertices[i].location.x, poly.vertices[i].location.y];
    let along = |from: [f64; 2], to: [f64; 2], d: f64| {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let len = dx.hypot(dy);
        (d <= len + 1.0e-9 && len > 1.0e-12)
            .then(|| [from[0] + dx / len * d, from[1] + dy / len * d])
    };
    // (point on the incoming segment, point on the outgoing one) per corner.
    let mut corners: Vec<Option<([f64; 2], [f64; 2])>> = vec![None; n];
    let (first, end) = if poly.is_closed { (0, n) } else { (1, n - 1) };
    for (i, corner) in corners.iter_mut().enumerate().take(end).skip(first) {
        let prev = if i == 0 { n - 1 } else { i - 1 };
        let next = (i + 1) % n;
        if poly.vertices[prev].bulge.abs() >= 1.0e-9 || poly.vertices[i].bulge.abs() >= 1.0e-9 {
            continue;
        }
        let (a, b, c) = (at(prev), at(i), at(next));
        // Collinear segments have no corner to cut.
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() < 1.0e-12 {
            continue;
        }
        let Some((d1, d2)) = cut.distances([a[0] - b[0], a[1] - b[1]], [c[0] - b[0], c[1] - b[1]])
        else {
            continue;
        };
        if let (Some(cut_in), Some(cut_out)) = (along(b, a, d1), along(b, c, d2)) {
            *corner = Some((cut_in, cut_out));
        }
    }
    if corners.iter().all(Option::is_none) {
        return None;
    }
    // Two chamfers on one segment must not cross each other.
    let segments = if poly.is_closed { n } else { n - 1 };
    for i in 0..segments {
        let next = (i + 1) % n;
        let (start, end) = (at(i), at(next));
        let from = corners[i].map_or(start, |corner| corner.1);
        let to = corners[next].map_or(end, |corner| corner.0);
        match (
            segment_parameter(from, start, end),
            segment_parameter(to, start, end),
        ) {
            (Some(t0), Some(t1)) if t0 > t1 + 1.0e-9 => return None,
            _ => {}
        }
    }
    let mut result = poly.clone();
    result.common.handle = Handle::NULL;
    result.vertices.clear();
    for (i, original) in poly.vertices.iter().enumerate() {
        match corners[i] {
            Some((cut_in, cut_out)) => {
                for point in [cut_in, cut_out] {
                    let mut vertex = *original;
                    vertex.location.x = point[0];
                    vertex.location.y = point[1];
                    vertex.bulge = 0.0;
                    result.vertices.push(vertex);
                }
            }
            None => result.vertices.push(*original),
        }
    }
    Some(result)
}

pub(super) fn fillet_entire_lwpolyline(poly: &LwPolyline, radius: f64) -> Option<LwPolyline> {
    let n = poly.vertices.len();

    if n < 3 || radius <= 1.0e-9 {
        return None;
    }

    let mut corners: Vec<Option<PolylineCornerFillet>> = vec![None; n];

    let first_corner = if poly.is_closed { 0 } else { 1 };
    let end_corner = if poly.is_closed {
        n
    } else {
        n.saturating_sub(1)
    };

    for (i, corner) in corners.iter_mut().enumerate().take(end_corner).skip(first_corner) {
        let prev = if i == 0 { n - 1 } else { i - 1 };

        // A bulge belongs to the segment starting at that vertex.
        // For now only fillet corners where both adjacent segments are straight.
        if poly.vertices[prev].bulge.abs() >= 1.0e-9 || poly.vertices[i].bulge.abs() >= 1.0e-9 {
            continue;
        }

        let incoming = lwpoly_seg_as_line(poly, prev);
        let outgoing = lwpoly_seg_as_line(poly, i);

        // Pick points halfway along each segment, away from the corner.
        // This tells the existing line-line FILLET code which side to keep.
        let click_in = [
            (incoming.start.x + incoming.end.x) * 0.5,
            (incoming.start.y + incoming.end.y) * 0.5,
        ];
        let click_out = [
            (outgoing.start.x + outgoing.end.x) * 0.5,
            (outgoing.start.y + outgoing.end.y) * 0.5,
        ];

        let Some((trimmed_in, trimmed_out, maybe_arc)) =
            compute_fillet(&incoming, click_in, &outgoing, click_out, radius)
        else {
            continue;
        };

        let (
            EntityType::Line(trimmed_in),
            EntityType::Line(trimmed_out),
            Some(EntityType::Arc(arc)),
        ) = (trimmed_in, trimmed_out, maybe_arc)
        else {
            continue;
        };

        let tangent_in = [trimmed_in.end.x, trimmed_in.end.y];
        let tangent_out = [trimmed_out.start.x, trimmed_out.start.y];

        let in_start = [incoming.start.x, incoming.start.y];
        let in_end = [incoming.end.x, incoming.end.y];
        let out_start = [outgoing.start.x, outgoing.start.y];
        let out_end = [outgoing.end.x, outgoing.end.y];

        let Some(t_in) = segment_parameter(tangent_in, in_start, in_end) else {
            continue;
        };
        let Some(t_out) = segment_parameter(tangent_out, out_start, out_end) else {
            continue;
        };

        // Whole-polyline FILLET should not extend past neighbouring vertices.
        // If this radius cannot fit at this corner, leave that corner unchanged.
        if !(-1.0e-9..=1.0 + 1.0e-9).contains(&t_in) || !(-1.0e-9..=1.0 + 1.0e-9).contains(&t_out) {
            continue;
        }

        *corner = Some(PolylineCornerFillet {
            incoming: tangent_in,
            outgoing: tangent_out,
            bulge: compute_bulge(tangent_in, tangent_out, [arc.center.x, arc.center.y]),
        });
    }

    if corners.iter().all(Option::is_none) {
        return None;
    }

    // Adjacent fillets must not consume more than the shared segment.
    // Reject the operation rather than producing an inverted/overlapping edge.
    let segment_count = if poly.is_closed { n } else { n - 1 };

    for i in 0..segment_count {
        let next = (i + 1) % n;

        let start = corners[i]
            .map(|corner| corner.outgoing)
            .unwrap_or([poly.vertices[i].location.x, poly.vertices[i].location.y]);

        let end = corners[next].map(|corner| corner.incoming).unwrap_or([
            poly.vertices[next].location.x,
            poly.vertices[next].location.y,
        ]);

        let original_start = [poly.vertices[i].location.x, poly.vertices[i].location.y];
        let original_end = [
            poly.vertices[next].location.x,
            poly.vertices[next].location.y,
        ];

        let Some(start_t) = segment_parameter(start, original_start, original_end) else {
            continue;
        };
        let Some(end_t) = segment_parameter(end, original_start, original_end) else {
            continue;
        };

        if start_t > end_t + 1.0e-9 {
            return None;
        }
    }

    let mut result = poly.clone();
    result.common.handle = Handle::NULL;
    result.vertices.clear();

    for (i, original) in poly.vertices.iter().enumerate() {
        if let Some(corner) = corners[i] {
            let mut tangent_in = *original;
            tangent_in.location.x = corner.incoming[0];
            tangent_in.location.y = corner.incoming[1];
            tangent_in.bulge = corner.bulge;

            let mut tangent_out = *original;
            tangent_out.location.x = corner.outgoing[0];
            tangent_out.location.y = corner.outgoing[1];

            // This corner is only eligible when its outgoing segment is straight.
            tangent_out.bulge = 0.0;

            result.vertices.push(tangent_in);
            result.vertices.push(tangent_out);
        } else {
            result.vertices.push(*original);
        }
    }

    Some(result)
}
/// Rebuild a LwPolyline, replacing the corner vertex at `corner_idx` with two
/// new vertices T1 (start of fillet arc) and T2 (end of fillet arc).
/// `bulge` encodes the direction and span of the arc (T1 → T2).
pub(super) fn lwpoly_replace_corner(
    poly: &LwPolyline,
    corner_idx: usize,
    t1: [f64; 2],
    t2: [f64; 2],
    bulge: f64,
) -> LwPolyline {
    let mut new_poly = poly.clone();
    new_poly.common.handle = Handle::NULL;
    let orig = poly.vertices[corner_idx];
    let mut vt1 = orig;
    vt1.location.x = t1[0];
    vt1.location.y = t1[1];
    vt1.bulge = bulge;
    let mut vt2 = orig;
    vt2.location.x = t2[0];
    vt2.location.y = t2[1];
    vt2.bulge = 0.0;
    new_poly.vertices.remove(corner_idx);
    new_poly.vertices.insert(corner_idx, vt2);
    // A zero-size chamfer or fillet meets at one point: a second vertex there
    // would leave a zero-length segment in the polyline.
    if !same_xy(t1, t2) {
        new_poly.vertices.insert(corner_idx, vt1);
    }
    new_poly
}

/// Whether two plan points coincide within the modify tolerance.
pub(super) fn same_xy(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9
}

/// Rebuild a LwPolyline after shortening segment `seg_idx`:
/// `new_start` / `new_end` replace the segment's start/end vertex if `Some`.
pub(super) fn lwpoly_shorten_seg(
    poly: &LwPolyline,
    seg_idx: usize,
    new_start: Option<[f64; 2]>,
    new_end: Option<[f64; 2]>,
) -> LwPolyline {
    let n = poly.vertices.len();
    let mut new_poly = poly.clone();
    new_poly.common.handle = Handle::NULL;
    if let Some([x, y]) = new_start {
        new_poly.vertices[seg_idx].location.x = x;
        new_poly.vertices[seg_idx].location.y = y;
        new_poly.vertices[seg_idx].bulge = 0.0;
    }
    if let Some([x, y]) = new_end {
        let end_idx = (seg_idx + 1) % n;
        new_poly.vertices[end_idx].location.x = x;
        new_poly.vertices[end_idx].location.y = y;
    }
    new_poly
}

/// A single-corner chamfer, like the whole-polyline option, only cuts
/// straight segments. Joining a point on the chord would erase the bulge.
pub(super) fn chamfer_segment(poly: &LwPolyline, click: [f64; 2]) -> Option<usize> {
    let seg = lwpoly_nearest_seg(poly, click);
    (poly.vertices.len() >= 2 && poly.vertices[seg].bulge.abs() < 1e-9).then_some(seg)
}
