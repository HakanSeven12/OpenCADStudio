use super::*;

/// The gap between the sorted cuts of a closed curve that holds the click, the
/// last one wrapping past 1.0 back to the first cut.
fn cyclic_gap(ts: &[f64], t_click: f64) -> Option<(f64, f64)> {
    let click = t_click.rem_euclid(1.0);
    (0..ts.len()).find_map(|i| {
        let from = ts[i];
        let to = if i + 1 < ts.len() {
            ts[i + 1]
        } else {
            ts[0] + 1.0
        };
        let holds = |t: f64| t >= from && t < to;
        (holds(click) || holds(click + 1.0)).then_some((from, to))
    })
}

pub fn trim_ellipse(orig: &EllipseEnt, ts: &[f64], t_click: f64) -> Vec<EntityType> {
    let t0 = orig.start_parameter;
    let mut t1 = orig.end_parameter;
    if t1 <= t0 {
        t1 += TAU;
    }
    let span = t1 - t0;

    // A closed ellipse has no ends for `trim_intervals` to anchor on. Handing
    // it one makes it invent cuts at the parameter seam, so the survivor comes
    // back as two arcs either side of the seam instead of one joined across
    // it — and if the click lands in the wrapping piece, the wrong side goes.
    // Circles avoid this by treating the cuts cyclically; see `trim_circle`.
    if (span - TAU).abs() < 1e-9 {
        if ts.len() < 2 {
            return vec![];
        }
        let Some((from, to)) = cyclic_gap(ts, t_click) else {
            return vec![];
        };
        // The survivor runs from the far edge of the removed gap all the way
        // round to its near edge.
        return ellipse_span(orig, (to, from)).into_iter().collect();
    }

    let major_radius = orig.major_axis.x.hypot(orig.major_axis.y);
    if major_radius < 1e-9 {
        return vec![];
    }
    let curve = Curve::Ellipse(KernelEllipseArc {
        ellipse: KernelEllipse {
            centre: [orig.center.x, orig.center.y],
            major_radius,
            minor_radius: major_radius * orig.minor_axis_ratio,
            major_axis: [
                orig.major_axis.x / major_radius,
                orig.major_axis.y / major_radius,
            ],
        },
        start_parameter: t0,
        end_parameter: t1,
    });
    trim_intervals(&curve, ts, t_click)
        .into_iter()
        .filter_map(|span| ellipse_span(orig, span))
        .collect()
}

/// The part of an ellipse between two parameters of its own span (`0..=1`).
/// On a closed one the part may run over the seam: leaving the end below the
/// start is what signals the wrap to everything downstream.
pub fn ellipse_span(orig: &EllipseEnt, (ta, tb): (f64, f64)) -> Option<EntityType> {
    if (tb - ta).abs() < 1e-6 {
        return None;
    }
    let t0 = orig.start_parameter;
    let mut t1 = orig.end_parameter;
    if t1 <= t0 {
        t1 += TAU;
    }
    let span = t1 - t0;
    let closed = (span - TAU).abs() < 1e-9;
    let angle_at = |t: f64| t0 + span * if closed { t % 1.0 } else { t };
    let mut e = orig.clone();
    e.common.handle = Handle::NULL;
    e.start_parameter = angle_at(ta);
    e.end_parameter = angle_at(tb);
    Some(EntityType::Ellipse(Box::new(e)))
}

/// Extend an Ellipse arc to the nearest boundary (along the arc direction).
pub fn extend_ellipse(orig: &EllipseEnt, t_click: f64, geos: &[Geo]) -> Option<EntityType> {
    let t0 = orig.start_parameter;
    let mut t1 = orig.end_parameter;
    if t1 <= t0 {
        t1 += TAU;
    }
    let span = t1 - t0;
    let a = (orig.major_axis.x.powi(2) + orig.major_axis.y.powi(2)).sqrt();
    if a < 1e-9 {
        return None;
    }
    let b = a * orig.minor_axis_ratio;
    let (nx, ny) = (orig.major_axis.x / a, orig.major_axis.y / a);
    let cx = orig.center.x;
    let cy = orig.center.y;
    if span >= TAU - 1e-9 {
        return None; // already a full ellipse
    }
    // As for a circular arc: crossings around the FULL ellipse, re-expressed
    // relative to the arc's own span, so that t > 1 walks past the end and
    // wraps around toward the start.
    let ts = ellipse_seg_ts(cx, cy, a, b, nx, ny, t0, t0 + TAU, orig.common.handle, geos)
        .into_iter()
        .map(|t| t * TAU / span)
        .filter(|&t| t > 1.0 + 1e-6 && t < TAU / span - 1e-6);
    let extend_end = t_click >= 0.5;
    let best_t = if extend_end {
        ts.min_by(f64::total_cmp)
    } else {
        ts.max_by(f64::total_cmp)
    }?;
    let new_param = norm(t0 + span * best_t);
    let mut e = orig.clone();
    e.common.handle = Handle::NULL;
    if extend_end {
        e.end_parameter = new_param;
    } else {
        e.start_parameter = new_param;
    }
    Some(EntityType::Ellipse(Box::new(e)))
}

// ── Spline trim / extend ──────────────────────────────────────────────────

/// Trim a Spline entity. Returns surviving spline pieces (one or two); none
/// for a closed one that is not cut twice, which stays as it is.

pub fn trim_spline(orig: &SplineEnt, ts: &[f64], t_click: f64) -> Vec<EntityType> {
    if is_closed_spline(orig) {
        // Its seam is no cut: what stays is one piece, over the seam if need be.
        let mut cuts: Vec<f64> = ts.iter().map(|t| t.rem_euclid(1.0)).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|b, a| *b - *a < 1e-9);
        if cuts.len() > 1 && cuts[0] + 1.0 - cuts[cuts.len() - 1] < 1e-9 {
            cuts.pop();
        }
        if cuts.len() < 2 {
            return vec![];
        }
        return cyclic_gap(&cuts, t_click)
            .and_then(|(from, to)| {
                let shift = if to >= 1.0 { 1.0 } else { 0.0 };
                spline_span(orig, (to - shift, from + 1.0 - shift))
            })
            .into_iter()
            .collect();
    }
    let Some(curve) = spline_to_nurbs(orig) else {
        return vec![];
    };
    let curve = Curve::Nurbs(curve);

    trim_intervals(&curve, ts, t_click)
        .into_iter()
        .filter_map(|span| spline_span(orig, span))
        .collect()
}

/// The part of a spline between two parameters of its domain (`0..=1`). That
/// of a closed one runs on over the seam when the second lies past 1.
pub fn spline_span(orig: &SplineEnt, (ta, tb): (f64, f64)) -> Option<EntityType> {
    let piece = if tb > 1.0 + 1e-9 {
        match (spline_piece(orig, (ta, 1.0)), spline_piece(orig, (0.0, tb - 1.0))) {
            (Some(first), Some(second)) => joined_splines(&first, &second)?,
            (first, second) => first.or(second)?,
        }
    } else {
        spline_piece(orig, (ta, tb))?
    };
    Some(EntityType::Spline(Box::new(piece)))
}

fn spline_piece(orig: &SplineEnt, (ta, tb): (f64, f64)) -> Option<SplineEnt> {
    let (t0, t1) = spline_to_nurbs(orig)?.domain();
    let t_lo = t0 + ta * (t1 - t0);
    let t_hi = t0 + tb * (t1 - t0);
    if t_hi - t_lo < 1e-9 {
        return None;
    }
    // Cut away everything before the interval, then everything after
    // it, leaving [t_lo, t_hi]. Either cut is a no-op when the
    // interval already reaches that end of the curve — dropping the
    // piece there would delete the half the user meant to keep.
    let after_low = match spline_cut(orig, t_lo) {
        Some((_, right)) => right,
        None => orig.clone(),
    };
    Some(match spline_cut(&after_low, t_hi) {
        Some((middle, _)) => middle,
        // The interval reaches the far end, so nothing is left to cut.
        None => after_low,
    })
}

/// Continue an open spline along its endpoint tangent to the nearest boundary.
pub fn extend_spline(spl: &SplineEnt, t_click: f64, geos: &[Geo]) -> Option<EntityType> {
    use crate::entities::spline::{nurbs3, replace_with_nurbs};

    if spl.flags.closed || spl.flags.periodic {
        return None;
    }
    let curve = nurbs3(spl).or_else(|| {
        // The planar editor also accepts splines with an implicit knot vector.
        let planar = super::super::spline_ops::nurbs_to_spline(&spline_to_nurbs(spl)?, spl);
        nurbs3(&planar)
    })?;
    let (t0, t1) = curve.domain();
    let at_end = t_click >= 0.5;
    let (t, sign) = if at_end { (t1, 1.0) } else { (t0, -1.0) };
    let ep = DVec3::from_array(curve.point_at_knot(t));
    let mut tangent = DVec3::from_array(curve.derivative_at_knot(t)) * sign;
    if tangent.x.hypot(tangent.y) < 1e-12 {
        // The last control points coincide: take the direction just before.
        let step = (t1 - t0) * 1e-4;
        tangent = (ep - DVec3::from_array(curve.point_at_knot(t - sign * step))) / step;
    }
    let speed = tangent.x.hypot(tangent.y);
    if !speed.is_finite() || speed < 1e-12 {
        return None;
    }
    let shot = Curve::Ray(KernelRay {
        origin: [ep.x, ep.y],
        direction: [tangent.x / speed, tangent.y / speed],
    });
    let distance = cut_params(&shot, spl.common.handle, geos)
        .into_iter()
        .filter(|&d| d > 1e-6)
        .reduce(f64::min)?;

    // Join one straight Bezier span at the clamped end. Retain the old
    // knots and weights: refitting a uniform spline moves the entire body.
    let curve = if curve.knots()[0] != t0 || *curve.knots().last()? != t1 {
        curve.segment(t0, t1)?
    } else {
        curve
    };
    let degree = curve.degree();
    let span = distance / speed;
    let tip = t + sign * span;
    if !tip.is_finite() || tip == t {
        return None;
    }
    let mut result = spl.clone();
    result.common.handle = Handle::NULL;
    result.fit_points.clear();
    replace_with_nurbs(&mut result, &curve);
    let insert = if at_end { result.control_points.len() } else { 0 };
    let weight = if at_end { *result.weights.last()? } else { result.weights[0] };
    let points = (0..degree).map(|i| {
        let step = if at_end { i + 1 } else { degree - i };
        let p = ep + tangent * (span * step as f64 / degree as f64);
        Vector3::new(p.x, p.y, p.z)
    });
    result.control_points.splice(insert..insert, points);
    if result.flags.rational {
        result.weights.splice(insert..insert, vec![weight; degree]);
    } else {
        result.weights.clear();
    }
    // Leave degree copies at the join and clamp the new end.
    let knot = if at_end { result.knots.len() - 1 } else { 0 };
    result.knots.splice(knot..=knot, vec![tip; degree + 1]);
    Some(EntityType::Spline(Box::new(result)))
}

// ── Trim helpers ──────────────────────────────────────────────────────────

pub fn trim_intervals(curve: &Curve, ts: &[f64], t_click: f64) -> Vec<(f64, f64)> {
    kernel_trim_spans(curve, ts, t_click, KernelTolerance::new(CUT_TOLERANCE))
        .into_iter()
        .map(|span| (span[0], span[1]))
        .collect()
}

/// Trim a Line entity. Returns the surviving line segments.

pub fn trim_line(orig: &LineEnt, ts: &[f64], t_click: f64) -> Vec<EntityType> {
    let p1 = [orig.start.x, orig.start.y];
    let p2 = [orig.end.x, orig.end.y];
    let curve = Curve::Line(KernelLine { start: p1, end: p2 });
    trim_intervals(&curve, ts, t_click)
        .into_iter()
        .filter_map(|span| line_span(orig, span))
        .collect()
}

/// The part of a line between two parameters (`0..=1`).
pub fn line_span(orig: &LineEnt, (ta, tb): (f64, f64)) -> Option<EntityType> {
    let p1 = [orig.start.x, orig.start.y];
    let p2 = [orig.end.x, orig.end.y];
    let z = |t: f64| orig.start.z + (orig.end.z - orig.start.z) * t;
    let a = lerp2(p1, p2, ta);
    let b = lerp2(p1, p2, tb);
    if (b[0] - a[0]).hypot(b[1] - a[1]) < 1e-6 {
        return None;
    }
    let mut l = orig.clone();
    l.common.handle = Handle::NULL;
    l.start = Vector3::new(a[0], a[1], z(ta));
    l.end = Vector3::new(b[0], b[1], z(tb));
    Some(EntityType::Line(l))
}

/// Return the part removed by this trim pick, found as the gap containing the
/// cursor parameter between the surviving line segments.

pub fn extend_arc(orig: &ArcEnt, t_click: f64, geos: &[Geo]) -> Option<EntityType> {
    let cx = orig.center.x;
    let cy = orig.center.y;
    let r = orig.radius;
    if r < 1e-9 {
        return None;
    }
    let a0 = orig.start_angle;
    let a1 = orig.end_angle;
    let span = {
        let s = norm(a1) - norm(a0);
        if s <= 0.0 {
            s + TAU
        } else {
            s
        }
    };
    if span >= TAU - 1e-9 {
        return None; // already a full circle
    }
    // Boundary crossings around the FULL circle, then re-expressed relative
    // to the arc's own span: t ∈ [0,1] lies on the arc, t > 1 walks CCW past
    // the end and wraps around toward the start.
    let ts: Vec<f64> = arc_seg_ts(cx, cy, r, a0, a0 + TAU, orig.common.handle, geos)
        .into_iter()
        .map(|t| t * TAU / span)
        .collect();
    let extend_end = t_click >= 0.5;
    let best = if extend_end {
        // First crossing CCW past the end.
        ts.iter()
            .copied()
            .filter(|&t| t > 1.0 + 1e-6)
            .min_by(|x, y| x.partial_cmp(y).unwrap())
    } else {
        // First crossing CW before the start — in wrapped span-relative
        // coordinates that is the LARGEST t outside the arc.
        ts.iter()
            .copied()
            .filter(|&t| t > 1.0 + 1e-6)
            .max_by(|x, y| x.partial_cmp(y).unwrap())
    }?;
    let ang = norm(a0) + span * best;
    let mut a = orig.clone();
    a.common.handle = Handle::NULL;
    if extend_end {
        a.end_angle = ang;
    } else {
        a.start_angle = ang;
    }
    Some(EntityType::Arc(a))
}

/// Trim an Arc entity. Returns the surviving arc segments.

pub fn trim_arc(orig: &ArcEnt, ts: &[f64], t_click: f64) -> Vec<EntityType> {
    let a0 = orig.start_angle;
    let a1 = orig.end_angle;
    let curve = Curve::Arc(KernelArc {
        centre: [orig.center.x, orig.center.y],
        radius: orig.radius,
        start_angle: a0,
        end_angle: a1,
    });

    trim_intervals(&curve, ts, t_click)
        .into_iter()
        .filter_map(|span| arc_span(orig, span))
        .collect()
}

/// The part of an arc between two parameters (`0..=1`).
pub fn arc_span(orig: &ArcEnt, (ta, tb): (f64, f64)) -> Option<EntityType> {
    let a0 = orig.start_angle;
    let a1 = orig.end_angle;
    let span = {
        let s = norm(a1) - norm(a0);
        if s <= 0.0 {
            s + TAU
        } else {
            s
        }
    };
    let angle_at = |t: f64| norm(a0) + span * t;
    if (tb - ta).abs() < 1e-6 {
        return None;
    }
    let mut a = orig.clone();
    a.common.handle = Handle::NULL;
    a.start_angle = angle_at(ta);
    a.end_angle = angle_at(tb);
    Some(EntityType::Arc(a))
}

/// Trim a clicked Circle. A full circle has no endpoints, so it needs ≥2
/// boundary crossings: the arc segment containing the click is removed and the
/// circle becomes a single Arc spanning the rest. With fewer than two crossings
/// there is nothing to cut, so an empty result leaves the circle unchanged.
///
/// `ts` are the cut parameters in [0,1) around the circle (angle / TAU), sorted.

pub fn trim_circle(orig: &CircleEnt, ts: &[f64], t_click: f64) -> Vec<EntityType> {
    if ts.len() < 2 {
        return vec![];
    }
    let tc = t_click.rem_euclid(1.0);
    // Find the cyclic gap (ta, tb) between adjacent cuts that holds the click;
    // the last gap wraps past 1.0 back to the first cut.
    let n = ts.len();
    let mut removed: Option<(f64, f64)> = None;
    for i in 0..n {
        let ta = ts[i];
        let tb = if i + 1 < n { ts[i + 1] } else { ts[0] + 1.0 };
        if (tc >= ta && tc < tb) || (tc + 1.0 >= ta && tc + 1.0 < tb) {
            removed = Some((ta, tb));
            break;
        }
    }
    let (ta, tb) = match removed {
        Some(g) => g,
        None => return vec![],
    };

    // Surviving arc runs CCW from the far edge of the removed gap all the way
    // around to its near edge.
    vec![circle_span(orig, (tb, ta))]
}

/// The arc of a circle between two parameters (angle / TAU), counter-clockwise
/// and over the seam when it has to.
pub fn circle_span(orig: &CircleEnt, (ta, tb): (f64, f64)) -> EntityType {
    let mut arc = ArcEnt::new();
    arc.common = orig.common.clone();
    arc.common.handle = Handle::NULL;
    arc.center = orig.center;
    arc.radius = orig.radius;
    arc.thickness = orig.thickness;
    arc.normal = orig.normal;
    arc.start_angle = (ta % 1.0) * TAU;
    arc.end_angle = (tb % 1.0) * TAU;
    EntityType::Arc(arc)
}

/// Extract a sub-polyline between parameter `s0` and `s1` (`s0 < s1`).
/// Preserves and proportionally scales arc bulges on partial segments.

pub fn extract_sub_polyline(poly: &LwPolyline, s0: f64, s1: f64) -> Option<LwPolyline> {
    if s1 <= s0 + 1e-9 {
        return None;
    }
    let n = poly.vertices.len();
    if n < 2 {
        return None;
    }
    let closed = poly.is_closed;
    let seg_count = if closed { n } else { n - 1 };
    if seg_count == 0 {
        return None;
    }

    let vx = |i: usize| -> [f64; 2] {
        let v = &poly.vertices[i % n];
        [v.location.x, v.location.y]
    };
    let seg_bulge = |i: usize| -> f64 { poly.vertices[i % n].bulge };

    // The width at `u` along a segment; both ends 0 leave it to the polyline.
    let width = |i: usize, u: f64| {
        let v = &poly.vertices[i % n];
        v.start_width + u * (v.end_width - v.start_width)
    };

    let mut raw_verts: Vec<LwVertex> = Vec::new();
    let mut curr = s0;
    while curr < s1 - 1e-9 {
        let seg_idx_unwrapped = curr.floor() as usize;
        let next_int = (seg_idx_unwrapped + 1) as f64;
        let end_curr = s1.min(next_int);
        let seg = seg_idx_unwrapped % seg_count;
        let u_a = (curr - seg_idx_unwrapped as f64).clamp(0.0, 1.0);
        let u_b = (end_curr - seg_idx_unwrapped as f64).clamp(0.0, 1.0);
        if u_b > u_a + 1e-9 {
            let p0 = vx(seg);
            let p1 = vx(seg + 1);
            let b = seg_bulge(seg);
            let (start_pt, sub_bulge) = if let Some(ba) = BulgeArc::from_bulge(p0, p1, b) {
                let sp = ba.sample(u_a);
                let sub_b = if (u_a - 0.0).abs() < 1e-9 && (u_b - 1.0).abs() < 1e-9 {
                    b
                } else {
                    let sweep = ba.sweep * (u_b - u_a);
                    (sweep * 0.25).tan()
                };
                (sp, sub_b)
            } else {
                let sp = [p0[0] + u_a * (p1[0] - p0[0]), p0[1] + u_a * (p1[1] - p0[1])];
                (sp, 0.0)
            };
            let mut vertex = LwVertex::from_coords(start_pt[0], start_pt[1]);
            vertex.bulge = sub_bulge;
            vertex.start_width = width(seg, u_a);
            vertex.end_width = width(seg, u_b);
            raw_verts.push(vertex);
        }
        curr = end_curr;
    }

    // End point of the last sub-segment
    let end_pt = {
        let seg_idx_unwrapped = (s1 - 1e-9).floor() as usize;
        let seg = seg_idx_unwrapped % seg_count;
        let u = (s1 - seg_idx_unwrapped as f64).clamp(0.0, 1.0);
        let p0 = vx(seg);
        let p1 = vx(seg + 1);
        let b = seg_bulge(seg);
        if let Some(ba) = BulgeArc::from_bulge(p0, p1, b) {
            ba.sample(u)
        } else {
            [p0[0] + u * (p1[0] - p0[0]), p0[1] + u * (p1[1] - p0[1])]
        }
    };
    raw_verts.push(LwVertex::from_coords(end_pt[0], end_pt[1]));

    // Filter out coincident consecutive points to prevent degenerate zero-length segments
    let mut clean_verts: Vec<LwVertex> = Vec::new();
    for vertex in raw_verts {
        if let Some(last) = clean_verts.last_mut() {
            let (from, to) = (&last.location, &vertex.location);
            if (from.x - to.x).hypot(from.y - to.y) < 1e-6 {
                if last.bulge == 0.0 {
                    last.bulge = vertex.bulge;
                }
                last.start_width = vertex.start_width;
                last.end_width = vertex.end_width;
                continue;
            }
        }
        clean_verts.push(vertex);
    }

    if let Some(last) = clean_verts.last_mut() {
        last.bulge = 0.0;
    }

    if clean_verts.len() < 2 {
        return None;
    }

    let mut new_poly = poly.clone();
    new_poly.common.handle = Handle::NULL;
    new_poly.is_closed = false;
    new_poly.vertices = clean_verts;
    Some(new_poly)
}

/// Kernel curve for one LwPolyline segment.
///
/// The boolean tells whether the kernel curve runs opposite to the polyline's
/// own segment direction. Negative-bulge arcs are represented by the kernel as
/// a positive-sweep arc, so their intersection parameter has to be reversed
/// back to the polyline's local 0..1 parameter.

pub fn lwpoly_segment_curve(poly: &LwPolyline, segment: usize) -> Option<(Curve, bool)> {
    let n = poly.vertices.len();
    if n < 2 {
        return None;
    }

    let a = &poly.vertices[segment % n];
    let b = &poly.vertices[(segment + 1) % n];

    let p0 = [a.location.x, a.location.y];
    let p1 = [b.location.x, b.location.y];

    if (p1[0] - p0[0]).hypot(p1[1] - p0[1]) < 1e-12 {
        return None;
    }

    if let Some(arc) = BulgeArc::from_bulge(p0, p1, a.bulge) {
        if arc.sweep >= 0.0 {
            Some((
                Curve::Arc(KernelArc {
                    centre: arc.center,
                    radius: arc.radius,
                    start_angle: arc.start_angle,
                    end_angle: arc.start_angle + arc.sweep,
                }),
                false,
            ))
        } else {
            Some((
                Curve::Arc(KernelArc {
                    centre: arc.center,
                    radius: arc.radius,
                    start_angle: arc.end_angle,
                    end_angle: arc.end_angle - arc.sweep,
                }),
                true,
            ))
        }
    } else {
        Some((Curve::Line(KernelLine { start: p0, end: p1 }), false))
    }
}

/// Global polyline parameters at which non-adjacent segments of the same
/// polyline intersect.
///
/// Segment neighbours are deliberately excluded: their common vertex is a
/// normal polyline vertex, not a self-intersection. A polyline cuts itself
/// only when it is one of the cutting edges.

pub fn lwpoly_self_cut_params(poly: &LwPolyline, geos: &[Geo]) -> Vec<f64> {
    let n = poly.vertices.len();
    if n < 3 || !geos.iter().any(|geo| geo.handle() == poly.common.handle) {
        return Vec::new();
    }

    let closed = poly.is_closed;
    let segment_count = if closed { n } else { n - 1 };
    let total = segment_count as f64;

    let mut cuts = Vec::new();
    // Self-cuts previously reconstructed the arc/line for segment j inside
    // the nested O(N²) loop. Precompute every curve and its conservative
    // envelope once; index the envelopes so only spatially overlapping
    // non-neighbour pairs reach the exact intersection kernel.
    let curves: Vec<_> = (0..segment_count)
        .map(|i| lwpoly_segment_curve(poly, i))
        .collect();
    let spatial = TrimAabbIndex::new(curves.iter().map(|entry| {
        entry
            .as_ref()
            .and_then(|(curve, _)| trim_target_bounds(curve))
    }));
    for i in 0..segment_count {
        let Some((curve_a, reverse_a)) = curves[i].as_ref() else {
            continue;
        };
        let candidate_segments = trim_target_bounds(curve_a)
            .map(|bounds| spatial.overlapping(bounds))
            .unwrap_or_else(|| (0..segment_count).collect());

        for j in candidate_segments {
            if j <= i {
                continue;
            }
            // Ordinary neighbouring segments meet at their common vertex.
            let adjacent = j == i + 1 || (closed && i == 0 && j + 1 == segment_count);
            if adjacent {
                continue;
            }
            let Some((curve_b, reverse_b)) = curves[j].as_ref() else {
                continue;
            };
            let hits = kernel_intersect(curve_a, curve_b, KernelTolerance::new(CUT_TOLERANCE));

            for hit in hits {
                let mut ua = hit.t_a;
                let mut ub = hit.t_b;

                if *reverse_a {
                    ua = 1.0 - ua;
                }
                if *reverse_b {
                    ub = 1.0 - ub;
                }

                if !ua.is_finite()
                    || !ub.is_finite()
                    || ua < -1e-7
                    || ua > 1.0 + 1e-7
                    || ub < -1e-7
                    || ub > 1.0 + 1e-7
                {
                    continue;
                }

                ua = ua.clamp(0.0, 1.0);
                ub = ub.clamp(0.0, 1.0);

                // If both sides only touch at existing vertices, those
                // vertices already act as trim limits below.
                let a_endpoint = ua <= 1e-7 || ua >= 1.0 - 1e-7;
                let b_endpoint = ub <= 1e-7 || ub >= 1.0 - 1e-7;

                if a_endpoint && b_endpoint {
                    continue;
                }

                let pa = i as f64 + ua;
                let pb = j as f64 + ub;

                cuts.push(if closed { pa.rem_euclid(total) } else { pa });

                cuts.push(if closed { pb.rem_euclid(total) } else { pb });
            }
        }
    }

    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    cuts
}

/// The vertices of the segments a polyline crosses itself on. A trimmed piece
/// of a self-crossing polyline stops at those corners rather than running on
/// around them to the next crossing (#3505).
///
/// ponytail: every vertex of a self-crossed segment is a cut, read off side by
/// side screenshots of the other program; narrow it if a case shows a piece
/// that should still turn a corner.
pub fn lwpoly_self_cut_vertices(poly: &LwPolyline, self_cuts: &[f64]) -> Vec<f64> {
    let n = poly.vertices.len();
    let closed = poly.is_closed;
    let total = if closed { n } else { n.saturating_sub(1) } as f64;
    self_cuts
        .iter()
        .flat_map(|t| [t.floor(), t.floor() + 1.0])
        .map(|v| if closed { v.rem_euclid(total) } else { v })
        .collect()
}

/// Trim a clicked LwPolyline: remove the portion containing the click, bounded
/// by the nearest boundary intersections on each side. A closed polyline needs
/// ≥2 cuts and becomes an open polyline (the surviving arc); an open one yields
/// the surviving piece(s). Bulges on surviving arc segments are preserved
/// with proportionally scaled curvature.

pub fn lwpoly_cut_params(poly: &LwPolyline, geos: &[Geo]) -> Vec<f64> {
    let started = crate::perf::enabled().then(iced::time::Instant::now);
    let handle = poly.common.handle;
    let n = poly.vertices.len();
    if n < 2 {
        return Vec::new();
    }
    let closed = poly.is_closed;
    let seg_count = if closed { n } else { n - 1 };
    let total = seg_count as f64;
    let vx = |i: usize| -> [f64; 2] {
        let v = &poly.vertices[i % n];
        [v.location.x, v.location.y]
    };
    let seg_bulge = |i: usize| -> f64 { poly.vertices[i % n].bulge };

    // External boundary cuts as global params (segment index + local u).
    let mut cuts: Vec<f64> = Vec::new();
    // On a large low-poly drawing the same tens of thousands of boundaries
    // were scanned again for *every* target vertex. Index once per target
    // and narrow each segment's exact kernel pass to overlapping boundaries.
    let cutter_index = (seg_count >= 8 && geos.len() >= 256)
        .then(|| TrimAabbIndex::new(geos.iter().map(trim_geo_aabb)));
    let mut local_geos = Vec::new();

    for i in 0..seg_count {
        let p0 = vx(i);
        let p1 = vx(i + 1);
        let b = seg_bulge(i);
        let segment_geos = if let Some(index) = cutter_index.as_ref() {
            // Use the full supporting arc envelope for bulged segments. The
            // same conservative bounds are applied by cut_params itself.
            let bounds = lwpoly_segment_curve(poly, i)
                .as_ref()
                .and_then(|(curve, _)| trim_target_bounds(curve));
            if let Some(bounds) = bounds {
                local_geos.clear();
                local_geos.extend(
                    index
                        .overlapping(bounds)
                        .into_iter()
                        .map(|idx| geos[idx].clone()),
                );
                local_geos.as_slice()
            } else {
                geos
            }
        } else {
            geos
        };
        for u in polyline_seg_ts(p0, p1, b, handle, segment_geos) {
            let param = i as f64 + u.clamp(0.0, 1.0);

            cuts.push(if closed {
                param.rem_euclid(total)
            } else {
                param
            });
        }
    }

    let external_ms = crate::perf::elapsed_ms(started);

    // A polyline can also cut itself. These are intersections between
    // non-adjacent segments belonging to this same LwPolyline. Other vertices
    // are not cuts: the trimmed piece runs on past corners to the next
    // cutting edge. Quick mode takes the clicked segment of a polyline no
    // edge crosses (`quick_trim_lwpolyline`).
    let self_cuts = lwpoly_self_cut_params(poly, geos);
    cuts.extend(lwpoly_self_cut_vertices(poly, &self_cuts));
    cuts.extend(self_cuts);

    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let total_ms = crate::perf::elapsed_ms(started);
    if total_ms >= 8.0 {
        crate::perf_record!(
            "[perf] trim-lwpoly-cuts {total_ms:.2}ms segments={seg_count} boundaries={} external={external_ms:.2}ms self={:.2}ms cuts={}",
            geos.len(),
            total_ms - external_ms,
            cuts.len(),
        );
    }
    cuts
}

/// Given fixed cutting points, only locate the clicked segment and construct
/// its surviving pieces. Reusing these points on hover avoids repeating the
/// expensive multi-segment kernel intersection pass on every cursor move.

pub fn trim_lwpolyline_with_cuts(
    poly: &LwPolyline,
    cx: f64,
    cy: f64,
    cuts: &[f64],
) -> Option<Vec<EntityType>> {
    let pieces: Vec<EntityType> = lwpoly_spans_left(poly, cx, cy, cuts)?
        .into_iter()
        .filter_map(|(from, to)| extract_sub_polyline(poly, from, to))
        .map(EntityType::LwPolyline)
        .collect();
    (!pieces.is_empty()).then_some(pieces)
}

/// The stretches of `poly` that stay when the one clicked goes, as segment
/// numbers with the fraction along the segment.
fn lwpoly_spans_left(poly: &LwPolyline, cx: f64, cy: f64, cuts: &[f64]) -> Option<Vec<(f64, f64)>> {
    let n = poly.vertices.len();
    if n < 2 || cuts.is_empty() {
        return None;
    }
    let closed = poly.is_closed;
    let seg_count = if closed { n } else { n - 1 };
    let total = seg_count as f64;
    let vx = |i: usize| -> [f64; 2] {
        let v = &poly.vertices[i % n];
        [v.location.x, v.location.y]
    };
    let seg_bulge = |i: usize| -> f64 { poly.vertices[i % n].bulge };

    // Click param: nearest point on the polyline.
    let mut best = (f64::INFINITY, 0.0_f64);
    for i in 0..seg_count {
        let p0 = vx(i);
        let p1 = vx(i + 1);
        let b = seg_bulge(i);
        let (d, u) = if let Some(ba) = BulgeArc::from_bulge(p0, p1, b) {
            let angle = (cy - ba.center[1]).atan2(cx - ba.center[0]);
            let (travelled, sweep) = if ba.sweep >= 0.0 {
                ((angle - ba.start_angle).rem_euclid(TAU), ba.sweep)
            } else {
                ((ba.start_angle - angle).rem_euclid(TAU), -ba.sweep)
            };
            let u = if sweep < 1e-12 {
                0.0
            } else if travelled <= sweep {
                (travelled / sweep).clamp(0.0, 1.0)
            } else {
                let gap = TAU - sweep;
                let past_end = travelled - sweep;
                if past_end <= gap * 0.5 {
                    1.0
                } else {
                    0.0
                }
            };
            let pt = ba.sample(u);
            let dist2 = (pt[0] - cx).powi(2) + (pt[1] - cy).powi(2);
            (dist2, u)
        } else {
            let (dx, dy) = (p1[0] - p0[0], p1[1] - p0[1]);
            let len2 = dx * dx + dy * dy;
            let u = if len2 > 1e-12 {
                (((cx - p0[0]) * dx + (cy - p0[1]) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let px = p0[0] + u * dx;
            let py = p0[1] + u * dy;
            let dist2 = (px - cx).powi(2) + (py - cy).powi(2);
            (dist2, u)
        };
        if d < best.0 {
            best = (d, i as f64 + u);
        }
    }
    let t_click = best.1;

    let mut out: Vec<(f64, f64)> = Vec::new();
    if closed {
        if cuts.len() < 2 {
            return None;
        }
        let n = cuts.len();
        let mut removed = None;
        for i in 0..n {
            let a = cuts[i];
            let b = if i + 1 < n {
                cuts[i + 1]
            } else {
                cuts[0] + total
            };
            if (t_click >= a && t_click < b) || (t_click + total >= a && t_click + total < b) {
                removed = Some((a, b));
                break;
            }
        }
        let Some((lo, hi)) = removed else {
            return None;
        };
        let mut s1 = lo;
        while s1 <= hi {
            s1 += total;
        }
        out.push((hi, s1));
    } else {
        let mut bounds = vec![0.0];
        bounds.extend(cuts.iter().copied());
        bounds.push(total);
        bounds.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let n = bounds.len();
        let mut removed = None;
        for i in 0..n - 1 {
            let a = bounds[i];
            let b = bounds[i + 1];
            if (t_click >= a && t_click < b) || (i + 2 == n && t_click <= b) {
                removed = Some((a, b));
                break;
            }
        }
        let Some((lo, hi)) = removed else {
            return None;
        };
        if lo > 1e-6 {
            out.push((0.0, lo));
        }
        if hi < total - 1e-6 {
            out.push((hi, total));
        }
    }

    Some(out)
}

pub fn trim_lwpolyline(
    poly: &LwPolyline,
    cx: f64,
    cy: f64,
    geos: &[Geo],
) -> Option<Vec<EntityType>> {
    let cuts = lwpoly_cut_params(poly, geos);
    trim_lwpolyline_with_cuts(poly, cx, cy, &cuts)
}

/// Quick-mode trim of a polyline with its cutting points already solved. One
/// that no edge cuts apart loses the segment clicked, as an uncrossed line
/// goes as a whole (#5906).
pub fn quick_trim_lwpolyline(
    poly: &LwPolyline,
    cx: f64,
    cy: f64,
    cuts: &[f64],
) -> Option<Vec<EntityType>> {
    if poly.vertices.len() < 2 {
        return None;
    }
    let cuts = quick_cuts(poly, cuts);
    if cuts.is_empty() {
        return Some(Vec::new());
    }
    trim_lwpolyline_with_cuts(poly, cx, cy, &cuts)
}

/// The cuts of a quick trim: those of the edges, or every corner too when the
/// edges do not cut the polyline apart. None at all for a single segment that
/// goes as a whole.
fn quick_cuts(poly: &LwPolyline, cuts: &[f64]) -> Vec<f64> {
    let n = poly.vertices.len();
    let segments = if poly.is_closed { n } else { n.saturating_sub(1) };
    let mut cuts = cuts.to_vec();
    if segments <= 1 || cuts.len() >= if poly.is_closed { 2 } else { 1 } {
        return cuts;
    }
    cuts.extend((0..segments).map(|vertex| vertex as f64));
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    cuts
}

// ── 3D polylines ──────────────────────────────────────────────────────────

/// The corners a 3D polyline runs through, or `None` when it follows a spline
/// drawn from them.
fn corners(poly: &Polyline3D) -> Option<Vec<Vector3>> {
    (!poly.flags.spline_fit && poly.vertices.len() >= 2)
        .then(|| poly.vertices.iter().map(|v| v.position).collect())
}

/// A 3D polyline seen from above: the same segments, flat. Cuts are solved on
/// it, and what they give is laid out in space again by [`polyline3d_span`].
pub fn plan_of_polyline3d(poly: &Polyline3D) -> Option<LwPolyline> {
    let mut plan = LwPolyline::new();
    plan.common = poly.common.clone();
    plan.vertices = corners(poly)?
        .iter()
        .map(|p| LwVertex::from_coords(p.x, p.y))
        .collect();
    plan.is_closed = poly.is_closed();
    Some(plan)
}

/// The stretch of a 3D polyline between two of its segment parameters, open,
/// at the heights it had.
pub fn polyline3d_span(poly: &Polyline3D, (from, to): (f64, f64)) -> Option<Polyline3D> {
    if to <= from + 1e-9 {
        return None;
    }
    let corners = corners(poly)?;
    let n = corners.len();
    let at = |t: f64| {
        let segment = t.floor();
        let a = corners[segment as usize % n];
        let b = corners[(segment as usize + 1) % n];
        a + (b - a) * (t - segment)
    };
    let mut points = vec![at(from)];
    let mut corner = (from + 1e-9).floor() + 1.0;
    while corner < to - 1e-9 {
        points.push(corners[corner as usize % n]);
        corner += 1.0;
    }
    // The end of an open polyline has no segment after it to start.
    let end = to.round();
    points.push(if (to - end).abs() <= 1e-9 {
        corners[end as usize % n]
    } else {
        at(to)
    });
    let mut piece = poly.clone();
    piece.common.handle = Handle::NULL;
    piece.flags.closed = false;
    piece.vertices = points.into_iter().map(Vertex3DPolyline::new).collect();
    Some(piece)
}

/// Quick mode takes the clicked segment of one that nothing cuts apart.
pub fn trim_polyline3d(
    poly: &Polyline3D,
    cx: f64,
    cy: f64,
    geos: &[Geo],
    quick: bool,
) -> Option<Vec<EntityType>> {
    let plan = plan_of_polyline3d(poly)?;
    let mut cuts = lwpoly_cut_params(&plan, geos);
    if quick {
        cuts = quick_cuts(&plan, &cuts);
        if cuts.is_empty() {
            return Some(Vec::new());
        }
    }
    let pieces: Vec<EntityType> = lwpoly_spans_left(&plan, cx, cy, &cuts)?
        .into_iter()
        .filter_map(|span| polyline3d_span(poly, span))
        .map(|piece| EntityType::Polyline3D(Box::new(piece)))
        .collect();
    (!pieces.is_empty()).then_some(pieces)
}

/// Runs the end nearest the click on to the first boundary, up or down the
/// slope of the segment it ends.
pub fn extend_polyline3d(poly: &Polyline3D, cx: f64, cy: f64, geos: &[Geo]) -> Option<EntityType> {
    let EntityType::LwPolyline(plan) = extend_lwpoly(&plan_of_polyline3d(poly)?, cx, cy, geos)?
    else {
        return None;
    };
    let mut longer = poly.clone();
    longer.common.handle = Handle::NULL;
    let n = poly.vertices.len();
    for (end, inner) in [(0, 1), (n - 1, n - 2)] {
        let (a, b) = (poly.vertices[inner].position, poly.vertices[end].position);
        let to = plan.vertices[end].location;
        let run = (b.x - a.x).hypot(b.y - a.y);
        if run > 1e-12 && (to.x != b.x || to.y != b.y) {
            let along = (to.x - a.x).hypot(to.y - a.y) / run;
            longer.vertices[end].position = Vector3::new(to.x, to.y, a.z + (b.z - a.z) * along);
        }
    }
    Some(EntityType::Polyline3D(Box::new(longer)))
}

// ── Extend helpers ────────────────────────────────────────────────────────

/// Extend the first or last segment of an LwPolyline to the nearest boundary.
/// Click point (DXF XY) determines which end to extend.
/// The nearest boundary crossing past one end of a segment.
///
/// `t` runs on the infinite line through `from` → `to`: zero at `from`, one
/// at `to`. Extending the far end wants the smallest `t` above one; extending
/// the near end wants the largest `t` below zero. `None` when nothing lies
/// that way.
///
/// The crossings come from `cut_params`, which is the same kernel call every
/// other cut in this file uses. What was here instead was a match over every
/// `Geo` variant with its own line-line, line-circle and line-ellipse test —
/// twice, once for a line and once for a polyline's terminal segment — and a
/// boundary spline was walked as sixty-four chords rather than intersected.

pub fn extension_hit(
    from: [f64; 2],
    to: [f64; 2],
    handle: Handle,
    geos: &[Geo],
    beyond_end: bool,
) -> Option<f64> {
    let direction = [to[0] - from[0], to[1] - from[1]];
    if direction[0].hypot(direction[1]) < 1e-9 {
        return None;
    }
    // An infinite line rather than the segment: the crossing being looked for
    // is by definition off the end of the drawn part.
    let ray = Curve::XLine(KernelXLine {
        base: from,
        direction,
    });
    let hits = cut_params(&ray, handle, geos);
    if beyond_end {
        hits.into_iter()
            .filter(|t| *t > 1.0 + 1e-6)
            .min_by(f64::total_cmp)
    } else {
        hits.into_iter()
            .filter(|t| *t < -1e-6)
            .max_by(f64::total_cmp)
    }
}

pub fn extend_lwpoly(
    poly: &LwPolyline,
    click_x: f64,
    click_y: f64,
    geos: &[Geo],
) -> Option<EntityType> {
    let n = poly.vertices.len();
    if n < 2 || poly.is_closed {
        return None;
    }

    let first = &poly.vertices[0];
    let second = &poly.vertices[1];
    let last = &poly.vertices[n - 1];
    let prev = &poly.vertices[n - 2];

    let d_first = (first.location.x - click_x).hypot(first.location.y - click_y);
    let d_last = (last.location.x - click_x).hypot(last.location.y - click_y);
    let extend_end = d_last <= d_first;

    // A bulged terminal segment is a circular arc, not its chord. Extend it
    // on the same circle and update the bulge to represent the longer sweep.
    let segment = if extend_end { n - 2 } else { 0 };
    let start = &poly.vertices[segment];
    let end = &poly.vertices[segment + 1];
    if let Some(arc) = BulgeArc::from_bulge(
        [start.location.x, start.location.y],
        [end.location.x, end.location.y],
        start.bulge,
    ) {
        let sign = arc.sweep.signum();
        if sign == 0.0 {
            return None;
        }
        let terminal_angle = if extend_end {
            arc.start_angle + arc.sweep
        } else {
            arc.start_angle
        };
        // Crossings around the full circle from the terminal point, as CCW
        // fractions of a turn; a CW walk measures them from the far side.
        let ccw = extend_end == (sign > 0.0);
        let [cx, cy] = arc.center;
        let ts = arc_seg_ts(
            cx,
            cy,
            arc.radius,
            terminal_angle,
            terminal_angle + TAU,
            poly.common.handle,
            geos,
        );
        let travel = ts
            .into_iter()
            .map(|t| (if ccw { t } else { 1.0 - t }) * TAU)
            .filter(|&travel| travel > 1e-6)
            .min_by(f64::total_cmp)?;
        let end_angle = if ccw {
            terminal_angle + travel
        } else {
            terminal_angle - travel
        };
        let point = [
            cx + arc.radius * end_angle.cos(),
            cy + arc.radius * end_angle.sin(),
        ];
        // A bulge encodes a sweep shorter than one full revolution. Do not
        // manufacture an invalid/infinite bulge when the next crossing would
        // require a full circle or more.
        let new_sweep = arc.sweep.abs() + travel;
        if new_sweep >= TAU - 1e-6 {
            return None;
        }
        let mut new_poly = poly.clone();
        new_poly.common.handle = Handle::NULL;
        let new_bulge = (new_sweep * 0.25).tan() * sign;
        if extend_end {
            let vertex = new_poly.vertices.last_mut()?;
            vertex.location.x = point[0];
            vertex.location.y = point[1];
            new_poly.vertices[n - 2].bulge = new_bulge;
        } else {
            let vertex = new_poly.vertices.first_mut()?;
            vertex.location.x = point[0];
            vertex.location.y = point[1];
            new_poly.vertices[0].bulge = new_bulge;
        }
        return Some(EntityType::LwPolyline(new_poly));
    }

    // Extract the terminal straight segment as a virtual line.
    let (ax, ay, bx, by) = if extend_end {
        (
            prev.location.x,
            prev.location.y,
            last.location.x,
            last.location.y,
        )
    } else {
        (
            second.location.x,
            second.location.y,
            first.location.x,
            first.location.y,
        )
    };

    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-12 {
        return None;
    }

    let best_t = extension_hit([ax, ay], [bx, by], poly.common.handle, geos, true)?;

    let new_x = ax + best_t * dx;
    let new_y = ay + best_t * dy;
    let mut new_poly = poly.clone();
    new_poly.common.handle = Handle::NULL;
    if extend_end {
        let last_v = new_poly.vertices.last_mut()?;
        last_v.location.x = new_x;
        last_v.location.y = new_y;
    } else {
        let first_v = new_poly.vertices.first_mut()?;
        first_v.location.x = new_x;
        first_v.location.y = new_y;
    }
    Some(EntityType::LwPolyline(new_poly))
}

/// Extend a Line to the nearest boundary on the extended side.
/// t_click < 0.5 → extend start (look for t < 0); t_click ≥ 0.5 → extend end (t > 1).

pub fn extend_line(orig: &LineEnt, t_click: f64, geos: &[Geo]) -> Option<EntityType> {
    let ax = orig.start.x;
    let ay = orig.start.y;
    let bx = orig.end.x;
    let by = orig.end.y;
    let (dx, dy) = (bx - ax, by - ay);
    let extend_end = t_click >= 0.5;
    let best_t = extension_hit([ax, ay], [bx, by], orig.common.handle, geos, extend_end)?;

    let mut line = orig.clone();
    line.common.handle = Handle::NULL;
    let new_x = ax + best_t * dx;
    let new_y = ay + best_t * dy;
    // Further along the same slope.
    let new_z = orig.start.z + best_t * (orig.end.z - orig.start.z);
    let tip = Vector3::new(new_x, new_y, new_z);
    if extend_end {
        line.end = tip;
    } else {
        line.start = tip;
    }
    Some(EntityType::Line(line))
}

/// Trim a Ray entity.
///
/// The parameter is the ray's own: `t = 0` at the base and advancing by one
/// `direction` per unit, unbounded above. A surviving piece that reaches
/// infinity stays a Ray; one with two ends becomes a Line.

pub fn trim_ray(orig: &RayEnt, ts: &[f64], t_click: f64) -> Vec<EntityType> {
    let curve = ray_curve(orig);
    trim_intervals(&curve, ts, t_click)
        .into_iter()
        .filter_map(|span| ray_span(orig, span))
        .collect()
}

/// The part of a ray between two of its parameters; the end may be infinite.
pub fn ray_span(orig: &RayEnt, (ta, tb): (f64, f64)) -> Option<EntityType> {
    let bx = orig.base_point.x;
    let by = orig.base_point.y;
    let bz = orig.base_point.z;
    let dx = orig.direction.x;
    let dy = orig.direction.y;
    let dz = orig.direction.z;
    let pt = |t: f64| [bx + t * dx, by + t * dy, bz + t * dz];

    let pa = pt(ta);
    let pb = pt(tb);
    if tb.is_finite() && (pb[0] - pa[0]).hypot(pb[1] - pa[1]) < 1e-6 {
        return None;
    }

    if tb.is_infinite() {
        // Still extends to infinity → remains a Ray with new base
        let r = RayEnt::new(Vector3::new(pa[0], pa[1], pa[2]), Vector3::new(dx, dy, dz));
        let mut r = r;
        r.common = orig.common.clone();
        r.common.handle = Handle::NULL;
        Some(EntityType::Ray(r))
    } else {
        // Finite segment → Line
        let mut l = LineEnt {
            common: orig.common.clone(),
            ..LineEnt::new()
        };
        l.common.handle = Handle::NULL;
        l.start = Vector3::new(pa[0], pa[1], pa[2]);
        l.end = Vector3::new(pb[0], pb[1], pb[2]);
        Some(EntityType::Line(l))
    }
}

/// Trim an XLine entity.
///
/// The parameter is the line's own: `t = 0` at the base point, advancing by
/// one `direction` per unit and running both ways without limit. A surviving
/// piece keeps whichever ends reach infinity — both, and it is still an XLine;
/// one, and it is a Ray; neither, and it is a Line.

pub fn trim_xline(orig: &XLineEnt, ts: &[f64], t_click: f64) -> Vec<EntityType> {
    let curve = xline_curve(orig);
    trim_intervals(&curve, ts, t_click)
        .into_iter()
        .filter_map(|span| xline_span(orig, span))
        .collect()
}

/// The part of a construction line between two of its parameters; either end
/// may be infinite.
pub fn xline_span(orig: &XLineEnt, (ta, tb): (f64, f64)) -> Option<EntityType> {
    let bx = orig.base_point.x;
    let by = orig.base_point.y;
    let bz = orig.base_point.z;
    let dx = orig.direction.x;
    let dy = orig.direction.y;
    let dz = orig.direction.z;
    let pt = |t: f64| [bx + t * dx, by + t * dy, bz + t * dz];

    let pa = pt(ta);
    let pb = pt(tb);
    let ext_neg = ta.is_infinite();
    let ext_pos = tb.is_infinite();

    match (ext_neg, ext_pos) {
        (true, true) => {
            // Whole XLine survived (shouldn't happen after a real trim)
            let mut x = orig.clone();
            x.common.handle = Handle::NULL;
            Some(EntityType::XLine(x))
        }
        (true, false) => {
            // Extends toward -infinity: Ray at pb pointing in -dir
            let r = RayEnt::new(
                Vector3::new(pb[0], pb[1], pb[2]),
                Vector3::new(-dx, -dy, -dz),
            );
            let mut r = r;
            r.common = orig.common.clone();
            r.common.handle = Handle::NULL;
            Some(EntityType::Ray(r))
        }
        (false, true) => {
            // Extends toward +infinity: Ray at pa pointing in +dir
            let r =
                RayEnt::new(Vector3::new(pa[0], pa[1], pa[2]), Vector3::new(dx, dy, dz));
            let mut r = r;
            r.common = orig.common.clone();
            r.common.handle = Handle::NULL;
            Some(EntityType::Ray(r))
        }
        (false, false) => {
            // Finite segment
            let mut l = LineEnt {
                common: orig.common.clone(),
                ..LineEnt::new()
            };
            l.common.handle = Handle::NULL;
            l.start = Vector3::new(pa[0], pa[1], pa[2]);
            l.end = Vector3::new(pb[0], pb[1], pb[2]);
            Some(EntityType::Line(l))
        }
    }
}

// ── Dimensions ────────────────────────────────────────────────────────────

/// The measured span of a linear or aligned dimension on its dimension
/// line, from the first extension line to the second, with the unit
/// direction it measures along. Other dimension kinds have none.
fn dimension_span(
    dimension: &document::entities::Dimension,
) -> Option<([f64; 2], [f64; 2], [f64; 2])> {
    use document::entities::Dimension;
    let (first, second, on_line, direction) = match dimension {
        Dimension::Linear(d) => (
            d.first_point,
            d.second_point,
            d.definition_point,
            [d.rotation.cos(), d.rotation.sin()],
        ),
        Dimension::Aligned(d) => {
            let dx = d.second_point.x - d.first_point.x;
            let dy = d.second_point.y - d.first_point.y;
            let length = dx.hypot(dy);
            if length < 1e-12 {
                return None;
            }
            (
                d.first_point,
                d.second_point,
                d.definition_point,
                [dx / length, dy / length],
            )
        }
        _ => return None,
    };
    let on_dimension_line = |p: Vector3| {
        let along = (p.x - on_line.x) * direction[0] + (p.y - on_line.y) * direction[1];
        [on_line.x + along * direction[0], on_line.y + along * direction[1]]
    };
    let (a, b) = (on_dimension_line(first), on_dimension_line(second));
    ((b[0] - a[0]).hypot(b[1] - a[1]) > 1e-9).then_some((a, b, direction))
}

/// `dimension` with its extension lines moved along the measurement by
/// `start` (first) and `end` (second) — how TRIM and EXTEND shorten or
/// lengthen it to a boundary; `None` when neither moves.
fn shifted_dimension(
    dimension: &document::entities::Dimension,
    direction: [f64; 2],
    start: f64,
    end: f64,
) -> Option<EntityType> {
    use document::entities::Dimension;
    if start.abs() < 1e-9 && end.abs() < 1e-9 {
        return None;
    }
    let shift = |p: &mut Vector3, by: f64| {
        p.x += direction[0] * by;
        p.y += direction[1] * by;
    };
    let mut dimension = dimension.clone();
    match &mut dimension {
        Dimension::Linear(d) => {
            shift(&mut d.first_point, start);
            shift(&mut d.second_point, end);
            // The dimension line point sits on the second extension line.
            shift(&mut d.definition_point, end);
            d.base.definition_point = d.definition_point;
        }
        Dimension::Aligned(d) => {
            shift(&mut d.first_point, start);
            shift(&mut d.second_point, end);
            shift(&mut d.definition_point, end);
            d.base.definition_point = d.definition_point;
        }
        _ => return None,
    }
    let measurement = dimension.stored_measurement();
    let base = dimension.base_mut();
    base.common.handle = Handle::NULL;
    // Text at its default place is placed again by the style (#3434):
    // shifting the zero "automatic" point left it off the dimension.
    crate::entities::dimension::reset_automatic_text_position(base);
    base.actual_measurement = measurement;
    Some(EntityType::Dimension(Box::new(dimension)))
}

/// TRIM on a linear or aligned dimension: the extension line on the picked
/// side moves to the nearest cutting edge across the dimension line. A pick
/// between two cuts would split it, which a dimension cannot be.
fn trim_dimension(
    dimension: &document::entities::Dimension,
    handle: Handle,
    geos: &[Geo],
    px: f64,
    py: f64,
) -> Option<EntityType> {
    let (a, b, direction) = dimension_span(dimension)?;
    let ts = line_seg_ts(a[0], a[1], b[0], b[1], handle, geos);
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    let t_click =
        ((px - a[0]) * (b[0] - a[0]) + (py - a[1]) * (b[1] - a[1])) / (length * length);
    let below = ts
        .iter()
        .copied()
        .filter(|t| *t < t_click)
        .max_by(f64::total_cmp);
    let above = ts
        .iter()
        .copied()
        .filter(|t| *t > t_click)
        .min_by(f64::total_cmp);
    // The measured direction may run from the second point to the first.
    let sign = if (b[0] - a[0]) * direction[0] + (b[1] - a[1]) * direction[1] >= 0.0 {
        1.0
    } else {
        -1.0
    };
    match (below, above) {
        (None, Some(cut)) => shifted_dimension(dimension, direction, sign * cut * length, 0.0),
        (Some(cut), None) => {
            shifted_dimension(dimension, direction, 0.0, sign * (cut - 1.0) * length)
        }
        _ => None,
    }
}

/// EXTEND on a linear or aligned dimension: the extension line on the
/// picked end moves out to the first boundary the dimension line meets.
fn extend_dimension(
    dimension: &document::entities::Dimension,
    handle: Handle,
    geos: &[Geo],
    px: f64,
    py: f64,
) -> Option<EntityType> {
    let (a, b, direction) = dimension_span(dimension)?;
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    let t_click =
        ((px - a[0]) * (b[0] - a[0]) + (py - a[1]) * (b[1] - a[1])) / (length * length);
    let extend_end = t_click >= 0.5;
    let t = extension_hit(a, b, handle, geos, extend_end)?;
    let sign = if (b[0] - a[0]) * direction[0] + (b[1] - a[1]) * direction[1] >= 0.0 {
        1.0
    } else {
        -1.0
    };
    if extend_end {
        shifted_dimension(dimension, direction, 0.0, sign * (t - 1.0) * length)
    } else {
        shifted_dimension(dimension, direction, sign * t * length, 0.0)
    }
}

// ── Point-generation helpers ──────────────────────────────────────────────

pub fn pick_trim_at(
    all: &[EntityType],
    geos: &[Geo],
    handle: Handle,
    px: f64,
    py: f64,
) -> Option<Vec<EntityType>> {
    let entity = all.iter().find(|e| e.common().handle == handle);
    let result: Option<Vec<EntityType>> = match entity {
        Some(EntityType::Line(l)) => {
            let ax = l.start.x;
            let ay = l.start.y;
            let bx = l.end.x;
            let by = l.end.y;
            let ts = line_seg_ts(ax, ay, bx, by, handle, geos);
            if ts.is_empty() {
                return None;
            }
            let dx = bx - ax;
            let dy = by - ay;
            let len2 = dx * dx + dy * dy;
            let t_click = if len2 > 1e-12 {
                ((px - ax) * dx + (py - ay) * dy) / len2
            } else {
                0.5
            };
            Some(trim_line(l, &ts, t_click))
        }
        Some(EntityType::Arc(a)) => {
            let cx = a.center.x;
            let cy = a.center.y;
            let a0 = a.start_angle;
            let a1 = a.end_angle;
            let ts = arc_seg_ts(cx, cy, a.radius, a0, a1, handle, geos);
            if ts.is_empty() {
                return None;
            }
            let click_angle = (py - cy).atan2(px - cx);
            let t_click = arc_t(click_angle, a0, a1);
            Some(trim_arc(a, &ts, t_click))
        }
        Some(EntityType::Circle(c)) => {
            let cx = c.center.x;
            let cy = c.center.y;
            let ts = arc_seg_ts(cx, cy, c.radius, 0.0, TAU, handle, geos);
            if ts.len() < 2 {
                return None;
            }
            let click_angle = (py - cy).atan2(px - cx);
            let t_click = arc_t(click_angle, 0.0, TAU);
            let survivors = trim_circle(c, &ts, t_click);
            if survivors.is_empty() {
                return None;
            }
            Some(survivors)
        }
        Some(EntityType::Ray(r)) => {
            let curve = ray_curve(r);
            let ts = cut_params(&curve, handle, geos);
            if ts.is_empty() {
                return None;
            }
            let t_click = curve.parameter_at([px, py]);
            Some(trim_ray(r, &ts, t_click))
        }
        Some(EntityType::XLine(x)) => {
            let curve = xline_curve(x);
            let ts = cut_params(&curve, handle, geos);
            if ts.is_empty() {
                return None;
            }
            let t_click = curve.parameter_at([px, py]);
            Some(trim_xline(x, &ts, t_click))
        }
        Some(EntityType::Ellipse(e)) => {
            let a = (e.major_axis.x.powi(2) + e.major_axis.y.powi(2)).sqrt();
            if a < 1e-9 {
                return None;
            }
            let b = a * e.minor_axis_ratio;
            if b < 1e-9 {
                return None;
            }
            let (nx, ny) = (e.major_axis.x / a, e.major_axis.y / a);
            let t0 = e.start_parameter;
            let mut t1 = e.end_parameter;
            if t1 <= t0 {
                t1 += TAU;
            }
            let ts = ellipse_seg_ts(e.center.x, e.center.y, a, b, nx, ny, t0, t1, handle, geos);
            if ts.is_empty() {
                return None;
            }
            // t_click: project mouse onto ellipse local param
            let rx = px - e.center.x;
            let ry = py - e.center.y;
            let xl = rx * nx + ry * ny;
            let yl = -rx * ny + ry * nx;
            let t_ell = ellipse_closest_parameter(a, b, xl, yl);
            let t_click = arc_t(t_ell, t0, t1);
            Some(trim_ellipse(e, &ts, t_click))
        }
        Some(EntityType::Spline(s)) => {
            let ts = spline_seg_ts(s, handle, geos);
            if ts.is_empty() {
                return None;
            }
            let t_click = spline_nearest_t(s, px, py)
                .and_then(|t_actual| {
                    let (t0, t1) = spline_range(s)?;
                    Some(t_to_rel(t_actual, t0, t1))
                })
                .unwrap_or(0.5);
            let pieces = trim_spline(s, &ts, t_click);
            if pieces.is_empty() && is_closed_spline(s) {
                return None;
            }
            Some(pieces)
        }
        Some(EntityType::LwPolyline(p)) => trim_lwpolyline(p, px, py, geos),
        Some(EntityType::Polyline3D(p)) => trim_polyline3d(p, px, py, geos, false),
        Some(EntityType::MLine(m)) => {
            super::super::mledit::trim_mline_at(m, DVec3::new(px, py, 0.0), |a, b| {
                line_seg_ts(a.x, a.y, b.x, b.y, handle, geos)
            })
            .map(|trimmed| vec![EntityType::MLine(Box::new(trimmed))])
        }
        Some(EntityType::Hatch(hatch)) => trim_hatch_at(hatch, geos, px, py)
            .map(|result| vec![EntityType::Hatch(Box::new(result))]),
        Some(EntityType::Dimension(dimension)) => {
            trim_dimension(dimension, handle, geos, px, py).map(|trimmed| vec![trimmed])
        }
        _ => None,
    };
    result
}

/// Quick-mode trim also removes a valid line, or the clicked segment of a
/// polyline, when it has no boundary intersections. Standard mode continues to treat that pick as a no-op.

/// Quick-mode trim at a click/crossing point: the surviving pieces, or `None`
/// when the pick doesn't intersect any boundary (or the type is unsupported).
pub fn quick_trim_at(
    all: &[EntityType],
    geos: &[Geo],
    handle: Handle,
    px: f64,
    py: f64,
) -> Option<Vec<EntityType>> {
    if let Some(EntityType::Line(line)) = all.iter().find(|e| e.common().handle == handle) {
        let dx = line.end.x - line.start.x;
        let dy = line.end.y - line.start.y;
        if dx.hypot(dy) > 1e-9
            && line_seg_ts(
                line.start.x,
                line.start.y,
                line.end.x,
                line.end.y,
                handle,
                geos,
            )
            .is_empty()
        {
            return Some(Vec::new());
        }
    }
    if let Some(EntityType::LwPolyline(poly)) = all.iter().find(|e| e.common().handle == handle) {
        return quick_trim_lwpolyline(poly, px, py, &lwpoly_cut_params(poly, geos));
    }
    if let Some(EntityType::Polyline3D(poly)) = all.iter().find(|e| e.common().handle == handle) {
        return trim_polyline3d(poly, px, py, geos, true);
    }
    pick_trim_at(all, geos, handle, px, py)
}

/// Quick-mode extend at a click/crossing point: the lengthened entity, or
/// `None` when no boundary lies beyond that end (or the type is unsupported).

pub fn pick_extend_at(
    all: &[EntityType],
    geos: &[Geo],
    handle: Handle,
    px: f64,
    py: f64,
) -> Option<EntityType> {
    let entity = all.iter().find(|e| e.common().handle == handle);
    let result: Option<EntityType> = match entity {
        Some(EntityType::Line(l)) => {
            let ax = l.start.x;
            let ay = l.start.y;
            let bx = l.end.x;
            let by = l.end.y;
            let dx = bx - ax;
            let dy = by - ay;
            let len2 = dx * dx + dy * dy;
            let t_click = if len2 > 1e-12 {
                ((px - ax) * dx + (py - ay) * dy) / len2
            } else {
                0.5
            };
            extend_line(l, t_click, geos)
        }
        Some(EntityType::Arc(a)) => {
            let ang = (py - a.center.y).atan2(px - a.center.x);
            let t_click = arc_t(ang, a.start_angle, a.end_angle);
            extend_arc(a, t_click, geos)
        }
        Some(EntityType::Ellipse(e)) => {
            let t0 = e.start_parameter;
            let mut t1 = e.end_parameter;
            if t1 <= t0 {
                t1 += TAU;
            }
            let span = t1 - t0;
            let a = (e.major_axis.x.powi(2) + e.major_axis.y.powi(2)).sqrt();
            if a < 1e-9 {
                return None;
            }
            let b = a * e.minor_axis_ratio;
            if b < 1e-9 {
                return None;
            }
            let (nx, ny) = (e.major_axis.x / a, e.major_axis.y / a);
            let rx = px - e.center.x;
            let ry = py - e.center.y;
            let xl = rx * nx + ry * ny;
            let yl = -rx * ny + ry * nx;
            let t_ell = ellipse_closest_parameter(a, b, xl, yl);
            let t_click = arc_t(t_ell, t0, t1);
            let _ = span;
            extend_ellipse(e, t_click, geos)
        }
        Some(EntityType::LwPolyline(p)) => extend_lwpoly(p, px, py, geos),
        Some(EntityType::Polyline3D(p)) => extend_polyline3d(p, px, py, geos),
        Some(EntityType::Spline(s)) => {
            let t_click = spline_nearest_t(s, px, py)
                .and_then(|t_actual| {
                    let (t0, t1) = spline_range(s)?;
                    Some(t_to_rel(t_actual, t0, t1))
                })
                .unwrap_or(0.5);
            extend_spline(s, t_click, geos)
        }
        Some(EntityType::Dimension(dimension)) => extend_dimension(dimension, handle, geos, px, py),
        _ => None,
    };
    result
}
