use document::entities::Spline;
use ocs_geom::geom2d::Curve as KernelCurve;
use ocs_geom::geom2d::{NurbsCurve as Nurbs2, Parameterization as Param2};
use ocs_geom::space::{NurbsCurve3, Parameterization};

use crate::entities::common::{
    dropdown_grip, edit_prop as edit, edit_scalar_prop as edit_scalar, parse_prop, ro_prop as ro,
    round_grip, square_grip, PropKind,
};
use crate::entities::traits::RenderConvertible;
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::t;

pub fn uses_fit_method(spline: &Spline) -> bool {
    let degree = spline.degree.max(1) as usize;
    !spline.fit_points.is_empty() && spline.control_points.len() <= degree
}

pub fn shows_fit_points(spline: &Spline) -> bool {
    !spline.fit_points.is_empty() && (!spline.cv_frame_visible || spline.flags.periodic)
}

pub fn shows_control_vertices(spline: &Spline) -> bool {
    !shows_fit_points(spline)
        && !(uses_fit_method(spline) && spline.flags.periodic)
        && control_vertices(spline).len() >= 2
}

pub fn fit_nurbs3(spline: &Spline) -> Option<NurbsCurve3> {
    if !uses_fit_method(spline) {
        return None;
    }
    let mut points: Vec<_> = spline
        .fit_points
        .iter()
        .map(|point| [point.x, point.y, point.z])
        .collect();
    let parameterization = match spline.knot_parameterization {
        1 => Parameterization::Centripetal,
        2 => Parameterization::Uniform,
        _ => Parameterization::Chord,
    };
    if spline.flags.periodic {
        return NurbsCurve3::interpolate_periodic(&points, parameterization);
    }
    if spline.flags.closed && points.first() != points.last() {
        if let Some(first) = points.first().copied() {
            points.push(first);
        }
    }
    let tangent = |value: document::types::Vector3| {
        let value = [value.x, value.y, value.z];
        (value
            .iter()
            .map(|component| component * component)
            .sum::<f64>()
            > 1e-18)
            .then_some(value)
    };
    // A fit tolerance lets the curve pass near the fit points rather than
    // through them: the interpolant with every knot removed that keeps it
    // within the tolerance.
    NurbsCurve3::fit_within(
        &points,
        tangent(spline.begin_tangent),
        tangent(spline.end_tangent),
        parameterization,
        spline.fit_tolerance,
    )
}

pub fn nurbs3(spline: &Spline) -> Option<NurbsCurve3> {
    let curve = if uses_fit_method(spline) {
        fit_nurbs3(spline)?
    } else {
        let degree = usize::try_from(spline.degree).ok()?;
        let (points, knots, weights) = unwrapped_periodic(spline).unwrap_or_else(|| {
            let weights = if spline.weights.is_empty() {
                vec![1.0; spline.control_points.len()]
            } else {
                spline.weights.clone()
            };
            let points = spline
                .control_points
                .iter()
                .map(|point| [point.x, point.y, point.z])
                .collect();
            (points, spline.knots.clone(), weights)
        });
        NurbsCurve3::new_strict(degree, points, knots, weights)?
    };
    Some(curve.with_periodicity(spline.flags.closed || spline.flags.periodic))
}

/// The control points, knots and weights of a NURBS.
pub type NurbsParts = (Vec<[f64; 3]>, Vec<f64>, Vec<f64>);

/// A periodic spline as a DWG keeps it, one period: `n` control points and
/// `n + 1` knots. Returns the same curve as a plain NURBS: the first
/// `degree` points repeat at the end and the knots run one period further
/// on both sides. `None` for every other spline.
pub fn unwrapped_periodic(spline: &Spline) -> Option<NurbsParts> {
    let degree = usize::try_from(spline.degree).ok()?;
    let n = spline.control_points.len();
    let knots = &spline.knots;
    if !spline.flags.periodic || degree == 0 || n < degree || knots.len() != n + 1 {
        return None;
    }
    let period = knots[n] - knots[0];
    if !period.is_finite() || period <= 0.0 {
        return None;
    }
    let weight = |i: usize| spline.weights.get(i % n).copied().unwrap_or(1.0);
    let points = (0..n + degree)
        .map(|i| {
            let point = spline.control_points[i % n];
            [point.x, point.y, point.z]
        })
        .collect();
    let knots = (0..degree)
        .map(|j| knots[n - degree + j] - period)
        .chain(knots.iter().copied())
        .chain((1..=degree).map(|j| knots[j] + period))
        .collect();
    let weights = (0..n + degree).map(weight).collect();
    Some((points, knots, weights))
}

/// The same curve with clamped ends: the domain ends are inserted until each
/// has multiplicity `degree` (Boehm), and the knots and control points
/// outside the domain are dropped. `None` when the input is not a valid
/// NURBS of `degree`.
fn clamped(
    degree: usize,
    points: Vec<[f64; 3]>,
    knots: Vec<f64>,
    weights: Vec<f64>,
) -> Option<NurbsParts> {
    let n = points.len();
    if degree == 0 || n <= degree || weights.len() != n || knots.len() != n + degree + 1 {
        return None;
    }
    if !knots.iter().all(|k| k.is_finite())
        || !knots.windows(2).all(|w| w[0] <= w[1])
        || !weights.iter().all(|w| w.is_finite() && *w > 0.0)
        || !points.iter().flatten().all(|c| c.is_finite())
    {
        return None;
    }
    let mut knots = knots;
    let mut control: Vec<[f64; 4]> = points
        .iter()
        .zip(&weights)
        .map(|(p, w)| [p[0] * w, p[1] * w, p[2] * w, *w])
        .collect();
    let (start, end) = (knots[degree], knots[n]);
    if end.is_nan() || start.is_nan() || end <= start {
        return None;
    }
    let insert = |knots: &mut Vec<f64>, control: &mut Vec<[f64; 4]>, u: f64| {
        let last = control.len().checked_sub(1)?;
        let span = (degree..=last).rev().find(|&k| knots[k] <= u)?;
        let mut updated = control[..=span - degree].to_vec();
        for i in span - degree + 1..=span {
            let width = knots[i + degree] - knots[i];
            let alpha = if width.abs() < 1e-15 {
                0.0
            } else {
                (u - knots[i]) / width
            };
            updated.push(std::array::from_fn(|a| {
                control[i - 1][a] * (1.0 - alpha) + control[i][a] * alpha
            }));
        }
        updated.extend_from_slice(&control[span..]);
        knots.insert(span + 1, u);
        *control = updated;
        Some(())
    };
    for u in [start, end] {
        for _ in 0..degree {
            if knots.iter().filter(|&&k| k == u).count() >= degree {
                break;
            }
            insert(&mut knots, &mut control, u)?;
        }
    }
    let first = knots.iter().position(|&k| k == start)?;
    let last = knots.iter().rposition(|&k| k == end)?;
    if first > last {
        return None;
    }
    let start_idx = first.checked_sub(1)?;
    let knots: Vec<f64> = std::iter::once(start)
        .chain(knots[first..=last].iter().copied())
        .chain(std::iter::once(end))
        .collect();
    let count = knots.len().checked_sub(degree + 1)?;
    let end_idx = start_idx.checked_add(count)?;
    let control = control.get(start_idx..end_idx)?;
    let points = control
        .iter()
        .map(|c| [c[0] / c[3], c[1] / c[3], c[2] / c[3]])
        .collect();
    let weights = control.iter().map(|c| c[3]).collect();
    Some((points, knots, weights))
}

/// DXF readers take a SPLINE's NURBS data as its shape. A DWG keeps only the
/// fit data of a fit-method spline and one period of a periodic spline, so
/// give each such spline in `doc` its full NURBS before a DXF write. The fit
/// data and flags stay; only control points, knots and weights are added.
pub fn complete_nurbs_for_dxf(doc: &mut document::Document) {
    for entity in doc.entities_mut() {
        let document::EntityType::Spline(spline) = entity else {
            continue;
        };
        let curve = if uses_fit_method(spline) {
            fit_nurbs3(spline)
        } else if let Some((points, knots, weights)) = unwrapped_periodic(spline) {
            // Readers apply their own wrap to an unclamped periodic form and
            // draw an extra tail; the clamped equivalent reads the same
            // everywhere (document#149).
            let degree = spline.degree.max(0) as usize;
            clamped(degree, points, knots, weights).and_then(|(points, knots, weights)| {
                NurbsCurve3::new_strict(degree, points, knots, weights)
            })
        } else {
            None
        };
        let Some(curve) = curve else {
            continue;
        };
        spline.degree = curve.degree() as i32;
        spline.knots = curve.knots().to_vec();
        spline.control_points = curve
            .control_points()
            .iter()
            .map(|point| document::types::Vector3::new(point[0], point[1], point[2]))
            .collect();
        spline.weights = curve.weights().to_vec();
    }
}

/// NURBS knot locations on a control-point spline, evaluated on its own
/// curve: distinct interior knot values (the clamped ends already snap as
/// endpoints). Fit-method splines invent their knots at the fit nodes, which
/// already snap as endpoints, so they contribute nothing — re-offering them
/// would double every marker.
pub fn spline_knot_points(spline: &Spline) -> Vec<glam::DVec3> {
    const MAX_KNOT_SNAPS: usize = 1024;
    if uses_fit_method(spline) {
        return Vec::new();
    }
    let Some(curve) = nurbs3(spline) else {
        return Vec::new();
    };
    let (from, to) = curve.domain();
    if !(from.is_finite() && to.is_finite()) || to <= from {
        return Vec::new();
    }
    let span = to - from;
    let mut knots: Vec<f64> = curve
        .knots()
        .iter()
        .copied()
        .filter(|k| k.is_finite() && *k > from + span * 1e-9 && *k < to - span * 1e-9)
        .collect();
    knots.sort_by(f64::total_cmp);
    knots.dedup();
    if knots.len() > MAX_KNOT_SNAPS {
        let step = knots.len().div_ceil(MAX_KNOT_SNAPS);
        knots = knots.into_iter().step_by(step).collect();
    }
    knots
        .into_iter()
        .map(|k| glam::DVec3::from_array(curve.point_at_knot(k)))
        .filter(|p| p.is_finite())
        .collect()
}

pub fn replace_with_nurbs(spline: &mut Spline, curve: &NurbsCurve3) {
    let mut fit_points = spline.fit_points.clone();
    spline.degree = curve.degree() as i32;
    spline.knots = curve.knots().to_vec();
    spline.control_points = curve
        .control_points()
        .iter()
        .map(|point| document::types::Vector3::new(point[0], point[1], point[2]))
        .collect();
    spline.weights = curve.weights().to_vec();
    if !fit_points.is_empty() {
        if let (Some(first), Some(point)) = (fit_points.first_mut(), spline.control_points.first())
        {
            *first = *point;
        }
        if let (Some(last), Some(point)) = (fit_points.last_mut(), spline.control_points.last()) {
            *last = *point;
        }
    }
    spline.fit_points = fit_points;
    spline.begin_tangent = document::types::Vector3::ZERO;
    spline.end_tangent = document::types::Vector3::ZERO;
    spline.flags.rational = spline
        .weights
        .windows(2)
        .any(|pair| (pair[0] - pair[1]).abs() > 1e-12);
    spline.flags.closed = false;
    spline.flags.periodic = false;
    spline.dwg_flags1 &= !1;
    spline.dxf_flags &= !(32 | 1024);
}

/// Conservative world bounds of a fit-method spline. Fit points are interpolation
/// constraints, not control-hull vertices, so their box can exclude the curve.
/// The shared kernel reconstructs the same spatial interpolation used by the
/// curve consumers, then its control hull bounds every point of that curve.
pub fn fit_geometry_bounds(spline: &Spline) -> Option<ocs_solid::geometry::Aabb> {
    let curve = fit_nurbs3(spline)?;
    ocs_solid::geometry::Aabb::around(curve.control_points().iter().copied())
}
fn to_render(spl: &Spline) -> RenderEntity {
    let n = spl.control_points.len();
    if n < 2 {
        // A fit-point spline (DWG scenario 2 / R2013+) stores only the points
        // the curve passes through — no control points or knots. Interpolate a
        // smooth Catmull-Rom curve through them and hand it back as a dense
        // polyline so it still draws.
        if spl.fit_points.len() >= 2 {
            // Drawn from the same interpolation TRIM and snap use, so that
            // what is on screen is the curve those commands cut. The two had
            // parted: this drew a C² cubic solved here (or a Catmull-Rom for a
            // closed spline), while the kernel interpolated its own — near
            // enough to look right and far enough apart that a trim landed
            // beside the line it was aimed at.
            let planar = crate::entities::curve::spline_curve(spl);
            let pts = match &planar {
                Some(curve) => crate::entities::curve::curve_points(curve),
                // A fit spline through points in space is not a planar curve,
                // so the kernel has nothing to say about it and the solve
                // here remains the only description of its shape.
                None if spl.flags.periodic => periodic_fit_spline_polyline(spl),
                None if spl.fit_tolerance > 0.0 => fit_nurbs3(spl)
                    .map(|curve| curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE))
                    .unwrap_or_else(|| fit_spline_polyline(spl)),
                None if spl.flags.closed => catmull_rom_polyline(&spl.fit_points, true),
                None => fit_spline_polyline(spl),
            };
            let snap = planar
                .as_ref()
                .map(crate::entities::curve::snap_from)
                .unwrap_or_default();
            // Fit points are on the curve, so they stay on offer as ends in
            // their own right — but never through `key_vertices`, whose
            // consecutive entries the snap engine joins and offers the middle
            // of. The chord between two fit points of a curvy spline does not
            // run along it.
            let mut snap_pts = snap.snap_pts;
            snap_pts.extend(spl.fit_points.iter().map(|p| {
                (
                    glam::DVec3::new(p.x, p.y, p.z),
                    crate::display::wire_model::SnapHint::Endpoint,
                )
            }));
            snap_pts.extend(
                spline_knot_points(spl)
                    .into_iter()
                    .map(|p| (p, crate::display::wire_model::SnapHint::Knot)),
            );
            let key_vertices = if planar.is_some() {
                Vec::new()
            } else {
                spl.fit_points.iter().map(|p| [p.x, p.y, p.z]).collect()
            };
            return RenderEntity {
                pick_tris: Vec::new(),
                object: RenderObject::Lines(pts),
                snap_pts,
                tangent_geoms: vec![],
                key_vertices,
                fill_tris: vec![],
            };
        }
        return RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(Vec::new()),
            snap_pts: vec![],
            tangent_geoms: vec![],
            key_vertices: vec![],
            fill_tris: vec![],
        };
    }

    // Snap sources from the spline's own curve. A spline is not a chain of
    // straight segments, so nothing goes in `key_vertices`: consecutive
    // entries there are joined and their midpoints offered, and the chord
    // between two fit points of a curvy spline does not run along it.
    //
    // Fit points are on the curve and stay on offer, as ends in their own
    // right. Control points are not on the curve and are dropped — snapping
    // to one put the cursor in empty space beside the geometry.
    let curve_snap = crate::entities::curve::spline_curve(spl)
        .map(|curve| crate::entities::curve::snap_from(&curve));
    let (snap_pts, key_vertices) = match curve_snap {
        Some(snap) => {
            let mut points = snap.snap_pts;
            if uses_fit_method(spl) {
                points.extend(spl.fit_points.iter().map(|p| {
                    (
                        glam::DVec3::new(p.x, p.y, p.z),
                        crate::display::wire_model::SnapHint::Endpoint,
                    )
                }));
            }
            points.extend(
                spline_knot_points(spl)
                    .into_iter()
                    .map(|p| (p, crate::display::wire_model::SnapHint::Knot)),
            );
            (points, Vec::new())
        }
        // A spline through points in space is not a planar curve, so the
        // kernel has nothing to say about it. Its stored points remain the
        // only thing to offer.
        None => {
            let source = if uses_fit_method(spl) {
                &spl.fit_points
            } else {
                &spl.control_points
            };
            (
                Vec::new(),
                source.iter().map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>(),
            )
        }
    };

    // Sampled through the spline's own curve — the same definition EXTRUDE
    // and REVOLVE read — and closed back onto its start when the flags say
    // it is periodic and the two ends do not already meet.
    let is_closed = spl.flags.closed || spl.flags.periodic;
    let mut points = crate::entities::curve::spline_curve(spl)
        .map(|planar| crate::entities::curve::curve_points(&planar))
        .unwrap_or_else(|| measurement_polyline(spl));
    if is_closed {
        if let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) {
            let gap = ((last[0] - first[0]).powi(2)
                + (last[1] - first[1]).powi(2)
                + (last[2] - first[2]).powi(2))
            .sqrt();
            if gap > 1e-6 {
                points.push(first);
            }
        }
    }
    let object = RenderObject::Lines(points);

    RenderEntity {
        pick_tris: Vec::new(),
        object,
        snap_pts,
        tangent_geoms: vec![],
        key_vertices,
        fill_tris: vec![],
    }
}

pub fn measurement_polyline(spl: &Spline) -> Vec<[f64; 3]> {
    if uses_fit_method(spl) {
        if spl.fit_points.len() < 2 {
            return spl.fit_points.iter().map(|p| [p.x, p.y, p.z]).collect();
        }
        return if spl.flags.periodic {
            periodic_fit_spline_polyline(spl)
        } else if spl.flags.closed {
            catmull_rom_polyline(&spl.fit_points, true)
        } else {
            fit_spline_polyline(spl)
        };
    }

    if let Some((points, knots, weights)) = unwrapped_periodic(spl) {
        if let Some(curve) = NurbsCurve3::new_strict(spl.degree as usize, points, knots, weights) {
            return curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE);
        }
    }

    let count = spl.control_points.len();
    if count < 2 {
        return spl.control_points.iter().map(|p| [p.x, p.y, p.z]).collect();
    }

    let degree = spl.degree.max(0) as usize;
    if degree == 0 || degree >= count {
        return spl.control_points.iter().map(|p| [p.x, p.y, p.z]).collect();
    }
    // The kernel's space curve holds rational and polynomial curves alike.
    let controls: Vec<[f64; 3]> = spl
        .control_points
        .iter()
        .map(|point| [point.x, point.y, point.z])
        .collect();
    let weights = (spl.weights.len() == count).then(|| {
        spl.weights
            .iter()
            .map(|weight| if weight.abs() < 1e-12 { 1.0 } else { *weight })
            .collect()
    });
    match NurbsCurve3::new(degree, controls, spl.knots.clone(), weights) {
        Some(curve) => curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE),
        None => spl.control_points.iter().map(|p| [p.x, p.y, p.z]).collect(),
    }
}

/// Sample a Catmull-Rom spline through `pts` into a dense polyline. The curve
/// passes through every input point; open ends use reflected phantom points so
/// they don't kink, closed curves wrap around.
fn catmull_rom_polyline(pts: &[document::types::Vector3], closed: bool) -> Vec<[f64; 3]> {
    let n = pts.len();
    if n < 2 {
        return pts.iter().map(|p| [p.x, p.y, p.z]).collect();
    }
    let get = |i: isize| -> [f64; 3] {
        let j = if closed {
            let m = n as isize;
            (((i % m) + m) % m) as usize
        } else {
            i.clamp(0, n as isize - 1) as usize
        };
        [pts[j].x, pts[j].y, pts[j].z]
    };
    let seg_count = if closed { n } else { n - 1 };
    let extent: Vec<[f64; 3]> = pts.iter().map(|p| [p.x, p.y, p.z]).collect();
    let deviation = ocs_geom::tessellation::spline_deviation(&extent);
    let mut out = Vec::new();
    for seg in 0..seg_count {
        let p1 = get(seg as isize);
        let p2 = get(seg as isize + 1);
        // Reflect at open ends so the tangent isn't pulled toward a clamped dup.
        let p0 = if !closed && seg == 0 {
            [
                2.0 * p1[0] - p2[0],
                2.0 * p1[1] - p2[1],
                2.0 * p1[2] - p2[2],
            ]
        } else {
            get(seg as isize - 1)
        };
        let p3 = if !closed && seg == seg_count - 1 {
            [
                2.0 * p2[0] - p1[0],
                2.0 * p2[1] - p1[1],
                2.0 * p2[2] - p1[2],
            ]
        } else {
            get(seg as isize + 2)
        };
        let point_at = |t: f64| {
            let (t2, t3) = (t * t, t * t * t);
            let mut q = [0.0f64; 3];
            for k in 0..3 {
                q[k] = 0.5
                    * (2.0 * p1[k]
                        + (-p0[k] + p2[k]) * t
                        + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                        + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3);
            }
            q
        };
        let tangent_at = |t: f64| {
            let mut q = [0.0; 3];
            for k in 0..3 {
                let a = -p0[k] + p2[k];
                let b = 2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k];
                let c = -p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k];
                q[k] = 0.5 * (a + 2.0 * b * t + 3.0 * c * t * t);
            }
            q
        };
        let sampled = ocs_geom::tessellation::sample_curve3_angle(
            point_at,
            tangent_at,
            ocs_geom::tessellation::DEFAULT_ANGLE,
            deviation,
        );
        out.extend(sampled.into_iter().skip(usize::from(seg > 0)));
    }
    out
}

/// Interpolate an open fit-point spline into a dense polyline: the C² cubic that
/// passes through every fit point, clamped to the stored start/end tangents when
/// present (natural end otherwise), so its ends follow the specified tangents
/// instead of the local slopes Catmull-Rom would use.
pub(crate) fn fit_spline_polyline(spl: &Spline) -> Vec<[f64; 3]> {
    let p: Vec<[f64; 3]> = spl.fit_points.iter().map(|q| [q.x, q.y, q.z]).collect();
    let n = p.len();
    if n < 2 {
        return p;
    }

    let Some((h, slopes)) = fit_spline_slopes(spl, &p) else {
        return p;
    };

    // Evaluate each segment as a cubic Hermite (dP/du = slope · h_i).
    let deviation = ocs_geom::tessellation::spline_deviation(&p);
    let mut out = Vec::new();
    for i in 0..n - 1 {
        let point_at = |u: f64| {
            let (u2, u3) = (u * u, u * u * u);
            let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
            let h10 = u3 - 2.0 * u2 + u;
            let h01 = -2.0 * u3 + 3.0 * u2;
            let h11 = u3 - u2;
            let mut q = [0.0f64; 3];
            for k in 0..3 {
                let m0 = slopes[k][i] * h[i];
                let m1 = slopes[k][i + 1] * h[i];
                q[k] = h00 * p[i][k] + h10 * m0 + h01 * p[i + 1][k] + h11 * m1;
            }
            q
        };
        let tangent_at = |u: f64| {
            let u2 = u * u;
            let (h00, h10, h01, h11) = (
                6.0 * u2 - 6.0 * u,
                3.0 * u2 - 4.0 * u + 1.0,
                -6.0 * u2 + 6.0 * u,
                3.0 * u2 - 2.0 * u,
            );
            let mut q = [0.0; 3];
            for k in 0..3 {
                let m0 = slopes[k][i] * h[i];
                let m1 = slopes[k][i + 1] * h[i];
                q[k] = h00 * p[i][k] + h10 * m0 + h01 * p[i + 1][k] + h11 * m1;
            }
            q
        };
        let sampled = ocs_geom::tessellation::sample_curve3_angle(
            point_at,
            tangent_at,
            ocs_geom::tessellation::DEFAULT_ANGLE,
            deviation,
        );
        out.extend(sampled.into_iter().skip(usize::from(i > 0)));
    }
    out
}

fn periodic_fit_spline_polyline(spl: &Spline) -> Vec<[f64; 3]> {
    let points: Vec<[f64; 3]> = spl
        .fit_points
        .iter()
        .map(|point| [point.x, point.y, point.z])
        .collect();
    let parameterization = match spl.knot_parameterization {
        2 => Parameterization::Uniform,
        1 => Parameterization::Centripetal,
        _ => Parameterization::Chord,
    };
    NurbsCurve3::interpolate_periodic(&points, parameterization)
        .map(|curve| curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE))
        .unwrap_or_else(|| catmull_rom_polyline(&spl.fit_points, true))
}

/// Slopes used by spatial fit interpolation.
fn fit_spline_slopes(spl: &Spline, p: &[[f64; 3]]) -> Option<(Vec<f64>, [Vec<f64>; 3])> {
    let n = p.len();
    if n < 2 {
        return None;
    }

    // Parameterise the fit points (unnormalised, so a unit end tangent — how the
    // tangents are stored — is a consistent dP/dt). Match the spline's knot
    // parameterisation: 2 = uniform, 1 = centripetal (√chord), else chord.
    let dist = |a: [f64; 3], b: [f64; 3]| {
        let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        (dx * dx + dy * dy + dz * dz).sqrt()
    };
    let mut t = vec![0.0f64; n];
    for i in 1..n {
        let d = dist(p[i - 1], p[i]).max(1e-9);
        let step = match spl.knot_parameterization {
            2 => 1.0,
            1 => d.sqrt(),
            _ => d,
        };
        t[i] = t[i - 1] + step;
    }
    let h: Vec<f64> = (0..n - 1).map(|i| (t[i + 1] - t[i]).max(1e-9)).collect();

    let nonzero = |v: &document::types::Vector3| v.x * v.x + v.y * v.y + v.z * v.z > 1e-18;
    let begin = nonzero(&spl.begin_tangent).then_some({
        [
            spl.begin_tangent.x,
            spl.begin_tangent.y,
            spl.begin_tangent.z,
        ]
    });
    let end = nonzero(&spl.end_tangent).then_some([
        spl.end_tangent.x,
        spl.end_tangent.y,
        spl.end_tangent.z,
    ]);

    // Solve for the knot slopes m_i = dP/dt per coordinate. The tridiagonal is
    // the C² continuity system; the end rows are the clamped tangent (m fixed)
    // or the natural condition (S'' = 0) when no tangent is stored.
    let mut slopes = [vec![0.0f64; n], vec![0.0f64; n], vec![0.0f64; n]];
    for k in 0..3 {
        let seg_slope = |i: usize| (p[i + 1][k] - p[i][k]) / h[i];
        let (mut a, mut b, mut c, mut d) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        match begin {
            Some(bt) => {
                b[0] = 1.0;
                d[0] = bt[k];
            }
            None => {
                b[0] = 2.0;
                c[0] = 1.0;
                d[0] = 3.0 * seg_slope(0);
            }
        }
        for i in 1..n - 1 {
            a[i] = h[i];
            b[i] = 2.0 * (h[i - 1] + h[i]);
            c[i] = h[i - 1];
            d[i] = 3.0 * (h[i] * seg_slope(i - 1) + h[i - 1] * seg_slope(i));
        }
        match end {
            Some(et) => {
                b[n - 1] = 1.0;
                d[n - 1] = et[k];
            }
            None => {
                a[n - 1] = 1.0;
                b[n - 1] = 2.0;
                d[n - 1] = 3.0 * seg_slope(n - 2);
            }
        }
        thomas_solve(&a, &b, &c, &mut d);
        slopes[k] = d;
    }
    Some((h, slopes))
}

/// In-place Thomas solve for a tridiagonal system (`a` sub-, `b` main-, `c`
/// super-diagonal; `d` right-hand side, overwritten with the solution).
fn thomas_solve(a: &[f64], b: &[f64], c: &[f64], d: &mut [f64]) {
    let n = d.len();
    let mut cp = vec![0.0f64; n];
    cp[0] = c[0] / b[0];
    d[0] /= b[0];
    for i in 1..n {
        let m = b[i] - a[i] * cp[i - 1];
        cp[i] = c[i] / m;
        d[i] = (d[i] - a[i] * d[i - 1]) / m;
    }
    for i in (0..n - 1).rev() {
        d[i] -= cp[i] * d[i + 1];
    }
}

pub const SPLINE_MODE_GRIP_ID: usize = usize::MAX - 1;
/// The start and end tangent, set with the cursor from the fit point there
/// ([`tangent_grip`]); no grips of their own.
const START_TANGENT_GRIP: usize = usize::MAX - 6;
const END_TANGENT_GRIP: usize = usize::MAX - 7;

/// The grip that turns the tangent at the fit point `grip_id`: only the
/// first and the last one of an open spline have a tangent.
pub fn tangent_grip(spline: &Spline, grip_id: usize) -> Option<usize> {
    let open = !spline.flags.closed && !spline.flags.periodic;
    if !open || !shows_fit_points(spline) || spline.fit_points.len() < 2 {
        return None;
    }
    match grip_id {
        0 => Some(START_TANGENT_GRIP),
        id if id + 1 == spline.fit_points.len() => Some(END_TANGENT_GRIP),
        _ => None,
    }
}

/// Whether the fit point `grip_id` can be taken out: an open spline keeps two
/// points and a closed one three. Where the first point is stored again as
/// the last one, that pair closes the curve and stays.
fn can_remove_fit_point(spline: &Spline, grip_id: usize) -> bool {
    let points = &spline.fit_points;
    let closed = spline.flags.closed || spline.flags.periodic;
    let doubled = closed && points.len() > 1 && points.first() == points.last();
    let least = if closed { 3 + usize::from(doubled) } else { 2 };
    grip_id < points.len()
        && points.len() > least
        && !(doubled && (grip_id == 0 || grip_id + 1 == points.len()))
}

/// Put a fit point after `grip_id`: halfway to the next one, or past the end
/// of an open spline.
fn add_fit_point(spline: &mut Spline, grip_id: usize) {
    let points = &spline.fit_points;
    let (n, closed) = (points.len(), spline.flags.closed || spline.flags.periodic);
    if n < 2 || grip_id >= n {
        return;
    }
    let at = points[grip_id];
    let (other, share) = match points.get(grip_id + 1) {
        Some(next) => (*next, 0.5),
        None if closed => (points[0], 0.5),
        None => (points[grip_id - 1], -0.5),
    };
    let new = document::types::Vector3::new(
        at.x + (other.x - at.x) * share,
        at.y + (other.y - at.y) * share,
        at.z + (other.z - at.z) * share,
    );
    // After a stored closing point the curve starts again at its first one.
    let doubled_end = closed && grip_id + 1 == n && points[0] == at;
    if !doubled_end && (uses_fit_method(spline) || convert_to_fit_method(spline)) {
        spline.fit_points.insert(grip_id + 1, new);
    }
}

fn control_vertices(spline: &Spline) -> Vec<document::types::Vector3> {
    if !uses_fit_method(spline) {
        return spline.control_points.clone();
    }
    let Some(planar) = crate::entities::curve::spline_curve(spline) else {
        return Vec::new();
    };
    let KernelCurve::Nurbs(curve) = &planar.curve else {
        return Vec::new();
    };
    curve
        .control_points()
        .iter()
        .map(|point| {
            let point = planar.plane.point_at(*point);
            document::types::Vector3::new(point[0], point[1], point[2])
        })
        .collect()
}

pub fn control_vertex_count(spline: &Spline) -> usize {
    control_vertices(spline).len()
}

fn choice_prop(label: &str, field: &'static str, selected: &str, options: &[&str]) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::Choice {
            selected: selected.to_string(),
            options: options.iter().map(|option| option.to_string()).collect(),
        },
    }
}

fn index_prop(label: &str, field: &'static str, index: usize, count: usize) -> Property {
    Property {
        label: label.into(),
        field,
        value: PropValue::EditText(if count == 0 {
            "0".to_string()
        } else {
            (index + 1).to_string()
        }),
    }
}

fn convert_to_control_method(spline: &mut Spline) -> bool {
    if !uses_fit_method(spline) {
        let valid = spline.control_points.len() >= 2;
        if valid {
            spline.fit_points.clear();
            spline.begin_tangent = document::types::Vector3::ZERO;
            spline.end_tangent = document::types::Vector3::ZERO;
            spline.dwg_flags1 &= !1;
            spline.dxf_flags &= !(32 | 1024);
        }
        return valid;
    }
    let Some(planar) = crate::entities::curve::spline_curve(spline) else {
        return false;
    };
    let KernelCurve::Nurbs(curve) = &planar.curve else {
        return false;
    };
    spline.degree = curve.degree() as i32;
    spline.knots = curve.knots().to_vec();
    spline.control_points = curve
        .control_points()
        .iter()
        .map(|point| {
            let point = planar.plane.point_at(*point);
            document::types::Vector3::new(point[0], point[1], point[2])
        })
        .collect();
    spline.weights = if curve.is_rational() {
        curve.weights().to_vec()
    } else {
        Vec::new()
    };
    spline.flags.rational = curve.is_rational();
    spline.flags.planar = true;
    spline.fit_points.clear();
    spline.begin_tangent = document::types::Vector3::ZERO;
    spline.end_tangent = document::types::Vector3::ZERO;
    true
}

fn convert_to_fit_method(spline: &mut Spline) -> bool {
    if uses_fit_method(spline) {
        return true;
    }
    if spline.fit_points.len() < 2 {
        return false;
    }
    spline.control_points.clear();
    spline.knots.clear();
    spline.weights.clear();
    spline.flags.rational = false;
    spline.dwg_flags1 |= 1;
    spline.dxf_flags |= 32 | 1024;
    true
}

fn derived_fit_points(spline: &Spline) -> Vec<document::types::Vector3> {
    if spline.flags.closed || spline.flags.periodic {
        return Vec::new();
    }
    let Some(curve) = nurbs3(spline) else {
        return Vec::new();
    };
    let (start, end) = curve.domain();
    if !(start.is_finite() && end.is_finite() && end > start) {
        return Vec::new();
    }
    let tolerance = (end - start).abs().max(1.0) * 1.0e-12;
    let mut parameters = vec![start];
    for knot in curve.knots().iter().copied() {
        if knot > start + tolerance
            && knot < end - tolerance
            && parameters
                .last()
                .is_none_or(|previous| (knot - *previous).abs() > tolerance)
        {
            parameters.push(knot);
        }
    }
    parameters.push(end);
    parameters
        .into_iter()
        .map(|parameter| {
            let point = curve.point_at_knot(parameter);
            document::types::Vector3::new(point[0], point[1], point[2])
        })
        .collect()
}

fn can_show_fit_points(spline: &Spline) -> bool {
    spline.fit_points.len() >= 2 || derived_fit_points(spline).len() >= 2
}

fn prepare_fit_point_view(spline: &mut Spline) -> bool {
    if spline.fit_points.len() < 2 {
        spline.fit_points = derived_fit_points(spline);
    }
    spline.fit_points.len() >= 2
}

fn grips(spline: &Spline) -> Vec<GripDef> {
    let derived_control = control_vertices(spline);
    let show_fit = shows_fit_points(spline);
    let show_control_vertices = !show_fit
        && !(uses_fit_method(spline) && spline.flags.periodic)
        && derived_control.len() >= 2;
    let source = if show_control_vertices {
        derived_control
    } else if show_fit {
        spline.fit_points.clone()
    } else {
        spline.control_points.clone()
    };
    let mut grips: Vec<_> = source
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let world = glam::DVec3::new(p.x, p.y, p.z);
            if show_control_vertices {
                round_grip(i, world)
            } else {
                square_grip(i, world)
            }
        })
        .collect();
    if let Some(first) = source.first() {
        grips.push(dropdown_grip(
            SPLINE_MODE_GRIP_ID,
            glam::DVec3::new(first.x, first.y, first.z),
        ));
    }
    grips
}

fn properties(spline: &Spline) -> Vec<PropSection> {
    let fit_method = uses_fit_method(spline);
    let show_fit = shows_fit_points(spline);
    let method = if show_fit { "Fit" } else { "Control Vertices" };
    let closed = spline.flags.closed || spline.flags.periodic;
    let can_show_control =
        control_vertices(spline).len() >= 2 && !(fit_method && spline.flags.periodic);
    let yes_no = |b: bool| if b { "Yes" } else { "No" };
    let current = crate::entities::dispatch::prop_current_vertex();
    let mut data_points = if show_fit {
        fit_point_rows(spline, current)
    } else {
        control_point_rows(spline, current)
    };
    data_points.push(if can_show_control {
        choice_prop(
            t!("CV frame").as_ref(),
            "cv_frame",
            if spline.cv_frame_visible {
                "Show"
            } else {
                "Hide"
            },
            &["Hide", "Show"],
        )
    } else {
        ro(t!("CV frame").as_ref(), "cv_frame", t!("Hide").into_owned())
    });

    let method_prop = if fit_method && can_show_control {
        choice_prop(
            t!("Method").as_ref(),
            "spline_method",
            method,
            &["Fit", "Control Vertices"],
        )
    } else {
        ro(
            t!("Method").as_ref(),
            "spline_method",
            crate::i18n::translate(method).into_owned(),
        )
    };
    let mut misc = vec![
        method_prop,
        ro(t!("Degree").as_ref(), "degree", spline.degree.to_string()),
        ro(
            t!("Closed").as_ref(),
            "closed",
            crate::i18n::translate(yes_no(closed)).into_owned(),
        ),
        ro(
            t!("Periodic").as_ref(),
            "periodic",
            crate::i18n::translate(yes_no(spline.flags.periodic)).into_owned(),
        ),
        ro(
            t!("Planar").as_ref(),
            "planar",
            crate::i18n::translate(yes_no(crate::entities::curve::spline_is_planar(spline)))
                .into_owned(),
        ),
    ];
    if show_fit && !spline.flags.periodic {
        misc.extend([
            edit_scalar(
                t!("Start tangent vector X").as_ref(),
                "start_tan_x",
                spline.begin_tangent.x,
            ),
            edit_scalar(
                t!("Start tangent vector Y").as_ref(),
                "start_tan_y",
                spline.begin_tangent.y,
            ),
            edit_scalar(
                t!("Start tangent vector Z").as_ref(),
                "start_tan_z",
                spline.begin_tangent.z,
            ),
            edit_scalar(
                t!("End tangent vector X").as_ref(),
                "end_tan_x",
                spline.end_tangent.x,
            ),
            edit_scalar(
                t!("End tangent vector Y").as_ref(),
                "end_tan_y",
                spline.end_tangent.y,
            ),
            edit_scalar(
                t!("End tangent vector Z").as_ref(),
                "end_tan_z",
                spline.end_tangent.z,
            ),
        ]);
    }
    if show_fit {
        misc.push(edit(
            t!("Fit tolerance").as_ref(),
            "fit_tolerance",
            spline.fit_tolerance,
        ));
    }

    vec![
        PropSection {
            title: t!("Data Points").into_owned(),
            props: data_points,
        },
        PropSection {
            title: t!("Misc").into_owned(),
            props: misc,
        },
    ]
}

/// Rows of the picked control point.
fn control_point_rows(spline: &Spline, current: usize) -> Vec<Property> {
    let controls = control_vertices(spline);
    let count = controls.len();
    let index = current.min(count.saturating_sub(1));
    let point = controls.get(index);
    let weight = spline.weights.get(index).copied().unwrap_or(1.0);
    vec![
        ro(
            t!("Number of control points").as_ref(),
            "ctrl_pt_count",
            count.to_string(),
        ),
        index_prop(
            t!("Current Control point").as_ref(),
            "current_control_point",
            index,
            count,
        ),
        edit(
            t!("Control point X").as_ref(),
            "ctrl_pt_x",
            point.map(|value| value.x).unwrap_or(0.0),
        ),
        edit(
            t!("Control point Y").as_ref(),
            "ctrl_pt_y",
            point.map(|value| value.y).unwrap_or(0.0),
        ),
        edit(
            t!("Control point Z").as_ref(),
            "ctrl_pt_z",
            point.map(|value| value.z).unwrap_or(0.0),
        ),
        edit_scalar(t!("Weight").as_ref(), "weight", weight),
    ]
}

/// Rows of the picked fit point, and the knots the fit gives.
fn fit_point_rows(spline: &Spline, current: usize) -> Vec<Property> {
    let knot_param = match spline.knot_parameterization {
        0 => "Chord",
        1 => "Square Root",
        2 => "Uniform",
        15 => "Custom",
        _ => "Custom",
    };
    let count = spline.fit_points.len();
    let index = current.min(count.saturating_sub(1));
    let point = spline.fit_points.get(index);
    vec![
        ro(
            t!("Number of fit points").as_ref(),
            "fit_pt_count",
            count.to_string(),
        ),
        index_prop(
            t!("Current fit point").as_ref(),
            "current_fit_point",
            index,
            count,
        ),
        edit(
            t!("Fit point X").as_ref(),
            "fit_pt_x",
            point.map(|value| value.x).unwrap_or(0.0),
        ),
        edit(
            t!("Fit point Y").as_ref(),
            "fit_pt_y",
            point.map(|value| value.y).unwrap_or(0.0),
        ),
        edit(
            t!("Fit point Z").as_ref(),
            "fit_pt_z",
            point.map(|value| value.z).unwrap_or(0.0),
        ),
        if matches!(spline.knot_parameterization, 0..=2) {
            choice_prop(
                t!("Knot parameterization").as_ref(),
                "knot_param",
                knot_param,
                &["Chord", "Square Root", "Uniform"],
            )
        } else {
            ro(
                t!("Knot parameterization").as_ref(),
                "knot_param",
                crate::i18n::translate(knot_param).into_owned(),
            )
        },
    ]
}

fn apply_geom_prop(spline: &mut Spline, field: &str, value: &str) {
    if apply_method_option(spline, field, value) {
        return;
    }
    if uses_fit_method(spline)
        && spline.flags.periodic
        && matches!(
            field,
            "ctrl_pt_x"
                | "ctrl_pt_y"
                | "ctrl_pt_z"
                | "weight"
                | "start_tan_x"
                | "start_tan_y"
                | "start_tan_z"
                | "end_tan_x"
                | "end_tan_y"
                | "end_tan_z"
        )
    {
        return;
    }
    if matches!(field, "ctrl_pt_x" | "ctrl_pt_y" | "ctrl_pt_z" | "weight") {
        if !shows_fit_points(spline) && !spline.fit_points.is_empty() {
            if !convert_to_control_method(spline) {
                return;
            }
        } else if uses_fit_method(spline) && !convert_to_control_method(spline) {
            return;
        }
    }
    if shows_fit_points(spline)
        && !uses_fit_method(spline)
        && matches!(
            field,
            "fit_pt_x"
                | "fit_pt_y"
                | "fit_pt_z"
                | "start_tan_x"
                | "start_tan_y"
                | "start_tan_z"
                | "end_tan_x"
                | "end_tan_y"
                | "end_tan_z"
        )
        && !convert_to_fit_method(spline)
    {
        return;
    }
    // A weight and a tangent's components have no unit.
    let kind =
        if field == "weight" || field.starts_with("start_tan_") || field.starts_with("end_tan_") {
            PropKind::Factor
        } else {
            PropKind::Length
        };
    let Some(v) = parse_prop(value, kind) else {
        return;
    };
    let control_index = crate::entities::dispatch::prop_current_vertex()
        .min(spline.control_points.len().saturating_sub(1));
    let fit_index = crate::entities::dispatch::prop_current_vertex()
        .min(spline.fit_points.len().saturating_sub(1));
    match field {
        "ctrl_pt_x" => {
            if let Some(cp) = spline.control_points.get_mut(control_index) {
                cp.x = v;
            }
        }
        "ctrl_pt_y" => {
            if let Some(cp) = spline.control_points.get_mut(control_index) {
                cp.y = v;
            }
        }
        "ctrl_pt_z" => {
            if let Some(cp) = spline.control_points.get_mut(control_index) {
                cp.z = v;
            }
        }
        "weight" => {
            if v > 0.0 && !spline.control_points.is_empty() {
                if spline.weights.len() != spline.control_points.len() {
                    spline.weights = vec![1.0; spline.control_points.len()];
                }
                spline.weights[control_index] = v;
                spline.flags.rational = spline
                    .weights
                    .iter()
                    .any(|weight| (*weight - spline.weights[0]).abs() > 1e-12);
            }
        }
        "fit_pt_x" => {
            if let Some(fp) = spline.fit_points.get_mut(fit_index) {
                fp.x = v;
            }
        }
        "fit_pt_y" => {
            if let Some(fp) = spline.fit_points.get_mut(fit_index) {
                fp.y = v;
            }
        }
        "fit_pt_z" => {
            if let Some(fp) = spline.fit_points.get_mut(fit_index) {
                fp.z = v;
            }
        }
        "fit_tolerance" => {
            if v.is_finite() && v >= 0.0 {
                spline.fit_tolerance = v;
            }
        }
        "start_tan_x" | "start_tan_y" | "start_tan_z" => match field {
            "start_tan_x" => spline.begin_tangent.x = v,
            "start_tan_y" => spline.begin_tangent.y = v,
            "start_tan_z" => spline.begin_tangent.z = v,
            _ => {}
        },
        "end_tan_x" | "end_tan_y" | "end_tan_z" => match field {
            "end_tan_x" => spline.end_tangent.x = v,
            "end_tan_y" => spline.end_tangent.y = v,
            "end_tan_z" => spline.end_tangent.z = v,
            _ => {}
        },
        _ => {}
    }
    spline.flags.planar = crate::entities::curve::spline_is_planar(spline);
}

/// The choices that say how the spline is defined: `false` when `field` is none
/// of them.
fn apply_method_option(spline: &mut Spline, field: &str, value: &str) -> bool {
    match field {
        "spline_method" => {
            if value == "Fit" {
                if prepare_fit_point_view(spline) {
                    spline.cv_frame_visible = false;
                }
            } else if value == "Control Vertices"
                && !spline.flags.periodic
                && control_vertices(spline).len() >= 2
            {
                spline.cv_frame_visible = true;
            }
        }
        "knot_param" => {
            if shows_fit_points(spline)
                && !uses_fit_method(spline)
                && !convert_to_fit_method(spline)
            {
                return true;
            }
            spline.knot_parameterization = match value {
                "Chord" => 0,
                "Square Root" => 1,
                "Uniform" => 2,
                _ => return true,
            };
        }
        "cv_frame" => {
            spline.cv_frame_visible = value == "Show"
                && !(uses_fit_method(spline) && spline.flags.periodic)
                && control_vertices(spline).len() >= 2;
        }
        _ => return false,
    }
    true
}

fn apply_grip(spline: &mut Spline, grip_id: usize, apply: GripApply) {
    if grip_id == SPLINE_MODE_GRIP_ID {
        return;
    }
    // First CV edit makes the displayed kernel controls authoritative.
    let editing_fit = shows_fit_points(spline);
    if editing_fit && !uses_fit_method(spline) {
        if !convert_to_fit_method(spline) {
            return;
        }
    } else if !editing_fit
        && (uses_fit_method(spline) || !spline.fit_points.is_empty())
        && !spline.flags.periodic
        && !convert_to_control_method(spline)
    {
        return;
    }
    if matches!(grip_id, START_TANGENT_GRIP | END_TANGENT_GRIP) {
        // From the end point to the cursor, as SPLINE's Tangency takes it.
        let start = grip_id == START_TANGENT_GRIP;
        let end = if start { spline.fit_points.first() } else { spline.fit_points.last() };
        if let (Some(end), GripApply::Absolute(p)) = (end, apply) {
            if let Some(dir) = (p - glam::DVec3::new(end.x, end.y, end.z)).try_normalize() {
                let tangent = if start { &mut spline.begin_tangent } else { &mut spline.end_tangent };
                *tangent = document::types::Vector3::new(dir.x, dir.y, dir.z);
                spline.flags.planar = crate::entities::curve::spline_is_planar(spline);
            }
        }
        return;
    }
    let target = if editing_fit {
        spline.fit_points.get_mut(grip_id)
    } else {
        spline.control_points.get_mut(grip_id)
    };
    if let Some(cp) = target {
        match apply {
            GripApply::Absolute(p) => {
                cp.x = p.x;
                cp.y = p.y;
                cp.z = p.z;
            }
            GripApply::Translate(d) => {
                cp.x += d.x;
                cp.y += d.y;
                cp.z += d.z;
            }
        }
    }
}

fn apply_transform(spline: &mut Spline, t: &EntityTransform) {
    if let EntityTransform::Mirror {
        p1,
        p2,
        working_normal,
    } = t
    {
        let transform =
            crate::entities::transform::reflection_about_working_line(*p1, *p2, *working_normal);
        document::Entity::apply_transform(spline, &transform);
        spline.flags.planar = crate::entities::curve::spline_is_planar(spline);
        return;
    }
    crate::entities::transform::apply_standard_entity_transform(spline, t, |entity, p1, p2| {
        for cp in &mut entity.control_points {
            crate::entities::transform::reflect_xy_point(&mut cp.x, &mut cp.y, p1, p2);
        }
        for fp in &mut entity.fit_points {
            crate::entities::transform::reflect_xy_point(&mut fp.x, &mut fp.y, p1, p2);
        }
    });
    spline.flags.planar = crate::entities::curve::spline_is_planar(spline);
}

impl RenderConvertible for Spline {
    fn to_render(&self, _document: &document::Document) -> Option<RenderEntity> {
        Some(to_render(self))
    }
}

impl crate::entities::traits::Grippable for Spline {
    fn grips(&self) -> Vec<GripDef> {
        grips(self)
    }
    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        apply_grip(self, grip_id, apply);
    }
    fn grip_menu(&self, grip_id: usize) -> Vec<crate::entities::object::GripMenuItem> {
        use crate::entities::object::{GripMenuAction, GripMenuItem};
        if grip_id == SPLINE_MODE_GRIP_ID {
            let fit_method = uses_fit_method(self);
            let can_show_control =
                control_vertices(self).len() >= 2 && !(fit_method && self.flags.periodic);
            let can_show_fit = can_show_fit_points(self);
            return if !shows_fit_points(self) {
                vec![
                    can_show_fit.then_some(GripMenuItem {
                        label: "Fit",
                        action: GripMenuAction::ShowFit,
                    }),
                    can_show_control.then_some(GripMenuItem {
                        label: "✓ Control Vertices",
                        action: GripMenuAction::ShowControlVertices,
                    }),
                ]
                .into_iter()
                .flatten()
                .collect()
            } else {
                vec![
                    Some(GripMenuItem {
                        label: "✓ Fit",
                        action: GripMenuAction::ShowFit,
                    }),
                    can_show_control.then_some(GripMenuItem {
                        label: "Control Vertices",
                        action: GripMenuAction::ShowControlVertices,
                    }),
                ]
                .into_iter()
                .flatten()
                .collect()
            };
        }
        let mut items = vec![GripMenuItem {
            label: "Stretch",
            action: GripMenuAction::Stretch,
        }];
        if tangent_grip(self, grip_id).is_some() {
            items.push(GripMenuItem {
                label: "Tangent Direction",
                action: GripMenuAction::TangentDirection,
            });
        }
        if shows_fit_points(self) {
            items.push(GripMenuItem {
                label: "Add Fit Point",
                action: GripMenuAction::AddFitPoint,
            });
            if can_remove_fit_point(self, grip_id) {
                items.push(GripMenuItem {
                    label: "Remove Fit Point",
                    action: GripMenuAction::RemoveFitPoint,
                });
            }
        }
        items
    }
    fn apply_grip_menu(
        &mut self,
        grip_id: usize,
        action: crate::entities::object::GripMenuAction,
    ) {
        use crate::entities::object::GripMenuAction as A;
        match action {
            A::ShowFit => {
                if prepare_fit_point_view(self) {
                    self.cv_frame_visible = false;
                }
            }
            A::ShowControlVertices
                if !(uses_fit_method(self) && self.flags.periodic)
                    && control_vertices(self).len() >= 2 =>
            {
                self.cv_frame_visible = true;
            }
            A::AddFitPoint if shows_fit_points(self) => add_fit_point(self, grip_id),
            A::RemoveFitPoint
                if shows_fit_points(self)
                    && can_remove_fit_point(self, grip_id)
                    && (uses_fit_method(self) || convert_to_fit_method(self)) =>
            {
                self.fit_points.remove(grip_id);
                self.flags.planar = crate::entities::curve::spline_is_planar(self);
            }
            _ => {}
        }
    }
}

impl crate::entities::traits::PropertyEditable for Spline {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        properties(self)
    }
    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        apply_geom_prop(self, field, value);
    }
}

impl crate::entities::traits::Transformable for Spline {
    fn apply_transform(&mut self, t: &EntityTransform) {
        apply_transform(self, t);
    }
}

/// Convert a document `Spline` to a kernel `NurbsCurve`, weights included.
///
/// A SPLINE is stored one of two ways and both turn up: a control polygon the
/// curve approaches, or fit points it must pass through with optional end
/// tangents. Control points win when they describe a curve; otherwise the fit
/// points are interpolated into one, so a fit-point spline is as editable as
/// any other instead of failing every command that touches it.
///
/// `None` only when neither form has enough points to describe a curve.
///
/// Reads the stored points as XY directly, which is right for the splines the
/// editing commands work on — they run in the world frame. A spline on an
/// extruded plane needs [`spline_to_nurbs_on`] instead.
pub fn spline_to_nurbs(spl: &Spline) -> Option<Nurbs2> {
    spline_to_nurbs_with(spl, |p| [p.x, p.y], |v| [v.x, v.y])
}

/// [`spline_to_nurbs`] with the points expressed in `plane`'s coordinates.
///
/// The two differ only for a spline whose extrusion normal is not +Z. Where
/// it is, the projection reduces to reading X and Y, so this is the same
/// conversion with the frame made explicit.
///
/// `None` additionally when the plane is degenerate, since there is then no
/// coordinate to express the points in.
pub fn spline_to_nurbs_on(spl: &Spline, plane: &ocs_geom::space::Plane) -> Option<Nurbs2> {
    let point = |p: &document::types::Vector3| plane.project([p.x, p.y, p.z]).unwrap_or([p.x, p.y]);
    let vector = |v: &document::types::Vector3| plane.project_vector([v.x, v.y, v.z]).unwrap_or([v.x, v.y]);
    plane.normal()?;
    spline_to_nurbs_with(spl, point, vector)
}

fn spline_to_nurbs_with(
    spl: &Spline,
    point: impl Fn(&document::types::Vector3) -> [f64; 2],
    vector: impl Fn(&document::types::Vector3) -> [f64; 2],
) -> Option<Nurbs2> {
    let degree = (spl.degree.max(1)) as usize;
    let (control_points, knots, weights) =
        if let Some((points, knots, weights)) = crate::entities::spline::unwrapped_periodic(spl) {
            let projected = points
                .into_iter()
                .map(|[x, y, z]| point(&document::types::Vector3::new(x, y, z)))
                .collect();
            (projected, knots, Some(weights))
        } else {
            (
                spl.control_points.iter().map(&point).collect(),
                spl.knots.clone(),
                (!spl.weights.is_empty()).then(|| spl.weights.clone()),
            )
        };

    if let Some(curve) = Nurbs2::new(degree, control_points, knots, weights) {
        return Some(curve);
    }

    // No usable control polygon, so this is a fit-point spline.
    let level = spl.fit_points.windows(2).all(|pair| pair[0].z == pair[1].z);
    if (spl.fit_tolerance > 0.0 || !level) && !spl.flags.periodic {
        // Fitted within a tolerance, or through points that are not level and
        // lie further apart in space than in plan: the shared spatial fit, read
        // in the plane. Projecting the control points projects the curve.
        let curve = crate::entities::spline::fit_nurbs3(spl)?;
        let projected = curve
            .control_points()
            .iter()
            .map(|p| point(&document::types::Vector3::new(p[0], p[1], p[2])))
            .collect();
        return Nurbs2::new(
            curve.degree(),
            projected,
            curve.knots().to_vec(),
            Some(curve.weights().to_vec()),
        );
    }
    let mut fit: Vec<[f64; 2]> = spl.fit_points.iter().map(&point).collect();
    let parameterization = match spl.knot_parameterization {
        2 => Param2::Uniform,
        1 => Param2::Centripetal,
        _ => Param2::Chord,
    };
    if spl.flags.periodic {
        return Nurbs2::interpolate_periodic(&fit, parameterization);
    }
    if spl.flags.closed {
        // The interpolation is a clamped solve and does not model a wrap, so
        // a closed spline came back as an open curve that never returned to
        // its start — and a TRIM against it then cut nothing along the seam.
        // Repeating the first point closes it. The seam is C¹ rather than the
        // C² the rest of the curve has, which is the honest limit of a
        // clamped solve; the alternative was a curve with a gap in it.
        if let (Some(&first), Some(&last)) = (fit.first(), fit.last()) {
            if first != last {
                fit.push(first);
            }
        }
    }
    let tangent = |v: &document::types::Vector3| {
        let flat = vector(v);
        (flat[0] * flat[0] + flat[1] * flat[1] > 1e-18).then_some(flat)
    };
    let start_tangent = tangent(&spl.begin_tangent);
    let end_tangent = tangent(&spl.end_tangent);
    Nurbs2::interpolate(&fit, start_tangent, end_tangent, parameterization)
}

#[cfg(test)]
mod tests {
    /// The farthest the true curve lies from the sampled polyline.
    fn farthest(points: &[[f64; 3]], curve: impl Fn(f64) -> [f64; 3]) -> f64 {
        let gap = |p: [f64; 3]| {
            points
                .windows(2)
                .map(|pair| {
                    let (a, b) = (glam::DVec3::from(pair[0]), glam::DVec3::from(pair[1]));
                    let (p, chord) = (glam::DVec3::from(p), b - a);
                    let along = ((p - a).dot(chord) / chord.length_squared().max(1e-300))
                        .clamp(0.0, 1.0);
                    p.distance(a + chord * along)
                })
                .fold(f64::INFINITY, f64::min)
        };
        (0..=2000).map(|i| gap(curve(i as f64 / 2000.0))).fold(0.0, f64::max)
    }

    /// A long, gently bending span turns little and was cut into chords the
    /// eye can see on paper: 7.5 degrees of turn over 100 mm is 1.6 mm.
    #[test]
    fn a_gently_bending_spline_keeps_to_its_curve() {
        let flat = vec![[0.0, 0.0, 0.0], [60.0, 14.0, 0.0], [120.0, -14.0, 0.0], [200.0, 0.0, 0.0]];
        let raised: Vec<[f64; 3]> = flat
            .iter()
            .enumerate()
            .map(|(i, p)| [p[0], p[1], (i % 2) as f64 * 9.0])
            .collect();
        for points in [flat, raised] {
            let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
            let curve = super::NurbsCurve3::new(3, points.clone(), knots.clone(), None).unwrap();
            let mut spline = document::entities::Spline::new();
            spline.degree = 3;
            spline.control_points = points
                .iter()
                .map(|p| document::types::Vector3::new(p[0], p[1], p[2]))
                .collect();
            spline.knots = knots;
            let mut sampled = vec![super::measurement_polyline(&spline)];
            if let Some(planar) = crate::entities::curve::spline_curve(&spline) {
                sampled.push(crate::entities::curve::curve_points(&planar));
            }
            for polyline in sampled {
                let gap = farthest(&polyline, |t| curve.point_at(t));
                assert!(gap < 0.025, "{gap} off the curve");
                assert!(polyline.len() < 200, "{} points", polyline.len());
            }
        }
    }

    /// The same for splines kept by their fit points, open and closed.
    #[test]
    fn a_fit_spline_has_no_long_chords() {
        let fit = [[0.0, 0.0, 0.0], [90.0, 12.0, 5.0], [200.0, -10.0, 0.0]];
        let pts: Vec<_> = fit
            .iter()
            .map(|p| document::types::Vector3::new(p[0], p[1], p[2]))
            .collect();
        let mut spline = document::entities::Spline::new();
        spline.degree = 3;
        spline.fit_points = pts.clone();
        for polyline in [
            super::fit_spline_polyline(&spline),
            super::catmull_rom_polyline(&pts, true),
        ] {
            let turn = polyline
                .windows(3)
                .map(|p| {
                    let [a, b, c] = [p[0], p[1], p[2]].map(glam::DVec3::from);
                    let bend = (b - a).angle_between(c - b);
                    // The step off a chord of a gentle arc is an eighth of
                    // its length times its turn.
                    if bend < 0.2 { (b - a).length().min((c - b).length()) * bend / 8.0 } else { 0.0 }
                })
                .fold(0.0, f64::max);
            assert!(turn < 0.03, "{turn}");
        }
    }

    /// The clamped periodic form draws the same loop and has clamped ends,
    /// so DXF readers need no wrap of their own (document#149).
    #[test]
    fn a_clamped_periodic_spline_is_the_same_closed_loop() {
        let degree = 2;
        let ring: Vec<[f64; 3]> = (0..6)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / 6.0;
                [a.cos() * (2.0 + (i % 2) as f64), a.sin() * 3.0, 0.0]
            })
            .collect();
        let points: Vec<[f64; 3]> = (0..ring.len() + degree)
            .map(|i| ring[i % ring.len()])
            .collect();
        let knots: Vec<f64> = (0..points.len() + degree + 1)
            .map(|i| i as f64 - 2.0)
            .collect();
        let weights = vec![1.0; points.len()];
        let open =
            super::NurbsCurve3::new_strict(degree, points.clone(), knots.clone(), weights.clone())
                .unwrap();
        let (cp, ck, cw) = super::clamped(degree, points, knots, weights).unwrap();
        assert_eq!(ck[..=degree], [ck[0]; 3]);
        assert_eq!(ck[ck.len() - degree - 1..], [ck[ck.len() - 1]; 3]);
        assert_eq!(cp.len(), ck.len() - degree - 1);
        let clamped = super::NurbsCurve3::new_strict(degree, cp.clone(), ck, cw).unwrap();
        let first = cp[0];
        let last = cp[cp.len() - 1];
        assert!((0..3).all(|a| (first[a] - last[a]).abs() < 1e-9), "closed");
        for step in 0..=60 {
            let t = step as f64 / 60.0;
            let (p, q) = (open.point_at(t), clamped.point_at(t));
            assert!(
                (0..3).all(|a| (p[a] - q[a]).abs() < 1e-9),
                "t={t}: {p:?} vs {q:?}"
            );
        }
    }

    #[test]
    fn clamped_rejects_already_clamped_and_malformed_knots_without_underflow() {
        let points = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let weights = vec![1.0; 3];
        // Already-clamped domain start sits at knots[0] == start, which used to panic with 0 - 1.
        let clamped_knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        assert!(super::clamped(2, points.clone(), clamped_knots, weights.clone()).is_none());

        let nan_knots = vec![0.0, f64::NAN, 0.5, 1.0, 1.0, 1.0];
        assert!(super::clamped(2, points, nan_knots, weights).is_none());
    }

    use super::*;

    #[test]
    fn knot_points_evaluate_distinct_interior_knots() {
        let spline = Spline {
            degree: 3,
            control_points: vec![
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(1.0, 2.0, 0.0),
                document::types::Vector3::new(3.0, 3.0, 1.0),
                document::types::Vector3::new(5.0, 2.0, 0.0),
                document::types::Vector3::new(6.0, 0.0, 1.0),
            ],
            knots: vec![0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        };
        let pts = spline_knot_points(&spline);
        assert_eq!(pts.len(), 1, "one interior knot value: {pts:?}");
        let curve = nurbs3(&spline).expect("control-point spline builds");
        let expected = curve.point_at_knot(0.5);
        let got = [pts[0].x, pts[0].y, pts[0].z];
        let err = ((got[0] - expected[0]).powi(2)
            + (got[1] - expected[1]).powi(2)
            + (got[2] - expected[2]).powi(2))
        .sqrt();
        assert!(err < 1e-9, "knot point off the curve: {err}");
    }

    #[test]
    fn fit_method_splines_emit_no_knot_snaps() {
        // Interpolated curves invent their own knots at the fit nodes, which
        // already snap as endpoints — re-offering them as knots would double
        // every marker.
        let spline = Spline {
            degree: 3,
            fit_points: vec![
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(4.0, 0.0, 1.0),
                document::types::Vector3::new(4.0, 3.0, 2.0),
            ],
            ..Default::default()
        };
        assert!(spline_knot_points(&spline).is_empty());
    }

    #[test]
    fn fit_bounds_accept_closed_curves_with_unset_tangents() {
        let mut spline = Spline {
            degree: 3,
            ..Default::default()
        };
        spline.flags.closed = true;
        spline.control_points.push(document::types::Vector3::ZERO);
        spline.fit_points = vec![
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(4.0, 0.0, 1.0),
            document::types::Vector3::new(4.0, 3.0, 2.0),
            document::types::Vector3::new(0.0, 3.0, 1.0),
        ];

        let bounds = fit_geometry_bounds(&spline).unwrap();
        for point in &spline.fit_points {
            for (value, min, max) in [
                (point.x, bounds.min[0], bounds.max[0]),
                (point.y, bounds.min[1], bounds.max[1]),
                (point.z, bounds.min[2], bounds.max[2]),
            ] {
                assert!(value >= min - 1e-9 && value <= max + 1e-9);
            }
        }
    }

    #[test]
    fn fit_tolerance_is_editable_and_rejects_invalid_values() {
        let mut spline = Spline {
            fit_points: vec![
                document::types::Vector3::ZERO,
                document::types::Vector3::new(1.0, 0.0, 0.0),
            ],
            fit_tolerance: 0.25,
            ..Default::default()
        };

        let tolerance = properties(&spline)
            .into_iter()
            .flat_map(|section| section.props)
            .find(|property| property.field == "fit_tolerance")
            .unwrap();
        assert!(matches!(tolerance.value, PropValue::EditNumber(..)));

        apply_geom_prop(&mut spline, "fit_tolerance", "1.5");
        assert_eq!(spline.fit_tolerance, 1.5);
        for invalid in ["-1", "NaN", "inf"] {
            apply_geom_prop(&mut spline, "fit_tolerance", invalid);
            assert_eq!(spline.fit_tolerance, 1.5);
        }
    }

    #[test]
    fn tangent_properties_edit_only_the_stored_component() {
        let mut spline = Spline {
            fit_points: vec![
                document::types::Vector3::ZERO,
                document::types::Vector3::new(1.0, 1.0, 0.0),
            ],
            ..Default::default()
        };

        let start_y = properties(&spline)
            .into_iter()
            .flat_map(|section| section.props)
            .find(|property| property.field == "start_tan_y")
            .unwrap();
        assert_eq!(
            start_y.value,
            PropValue::EditNumber("0".into(), crate::entities::common::PropKind::Factor)
        );

        apply_geom_prop(&mut spline, "start_tan_y", "2.5");
        assert_eq!(
            spline.begin_tangent,
            document::types::Vector3::new(0.0, 2.5, 0.0)
        );
    }

    #[test]
    fn fit_points_are_added_and_removed_from_the_grip_menu() {
        use crate::entities::object::GripMenuAction::{AddFitPoint, RemoveFitPoint};
        use crate::entities::traits::Grippable;
        let xs = |spline: &Spline| spline.fit_points.iter().map(|p| p.x).collect::<Vec<_>>();
        let offers = |spline: &Spline, id| spline.grip_menu(id).iter().any(|item| item.action == RemoveFitPoint);
        let spline = |xs: &[f64], closed: bool| {
            let mut spline = Spline::new();
            spline.fit_points =
                xs.iter().map(|x| document::types::Vector3::new(*x, x * x / 10.0, 0.0)).collect();
            spline.dwg_flags1 |= 1;
            spline.flags.closed = closed;
            spline
        };
        let mut open = spline(&[0.0, 4.0, 10.0], false);
        open.apply_grip_menu(0, AddFitPoint);
        assert_eq!(xs(&open), [0.0, 2.0, 4.0, 10.0]);
        open.apply_grip_menu(3, AddFitPoint);
        assert_eq!(xs(&open), [0.0, 2.0, 4.0, 10.0, 13.0], "past the end");
        open.apply_grip_menu(1, RemoveFitPoint);
        assert_eq!(xs(&open), [0.0, 4.0, 10.0, 13.0]);

        let mut two = spline(&[0.0, 4.0], false);
        assert!(!offers(&two, 0), "a curve keeps two points");
        two.apply_grip_menu(0, RemoveFitPoint);
        assert_eq!(xs(&two), [0.0, 4.0]);

        let mut ring = spline(&[0.0, 4.0, 10.0], true);
        assert!(!offers(&ring, 1));
        ring.apply_grip_menu(2, AddFitPoint);
        assert_eq!(xs(&ring), [0.0, 4.0, 10.0, 5.0], "between the last and the first");
        assert!(offers(&ring, 1));

        // The first point stored again as the last one closes the curve.
        let mut doubled = spline(&[0.0, 4.0, 10.0, 6.0, 0.0], true);
        assert!(!offers(&doubled, 0) && offers(&doubled, 2) && !offers(&doubled, 4));
        doubled.apply_grip_menu(4, AddFitPoint);
        assert_eq!(xs(&doubled), [0.0, 4.0, 10.0, 6.0, 0.0]);
    }

    #[test]
    fn showing_derived_fit_points_does_not_change_the_curve() {
        let mut spline = Spline {
            degree: 3,
            control_points: vec![
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(1.0, 3.0, 0.0),
                document::types::Vector3::new(4.0, 3.0, 0.0),
                document::types::Vector3::new(5.0, 0.0, 0.0),
            ],
            knots: ocs_geom::space::clamped_uniform_knots(3, 4),
            ..Default::default()
        };
        let before = nurbs3(&spline).unwrap().point_at(0.37);

        assert!(prepare_fit_point_view(&mut spline));
        spline.cv_frame_visible = false;

        assert!(shows_fit_points(&spline));
        assert!(!uses_fit_method(&spline));
        let after = nurbs3(&spline).unwrap().point_at(0.37);
        assert!(
            ocs_geom::space::Vec3::from(before).distance(ocs_geom::space::Vec3::from(after)) < 1.0e-12
        );
    }
}
