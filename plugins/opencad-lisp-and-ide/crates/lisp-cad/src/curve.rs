use std::f64::consts::TAU;

use crate::bridge::DxfValue;

const BULGE_EPS: f64 = 1e-9;
const GEOM_EPS: f64 = 1e-9;

#[derive(Debug, Clone)]
pub enum PolySegment {
    Line {
        p1: [f64; 3],
        p2: [f64; 3],
        length: f64,
    },
    Arc {
        p1: [f64; 3],
        p2: [f64; 3],
        center: [f64; 3],
        radius: f64,
        start_angle: f64,
        /// Signed sweep angle in radians (`> 0` CCW, `< 0` CW).
        sweep: f64,
        length: f64,
    },
}

impl PolySegment {
    fn from_vertices(p1: [f64; 3], p2: [f64; 3], bulge: f64) -> Self {
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        let dz = p2[2] - p1[2];
        let chord_2d = dx.hypot(dy);
        if bulge.abs() <= BULGE_EPS || chord_2d <= GEOM_EPS {
            let length = (dx * dx + dy * dy + dz * dz).sqrt();
            return PolySegment::Line { p1, p2, length };
        }

        let sweep = 4.0 * bulge.atan();
        let half_sin = (sweep * 0.5).sin().abs();
        if half_sin <= GEOM_EPS {
            let length = (dx * dx + dy * dy + dz * dz).sqrt();
            return PolySegment::Line { p1, p2, length };
        }

        let radius = chord_2d / (2.0 * half_sin);
        let cot_half = (1.0 - bulge * bulge) / (2.0 * bulge);
        let mx = 0.5 * (p1[0] + p2[0]);
        let my = 0.5 * (p1[1] + p2[1]);
        let cx = mx - 0.5 * dy * cot_half;
        let cy = my + 0.5 * dx * cot_half;
        let cz = p1[2];
        let start_angle = (p1[1] - cy).atan2(p1[0] - cx);
        let length = radius * sweep.abs();

        PolySegment::Arc {
            p1,
            p2,
            center: [cx, cy, cz],
            radius,
            start_angle,
            sweep,
            length,
        }
    }

    fn length(&self) -> f64 {
        match self {
            PolySegment::Line { length, .. } | PolySegment::Arc { length, .. } => *length,
        }
    }

    fn point_at_u(&self, u: f64) -> [f64; 3] {
        let u = u.clamp(0.0, 1.0);
        match self {
            PolySegment::Line { p1, p2, .. } => [
                p1[0] + u * (p2[0] - p1[0]),
                p1[1] + u * (p2[1] - p1[1]),
                p1[2] + u * (p2[2] - p1[2]),
            ],
            PolySegment::Arc {
                p1,
                p2,
                center,
                radius,
                start_angle,
                sweep,
                ..
            } => {
                if u <= 0.0 {
                    return *p1;
                }
                if u >= 1.0 {
                    return *p2;
                }
                let ang = start_angle + u * sweep;
                [
                    center[0] + radius * ang.cos(),
                    center[1] + radius * ang.sin(),
                    p1[2] + u * (p2[2] - p1[2]),
                ]
            }
        }
    }

    fn unit_tangent_at_u(&self, u: f64) -> [f64; 3] {
        let u = u.clamp(0.0, 1.0);
        match self {
            PolySegment::Line { p1, p2, length } => {
                if *length <= GEOM_EPS {
                    [1.0, 0.0, 0.0]
                } else {
                    [
                        (p2[0] - p1[0]) / length,
                        (p2[1] - p1[1]) / length,
                        (p2[2] - p1[2]) / length,
                    ]
                }
            }
            PolySegment::Arc {
                start_angle, sweep, ..
            } => {
                let ang = start_angle + u * sweep;
                let sign = if *sweep >= 0.0 { 1.0 } else { -1.0 };
                [-ang.sin() * sign, ang.cos() * sign, 0.0]
            }
        }
    }

    /// The first derivative the reference gives for a polyline segment: the chord
    /// vector of a straight one, the tangent scaled by the radius on an arc.
    fn first_deriv_at_u(&self, u: f64) -> [f64; 3] {
        match self {
            PolySegment::Line { p1, p2, .. } => [p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]],
            PolySegment::Arc { radius, .. } => {
                let t = self.unit_tangent_at_u(u);
                [t[0] * radius, t[1] * radius, 0.0]
            }
        }
    }

    fn second_deriv_at_u(&self, u: f64) -> [f64; 3] {
        let u = u.clamp(0.0, 1.0);
        match self {
            PolySegment::Line { .. } => [0.0, 0.0, 0.0],
            PolySegment::Arc {
                radius,
                start_angle,
                sweep,
                ..
            } => {
                // With respect to the angle: towards the centre on a counter-clockwise
                // arc, away from it on a clockwise one (the reference's sign).
                let ang = start_angle + u * sweep;
                let sign = if *sweep >= 0.0 { 1.0 } else { -1.0 };
                [-radius * sign * ang.cos(), -radius * sign * ang.sin(), 0.0]
            }
        }
    }

    /// Returns `(closest_point, u_in_0_1, dist_sq)`.
    fn closest_point(&self, pt: [f64; 3]) -> ([f64; 3], f64, f64) {
        match self {
            PolySegment::Line { p1, p2, .. } => {
                let vx = p2[0] - p1[0];
                let vy = p2[1] - p1[1];
                let vz = p2[2] - p1[2];
                let len_sq = vx * vx + vy * vy + vz * vz;
                let u = if len_sq <= 1e-18 {
                    0.0
                } else {
                    (((pt[0] - p1[0]) * vx + (pt[1] - p1[1]) * vy + (pt[2] - p1[2]) * vz) / len_sq)
                        .clamp(0.0, 1.0)
                };
                let proj = [p1[0] + u * vx, p1[1] + u * vy, p1[2] + u * vz];
                (proj, u, dist_sq(pt, proj))
            }
            PolySegment::Arc {
                p1,
                p2,
                center,
                radius,
                start_angle,
                sweep,
                ..
            } => {
                let dx = pt[0] - center[0];
                let dy = pt[1] - center[1];
                let mut best_pt = *p1;
                let mut best_u = 0.0;
                let mut best_d2 = dist_sq(pt, *p1);

                let d2_end = dist_sq(pt, *p2);
                if d2_end < best_d2 {
                    best_pt = *p2;
                    best_u = 1.0;
                    best_d2 = d2_end;
                }

                if dx * dx + dy * dy > 1e-18 {
                    let ang = dy.atan2(dx);
                    let u_opt = if *sweep > 0.0 {
                        let rel = (ang - start_angle).rem_euclid(TAU);
                        if rel <= *sweep + 1e-9 {
                            Some((rel / sweep).clamp(0.0, 1.0))
                        } else {
                            None
                        }
                    } else {
                        let abs_sweep = -sweep;
                        let rel = (start_angle - ang).rem_euclid(TAU);
                        if rel <= abs_sweep + 1e-9 {
                            Some((rel / abs_sweep).clamp(0.0, 1.0))
                        } else {
                            None
                        }
                    };
                    if let Some(u) = u_opt {
                        let cand = [
                            center[0] + radius * ang.cos(),
                            center[1] + radius * ang.sin(),
                            center[2],
                        ];
                        let d2 = dist_sq(pt, cand);
                        if d2 < best_d2 {
                            best_pt = cand;
                            best_u = u;
                            best_d2 = d2;
                        }
                    }
                }

                (best_pt, best_u, best_d2)
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum CurveGeometry {
    Empty,
    Line {
        start: [f64; 3],
        end: [f64; 3],
        length: f64,
    },
    Arc {
        center: [f64; 3],
        radius: f64,
        start_angle: f64,
        /// Positive CCW sweep in `(0, TAU]`.
        sweep: f64,
    },
    Circle {
        center: [f64; 3],
        radius: f64,
    },
    Ray {
        base: [f64; 3],
        dir: [f64; 3],
    },
    XLine {
        base: [f64; 3],
        dir: [f64; 3],
    },
    Polyline {
        segments: Vec<PolySegment>,
        is_closed: bool,
        fallback_point: Option<[f64; 3]>,
    },
    /// An ellipse or a spline, by its own parameter.
    Parametric(crate::param_curve::ParamCurve),
}

#[derive(Debug, Clone)]
pub struct CurveInfo {
    pub entity_type: String,
    pub is_closed: bool,
    pub normal: [f64; 3],
    pub geometry: CurveGeometry,
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot3(a, a).sqrt();
    if l > 1e-12 && l.is_finite() {
        Some([a[0] / l, a[1] / l, a[2] / l])
    } else {
        None
    }
}

fn is_default_z(n: [f64; 3]) -> bool {
    n[0].abs() <= 1e-9 && n[1].abs() <= 1e-9 && (n[2] - 1.0).abs() <= 1e-9
}

/// DXF Arbitrary Axis Algorithm: returns orthonormal `(ax, ay, az)` in WCS for a given OCS normal.
pub fn ocs_basis(normal: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let az = normalize3(normal).unwrap_or([0.0, 0.0, 1.0]);
    if is_default_z(az) {
        return ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    }
    const THRESHOLD: f64 = 1.0 / 64.0;
    let ref_axis = if az[0].abs() < THRESHOLD && az[1].abs() < THRESHOLD {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let ax = normalize3(cross3(ref_axis, az)).unwrap_or([1.0, 0.0, 0.0]);
    let ay = normalize3(cross3(az, ax)).unwrap_or([0.0, 1.0, 0.0]);
    (ax, ay, az)
}

fn ocs_to_wcs(pt: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    if is_default_z(normal) {
        return pt;
    }
    let (ax, ay, az) = ocs_basis(normal);
    [
        pt[0] * ax[0] + pt[1] * ay[0] + pt[2] * az[0],
        pt[0] * ax[1] + pt[1] * ay[1] + pt[2] * az[1],
        pt[0] * ax[2] + pt[1] * ay[2] + pt[2] * az[2],
    ]
}

fn wcs_to_ocs(pt: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    if is_default_z(normal) {
        return pt;
    }
    let (ax, ay, az) = ocs_basis(normal);
    [dot3(pt, ax), dot3(pt, ay), dot3(pt, az)]
}

fn circle_point_in_wcs(center: [f64; 3], radius: f64, angle: f64, normal: [f64; 3]) -> [f64; 3] {
    let c = angle.cos();
    let s = angle.sin();
    if is_default_z(normal) {
        return [center[0] + radius * c, center[1] + radius * s, center[2]];
    }
    let (ax, ay, _) = ocs_basis(normal);
    [
        center[0] + radius * (c * ax[0] + s * ay[0]),
        center[1] + radius * (c * ax[1] + s * ay[1]),
        center[2] + radius * (c * ax[2] + s * ay[2]),
    ]
}

fn circle_vec_in_wcs(x: f64, y: f64, normal: [f64; 3]) -> [f64; 3] {
    if is_default_z(normal) {
        return [x, y, 0.0];
    }
    let (ax, ay, _) = ocs_basis(normal);
    [
        x * ax[0] + y * ay[0],
        x * ax[1] + y * ay[1],
        x * ax[2] + y * ay[2],
    ]
}

fn dist_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    dist_sq(a, b).sqrt()
}

fn dxf_as_f64(val: &DxfValue) -> Option<f64> {
    match val {
        DxfValue::Real(r) => Some(*r),
        DxfValue::Int(n) => Some(*n as f64),
        _ => None,
    }
}

pub fn extract_curve_info(records: &[(i16, DxfValue)]) -> CurveInfo {
    let mut entity_type = String::new();
    let mut is_closed = false;
    let mut elevation = 0.0f64;
    let mut radius = 0.0f64;
    let mut start_angle = 0.0f64;
    let mut end_angle = 0.0f64;
    let mut group_10_pt: Option<[f64; 3]> = None;
    let mut group_11_pt: Option<[f64; 3]> = None;
    let mut normal = [0.0f64, 0.0, 1.0];
    let mut vertices: Vec<([f64; 3], f64)> = Vec::new();

    for (code, val) in records {
        match *code {
            0 => {
                if let DxfValue::Str(s) = val {
                    entity_type = s.to_ascii_uppercase();
                }
            }
            38 => {
                if let Some(e) = dxf_as_f64(val) {
                    elevation = e;
                }
            }
            40 => {
                if let Some(r) = dxf_as_f64(val) {
                    radius = r;
                }
            }
            50 => {
                if let Some(a) = dxf_as_f64(val) {
                    start_angle = a;
                }
            }
            51 => {
                if let Some(a) = dxf_as_f64(val) {
                    end_angle = a;
                }
            }
            70 => {
                if let DxfValue::Int(flags) = val {
                    if (flags & 1) != 0 {
                        is_closed = true;
                    }
                }
            }
            10 => {
                if let DxfValue::Point(pt) = val {
                    if group_10_pt.is_none() {
                        group_10_pt = Some(*pt);
                    }
                    vertices.push((*pt, 0.0));
                }
            }
            11 => {
                if let DxfValue::Point(pt) = val {
                    group_11_pt = Some(*pt);
                }
            }
            42 => {
                if let Some(b) = dxf_as_f64(val) {
                    if let Some(last) = vertices.last_mut() {
                        last.1 = b;
                    }
                }
            }
            210 => {
                if let DxfValue::Point(pt) = val {
                    if let Some(n) = normalize3(*pt) {
                        normal = n;
                    }
                }
            }
            _ => {}
        }
    }

    if matches!(entity_type.as_str(), "ELLIPSE" | "SPLINE" | "HELIX") {
        if let Some(curve) = crate::param_curve::ParamCurve::from_records(&entity_type, records) {
            return CurveInfo {
                entity_type,
                is_closed: curve.closed,
                normal,
                geometry: CurveGeometry::Parametric(curve),
            };
        }
    }

    match entity_type.as_str() {
        "LINE" => {
            if let (Some(start), Some(end)) = (group_10_pt, group_11_pt) {
                let length = dist(start, end);
                CurveInfo {
                    entity_type,
                    is_closed: false,
                    normal,
                    geometry: CurveGeometry::Line { start, end, length },
                }
            } else {
                CurveInfo {
                    entity_type,
                    is_closed: false,
                    normal,
                    geometry: CurveGeometry::Empty,
                }
            }
        }
        "ARC" => {
            let center = group_10_pt.unwrap_or([0.0, 0.0, 0.0]);
            let mut sweep = (end_angle - start_angle).rem_euclid(TAU);
            if sweep <= 1e-12 && (end_angle - start_angle).abs() > 1e-12 {
                sweep = TAU;
            }
            CurveInfo {
                entity_type,
                is_closed: false,
                normal,
                geometry: CurveGeometry::Arc {
                    center,
                    radius: radius.abs(),
                    start_angle,
                    sweep,
                },
            }
        }
        "CIRCLE" => {
            let center = group_10_pt.unwrap_or([0.0, 0.0, 0.0]);
            CurveInfo {
                entity_type,
                is_closed: true,
                normal,
                geometry: CurveGeometry::Circle {
                    center,
                    radius: radius.abs(),
                },
            }
        }
        "RAY" | "XLINE" => {
            let base = group_10_pt.unwrap_or([0.0, 0.0, 0.0]);
            let raw_dir = group_11_pt.unwrap_or([1.0, 0.0, 0.0]);
            let len = (raw_dir[0] * raw_dir[0] + raw_dir[1] * raw_dir[1] + raw_dir[2] * raw_dir[2]).sqrt();
            let dir = if len > GEOM_EPS && len.is_finite() {
                [raw_dir[0] / len, raw_dir[1] / len, raw_dir[2] / len]
            } else {
                [1.0, 0.0, 0.0]
            };
            let geometry = if entity_type == "RAY" {
                CurveGeometry::Ray { base, dir }
            } else {
                CurveGeometry::XLine { base, dir }
            };
            CurveInfo {
                entity_type,
                is_closed: false,
                normal,
                geometry,
            }
        }
        _ => {
            // Apply elevation for 2D LWPOLYLINE vertices if Z is zero
            if entity_type == "LWPOLYLINE" && elevation.abs() > GEOM_EPS {
                for (pt, _) in &mut vertices {
                    if pt[2].abs() <= GEOM_EPS {
                        pt[2] = elevation;
                    }
                }
            }

            // Only flag 70 closes a polyline: one that ends on its first vertex stays
            // open, with a parameter for each segment (as in the reference).

            let fallback_point = vertices.first().map(|(p, _)| *p);
            let n = vertices.len();
            let mut segments = Vec::new();
            if n >= 2 {
                let seg_count = if is_closed { n } else { n - 1 };
                segments.reserve(seg_count);
                for i in 0..seg_count {
                    let (p1, bulge) = vertices[i];
                    let (p2, _) = vertices[(i + 1) % n];
                    segments.push(PolySegment::from_vertices(p1, p2, bulge));
                }
            }

            CurveInfo {
                entity_type,
                is_closed,
                normal,
                geometry: CurveGeometry::Polyline {
                    segments,
                    is_closed,
                    fallback_point,
                },
            }
        }
    }
}

pub fn curve_start_param(info: &CurveInfo) -> f64 {
    match &info.geometry {
        CurveGeometry::Arc { start_angle, .. } => *start_angle,
        CurveGeometry::Parametric(c) => c.t0,
        CurveGeometry::Empty
        | CurveGeometry::Line { .. }
        | CurveGeometry::Circle { .. }
        | CurveGeometry::Ray { .. }
        | CurveGeometry::XLine { .. }
        | CurveGeometry::Polyline { .. } => 0.0,
    }
}

pub fn curve_end_param(info: &CurveInfo) -> f64 {
    match &info.geometry {
        CurveGeometry::Empty | CurveGeometry::Ray { .. } | CurveGeometry::XLine { .. } => 0.0,
        CurveGeometry::Line { length, .. } => *length,
        CurveGeometry::Arc {
            start_angle, sweep, ..
        } => start_angle + sweep,
        CurveGeometry::Circle { .. } => TAU,
        CurveGeometry::Polyline { segments, .. } => segments.len() as f64,
        CurveGeometry::Parametric(c) => c.t1,
    }
}

pub fn curve_start_point(info: &CurveInfo) -> [f64; 3] {
    curve_point_at_param(info, curve_start_param(info))
}

pub fn curve_end_point(info: &CurveInfo) -> [f64; 3] {
    curve_point_at_param(info, curve_end_param(info))
}

pub fn curve_point_at_param(info: &CurveInfo, param: f64) -> [f64; 3] {
    match &info.geometry {
        CurveGeometry::Empty => [0.0, 0.0, 0.0],
        CurveGeometry::Parametric(c) => c.point(param),
        CurveGeometry::Line { start, end, length } => {
            if *length <= GEOM_EPS {
                return *start;
            }
            let u = (param / length).clamp(0.0, 1.0);
            [
                start[0] + u * (end[0] - start[0]),
                start[1] + u * (end[1] - start[1]),
                start[2] + u * (end[2] - start[2]),
            ]
        }
        CurveGeometry::Arc {
            center,
            radius,
            start_angle,
            sweep,
        } => {
            let t = param.clamp(*start_angle, start_angle + sweep);
            circle_point_in_wcs(*center, *radius, t, info.normal)
        }
        CurveGeometry::Circle { center, radius } => {
            let t = param.rem_euclid(TAU);
            circle_point_in_wcs(*center, *radius, t, info.normal)
        }
        CurveGeometry::Ray { base, dir } => {
            let t = param.max(0.0);
            [base[0] + t * dir[0], base[1] + t * dir[1], base[2] + t * dir[2]]
        }
        CurveGeometry::XLine { base, dir } => {
            [base[0] + param * dir[0], base[1] + param * dir[1], base[2] + param * dir[2]]
        }
        CurveGeometry::Polyline {
            segments,
            is_closed,
            fallback_point,
        } => {
            let raw = if segments.is_empty() {
                fallback_point.unwrap_or([0.0, 0.0, 0.0])
            } else {
                let max_p = segments.len() as f64;
                let p = if *is_closed {
                    if (param - max_p).abs() <= 1e-12 {
                        segments[0].point_at_u(0.0)
                    } else {
                        let p = param.rem_euclid(max_p);
                        let idx = (p.floor() as usize).min(segments.len() - 1);
                        let u = (p - idx as f64).clamp(0.0, 1.0);
                        segments[idx].point_at_u(u)
                    }
                } else {
                    let p = param.clamp(0.0, max_p);
                    if p >= max_p {
                        segments[segments.len() - 1].point_at_u(1.0)
                    } else {
                        let idx = (p.floor() as usize).min(segments.len() - 1);
                        let u = (p - idx as f64).clamp(0.0, 1.0);
                        segments[idx].point_at_u(u)
                    }
                };
                p
            };
            if info.entity_type == "LWPOLYLINE" {
                ocs_to_wcs(raw, info.normal)
            } else {
                raw
            }
        }
    }
}

pub fn curve_first_deriv(info: &CurveInfo, param: f64) -> [f64; 3] {
    match &info.geometry {
        CurveGeometry::Empty => [1.0, 0.0, 0.0],
        CurveGeometry::Parametric(c) => c.first_deriv(param),
        // A line's derivative is the vector from its start to its end.
        CurveGeometry::Line { start, end, .. } => [end[0] - start[0], end[1] - start[1], end[2] - start[2]],
        CurveGeometry::Ray { dir, .. } | CurveGeometry::XLine { dir, .. } => *dir,
        CurveGeometry::Arc {
            radius,
            start_angle,
            sweep,
            ..
        } => {
            let t = param.clamp(*start_angle, start_angle + sweep);
            circle_vec_in_wcs(-radius * t.sin(), radius * t.cos(), info.normal)
        }
        CurveGeometry::Circle { radius, .. } => {
            let t = param.rem_euclid(TAU);
            circle_vec_in_wcs(-radius * t.sin(), radius * t.cos(), info.normal)
        }
        CurveGeometry::Polyline {
            segments,
            is_closed,
            ..
        } => {
            let raw = if segments.is_empty() {
                [1.0, 0.0, 0.0]
            } else {
                let max_p = segments.len() as f64;
                let p = if *is_closed {
                    param.rem_euclid(max_p)
                } else {
                    param.clamp(0.0, max_p)
                };
                if !*is_closed && p >= max_p {
                    segments[segments.len() - 1].first_deriv_at_u(1.0)
                } else {
                    let idx = (p.floor() as usize).min(segments.len() - 1);
                    let u = (p - idx as f64).clamp(0.0, 1.0);
                    segments[idx].first_deriv_at_u(u)
                }
            };
            if info.entity_type == "LWPOLYLINE" {
                ocs_to_wcs(raw, info.normal)
            } else {
                raw
            }
        }
    }
}

pub fn curve_second_deriv(info: &CurveInfo, param: f64) -> [f64; 3] {
    match &info.geometry {
        CurveGeometry::Parametric(c) => c.second_deriv(param),
        CurveGeometry::Empty
        | CurveGeometry::Line { .. }
        | CurveGeometry::Ray { .. }
        | CurveGeometry::XLine { .. } => [0.0, 0.0, 0.0],
        CurveGeometry::Arc {
            radius,
            start_angle,
            sweep,
            ..
        } => {
            let t = param.clamp(*start_angle, start_angle + sweep);
            circle_vec_in_wcs(-radius * t.cos(), -radius * t.sin(), info.normal)
        }
        CurveGeometry::Circle { radius, .. } => {
            let t = param.rem_euclid(TAU);
            circle_vec_in_wcs(-radius * t.cos(), -radius * t.sin(), info.normal)
        }
        CurveGeometry::Polyline {
            segments,
            is_closed,
            ..
        } => {
            let raw = if segments.is_empty() {
                [0.0, 0.0, 0.0]
            } else {
                let max_p = segments.len() as f64;
                let p = if *is_closed {
                    param.rem_euclid(max_p)
                } else {
                    param.clamp(0.0, max_p)
                };
                if !*is_closed && p >= max_p {
                    segments[segments.len() - 1].second_deriv_at_u(1.0)
                } else {
                    let idx = (p.floor() as usize).min(segments.len() - 1);
                    let u = (p - idx as f64).clamp(0.0, 1.0);
                    segments[idx].second_deriv_at_u(u)
                }
            };
            if info.entity_type == "LWPOLYLINE" {
                ocs_to_wcs(raw, info.normal)
            } else {
                raw
            }
        }
    }
}

pub fn curve_total_length(info: &CurveInfo) -> f64 {
    match &info.geometry {
        CurveGeometry::Empty | CurveGeometry::Ray { .. } | CurveGeometry::XLine { .. } => 0.0,
        CurveGeometry::Line { length, .. } => *length,
        CurveGeometry::Arc { radius, sweep, .. } => radius * sweep,
        CurveGeometry::Circle { radius, .. } => TAU * radius,
        CurveGeometry::Polyline { segments, .. } => segments.iter().map(PolySegment::length).sum(),
        CurveGeometry::Parametric(c) => c.length(),
    }
}

pub fn curve_dist_at_param(info: &CurveInfo, param: f64) -> f64 {
    match &info.geometry {
        CurveGeometry::Empty => 0.0,
        CurveGeometry::Parametric(c) => c.length_between(c.t0, param.clamp(c.t0, c.t1)),
        CurveGeometry::Line { length, .. } => param.clamp(0.0, *length),
        CurveGeometry::Ray { .. } => param.max(0.0),
        CurveGeometry::XLine { .. } => param,
        CurveGeometry::Arc {
            radius,
            start_angle,
            sweep,
            ..
        } => {
            let rel = (param - start_angle).clamp(0.0, *sweep);
            radius * rel
        }
        CurveGeometry::Circle { radius, .. } => radius * param.clamp(0.0, TAU),
        CurveGeometry::Polyline { segments, .. } => {
            if segments.is_empty() || param <= 0.0 {
                return 0.0;
            }
            let max_p = segments.len() as f64;
            let p = param.clamp(0.0, max_p);
            let full_segs = (p.floor() as usize).min(segments.len());
            let frac = p - full_segs as f64;
            let mut acc = 0.0;
            for seg in &segments[..full_segs] {
                acc += seg.length();
            }
            if frac > 0.0 && full_segs < segments.len() {
                acc += frac * segments[full_segs].length();
            }
            acc
        }
    }
}

pub fn curve_param_at_dist(info: &CurveInfo, dist_val: f64) -> f64 {
    match &info.geometry {
        CurveGeometry::Empty => 0.0,
        CurveGeometry::Parametric(c) => c.param_at_dist(dist_val),
        CurveGeometry::Line { length, .. } => dist_val.clamp(0.0, *length),
        CurveGeometry::Ray { .. } => dist_val.max(0.0),
        CurveGeometry::XLine { .. } => dist_val,
        CurveGeometry::Arc {
            radius,
            start_angle,
            sweep,
            ..
        } => {
            if *radius <= GEOM_EPS {
                return *start_angle;
            }
            let total = radius * sweep;
            let d = dist_val.clamp(0.0, total);
            start_angle + d / radius
        }
        CurveGeometry::Circle { radius, .. } => {
            if *radius <= GEOM_EPS {
                return 0.0;
            }
            let total = TAU * radius;
            let d = dist_val.clamp(0.0, total);
            d / radius
        }
        CurveGeometry::Polyline { segments, .. } => {
            if segments.is_empty() || dist_val <= 0.0 {
                return 0.0;
            }
            let mut acc = 0.0;
            for (i, seg) in segments.iter().enumerate() {
                let seg_len = seg.length();
                if acc + seg_len >= dist_val {
                    let frac = if seg_len > GEOM_EPS {
                        ((dist_val - acc) / seg_len).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    return i as f64 + frac;
                }
                acc += seg_len;
            }
            segments.len() as f64
        }
    }
}

pub fn curve_point_at_dist(info: &CurveInfo, dist_val: f64) -> [f64; 3] {
    let param = curve_param_at_dist(info, dist_val);
    curve_point_at_param(info, param)
}

/// Returns `(closest_point, param_at_closest_point)`.
pub fn curve_closest_point_and_param(info: &CurveInfo, pt: [f64; 3]) -> ([f64; 3], f64) {
    match &info.geometry {
        CurveGeometry::Empty => (pt, 0.0),
        CurveGeometry::Parametric(c) => c.closest(pt),
        CurveGeometry::Line { start, end, length } => {
            if *length <= GEOM_EPS {
                return (*start, 0.0);
            }
            let vx = end[0] - start[0];
            let vy = end[1] - start[1];
            let vz = end[2] - start[2];
            let len_sq = vx * vx + vy * vy + vz * vz;
            let u = (((pt[0] - start[0]) * vx + (pt[1] - start[1]) * vy + (pt[2] - start[2]) * vz)
                / len_sq)
                .clamp(0.0, 1.0);
            let proj = [
                start[0] + u * vx,
                start[1] + u * vy,
                start[2] + u * vz,
            ];
            (proj, u * length)
        }
        CurveGeometry::Arc {
            center,
            radius,
            start_angle,
            sweep,
        } => {
            let p_start = circle_point_in_wcs(*center, *radius, *start_angle, info.normal);
            let end_ang = start_angle + sweep;
            let p_end = circle_point_in_wcs(*center, *radius, end_ang, info.normal);

            let mut best_pt = p_start;
            let mut best_param = *start_angle;
            let mut best_d2 = dist_sq(pt, p_start);

            let d2_end = dist_sq(pt, p_end);
            if d2_end < best_d2 {
                best_pt = p_end;
                best_param = end_ang;
                best_d2 = d2_end;
            }

            let (ax, ay, _) = ocs_basis(info.normal);
            let rel_v = [pt[0] - center[0], pt[1] - center[1], pt[2] - center[2]];
            let dx = dot3(rel_v, ax);
            let dy = dot3(rel_v, ay);
            if dx * dx + dy * dy > 1e-18 {
                let ang = dy.atan2(dx);
                let rel = (ang - start_angle).rem_euclid(TAU);
                if rel <= *sweep + 1e-9 {
                    let clamped_rel = rel.clamp(0.0, *sweep);
                    let t = start_angle + clamped_rel;
                    let cand = circle_point_in_wcs(*center, *radius, t, info.normal);
                    let d2 = dist_sq(pt, cand);
                    if d2 < best_d2 {
                        best_pt = cand;
                        best_param = t;
                    }
                }
            }

            (best_pt, best_param)
        }
        CurveGeometry::Circle { center, radius } => {
            let (ax, ay, _) = ocs_basis(info.normal);
            let rel_v = [pt[0] - center[0], pt[1] - center[1], pt[2] - center[2]];
            let dx = dot3(rel_v, ax);
            let dy = dot3(rel_v, ay);
            let t = if dx * dx + dy * dy > 1e-18 {
                dy.atan2(dx).rem_euclid(TAU)
            } else {
                0.0
            };
            let cand = circle_point_in_wcs(*center, *radius, t, info.normal);
            (cand, t)
        }
        CurveGeometry::Ray { base, dir } => {
            let t = ((pt[0] - base[0]) * dir[0]
                + (pt[1] - base[1]) * dir[1]
                + (pt[2] - base[2]) * dir[2])
                .max(0.0);
            ([base[0] + t * dir[0], base[1] + t * dir[1], base[2] + t * dir[2]], t)
        }
        CurveGeometry::XLine { base, dir } => {
            let t = (pt[0] - base[0]) * dir[0]
                + (pt[1] - base[1]) * dir[1]
                + (pt[2] - base[2]) * dir[2];
            ([base[0] + t * dir[0], base[1] + t * dir[1], base[2] + t * dir[2]], t)
        }
        CurveGeometry::Polyline {
            segments,
            fallback_point,
            ..
        } => {
            let is_lw = info.entity_type == "LWPOLYLINE";
            let q = if is_lw { wcs_to_ocs(pt, info.normal) } else { pt };
            if segments.is_empty() {
                let fp = fallback_point.unwrap_or(q);
                return (if is_lw { ocs_to_wcs(fp, info.normal) } else { fp }, 0.0);
            }
            let mut best_pt = segments[0].point_at_u(0.0);
            let mut best_param = 0.0;
            let mut best_d2 = f64::MAX;
            for (i, seg) in segments.iter().enumerate() {
                let (cand, u, d2) = seg.closest_point(q);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_pt = cand;
                    best_param = i as f64 + u;
                }
            }
            (if is_lw { ocs_to_wcs(best_pt, info.normal) } else { best_pt }, best_param)
        }
    }
}

pub fn curve_closest_point_to(info: &CurveInfo, pt: [f64; 3]) -> [f64; 3] {
    curve_closest_point_and_param(info, pt).0
}

pub fn curve_dist_in_range(info: &CurveInfo, dist_val: f64) -> bool {
    if matches!(info.geometry, CurveGeometry::Empty) || !dist_val.is_finite() {
        return false;
    }
    match &info.geometry {
        CurveGeometry::Ray { .. } => dist_val >= -1e-9,
        CurveGeometry::XLine { .. } => true,
        _ => {
            let total = curve_total_length(info);
            dist_val >= -1e-9 && dist_val <= total + 1e-9
        }
    }
}

pub fn curve_param_in_range(info: &CurveInfo, param: f64, allow_periodic_wrap: bool) -> bool {
    if matches!(info.geometry, CurveGeometry::Empty) || !param.is_finite() {
        return false;
    }
    match &info.geometry {
        CurveGeometry::Ray { .. } => return param >= -1e-9,
        CurveGeometry::XLine { .. } => return true,
        _ => {}
    }
    // Only a circle takes any parameter; a closed polyline, periodic as well, does not.
    let full_ellipse = matches!(&info.geometry, CurveGeometry::Parametric(c) if c.periodic && matches!(c.kind, crate::param_curve::ParamKind::Ellipse { .. }));
    if allow_periodic_wrap && (full_ellipse || matches!(info.geometry, CurveGeometry::Circle { .. })) {
        return true;
    }
    let start = curve_start_param(info);
    let end = curve_end_param(info);
    param >= start - 1e-9 && param <= end + 1e-9
}

pub fn curve_closest_point_to_ext(info: &CurveInfo, pt: [f64; 3], extend: bool) -> [f64; 3] {
    if !extend {
        return curve_closest_point_to(info, pt);
    }
    match &info.geometry {
        CurveGeometry::Line { start, end, length } => {
            if *length <= GEOM_EPS {
                return *start;
            }
            let vx = end[0] - start[0];
            let vy = end[1] - start[1];
            let vz = end[2] - start[2];
            let len_sq = vx * vx + vy * vy + vz * vz;
            let u = ((pt[0] - start[0]) * vx
                + (pt[1] - start[1]) * vy
                + (pt[2] - start[2]) * vz)
                / len_sq;
            [
                start[0] + u * vx,
                start[1] + u * vy,
                start[2] + u * vz,
            ]
        }
        CurveGeometry::Ray { base, dir } => {
            let t = (pt[0] - base[0]) * dir[0]
                + (pt[1] - base[1]) * dir[1]
                + (pt[2] - base[2]) * dir[2];
            [base[0] + t * dir[0], base[1] + t * dir[1], base[2] + t * dir[2]]
        }
        CurveGeometry::Arc { center, radius, .. } => {
            let (ax, ay, _) = ocs_basis(info.normal);
            let rel_v = [pt[0] - center[0], pt[1] - center[1], pt[2] - center[2]];
            let dx = dot3(rel_v, ax);
            let dy = dot3(rel_v, ay);
            let ang = if dx * dx + dy * dy > 1e-18 {
                dy.atan2(dx)
            } else {
                0.0
            };
            circle_point_in_wcs(*center, *radius, ang, info.normal)
        }
        CurveGeometry::Polyline {
            segments,
            is_closed: false,
            ..
        } if !segments.is_empty() => {
            let mut best = curve_closest_point_to(info, pt);
            let mut best_d2 = dist_sq(pt, best);
            // Extend first straight segment backward (u <= 1.0)
            if let PolySegment::Line { p1, p2, length } = &segments[0] {
                if *length > GEOM_EPS {
                    let vx = p2[0] - p1[0];
                    let vy = p2[1] - p1[1];
                    let vz = p2[2] - p1[2];
                    let u = (((pt[0] - p1[0]) * vx + (pt[1] - p1[1]) * vy + (pt[2] - p1[2]) * vz)
                        / (vx * vx + vy * vy + vz * vz))
                        .min(1.0);
                    let cand = [p1[0] + u * vx, p1[1] + u * vy, p1[2] + u * vz];
                    let d2 = dist_sq(pt, cand);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best = cand;
                    }
                }
            }
            // Extend last straight segment forward (u >= 0.0)
            if let PolySegment::Line { p1, p2, length } = &segments[segments.len() - 1] {
                if *length > GEOM_EPS {
                    let vx = p2[0] - p1[0];
                    let vy = p2[1] - p1[1];
                    let vz = p2[2] - p1[2];
                    let u = (((pt[0] - p1[0]) * vx + (pt[1] - p1[1]) * vy + (pt[2] - p1[2]) * vz)
                        / (vx * vx + vy * vy + vz * vz))
                        .max(0.0);
                    let cand = [p1[0] + u * vx, p1[1] + u * vy, p1[2] + u * vz];
                    if dist_sq(pt, cand) < best_d2 {
                        best = cand;
                    }
                }
            }
            best
        }
        _ => curve_closest_point_to(info, pt),
    }
}

/// Returns `Some(param)` if `pt` lies on the curve within tolerance, else `None`.
pub fn curve_param_at_point(info: &CurveInfo, pt: [f64; 3]) -> Option<f64> {
    if matches!(info.geometry, CurveGeometry::Empty) {
        return None;
    }
    let (closest, param) = curve_closest_point_and_param(info, pt);
    let scale = curve_total_length(info).max(1.0);
    let tol = 1e-5 * scale.min(1000.0);
    if dist(pt, closest) <= tol {
        Some(param)
    } else {
        None
    }
}

/// Returns `Some(dist)` if `pt` lies on the curve within tolerance, else `None`.
pub fn curve_dist_at_point(info: &CurveInfo, pt: [f64; 3]) -> Option<f64> {
    let param = curve_param_at_point(info, pt)?;
    Some(curve_dist_at_param(info, param))
}

pub fn curve_area(info: &CurveInfo) -> f64 {
    match &info.geometry {
        CurveGeometry::Empty
        | CurveGeometry::Line { .. }
        | CurveGeometry::Ray { .. }
        | CurveGeometry::XLine { .. } => 0.0,
        CurveGeometry::Parametric(c) => c.area(),
        CurveGeometry::Circle { radius, .. } => std::f64::consts::PI * radius * radius,
        CurveGeometry::Arc { radius, sweep, .. } => {
            // Circular segment area enclosed by arc and its chord
            (0.5 * radius * radius * (sweep - sweep.sin())).abs()
        }
        CurveGeometry::Polyline { segments, .. } => {
            if segments.is_empty() {
                return 0.0;
            }
            let mut signed_area = 0.0;
            for seg in segments {
                match seg {
                    PolySegment::Line { p1, p2, .. } => {
                        signed_area += 0.5 * (p1[0] * p2[1] - p2[0] * p1[1]);
                    }
                    PolySegment::Arc {
                        p1,
                        p2,
                        radius,
                        sweep,
                        ..
                    } => {
                        signed_area += 0.5 * (p1[0] * p2[1] - p2[0] * p1[1]);
                        // Positive (CCW) bulge bows right of p1->p2 (outward for CCW loop),
                        // negative (CW) bulge bows left (inward for CCW loop).
                        signed_area += 0.5 * radius * radius * (sweep - sweep.sin());
                    }
                }
            }
            // If open, close the chord from last endpoint back to first start point
            if !info.is_closed {
                let first = segments[0].point_at_u(0.0);
                let last = segments[segments.len() - 1].point_at_u(1.0);
                signed_area += 0.5 * (last[0] * first[1] - first[0] * last[1]);
            }
            signed_area.abs()
        }
    }
}

pub fn curve_is_periodic(info: &CurveInfo) -> bool {
    match &info.geometry {
        CurveGeometry::Circle { .. } => true,
        CurveGeometry::Polyline { is_closed, segments, .. } => *is_closed && !segments.is_empty(),
        CurveGeometry::Parametric(c) => c.periodic,
        _ => false,
    }
}

/// The types the reference treats as curves for `vlax-curve-*`.
pub fn is_curve_type(entity_type: &str) -> bool {
    matches!(
        entity_type,
        "LINE" | "ARC" | "CIRCLE" | "LWPOLYLINE" | "POLYLINE" | "SPLINE" | "ELLIPSE" | "XLINE" | "RAY" | "LEADER" | "HELIX"
    )
}

/// Fit a plane `(normal, origin)` from 3D points; returns `None` if fewer than 3 non-collinear points.
fn fit_plane(pts: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3])> {
    if pts.len() < 3 {
        return None;
    }
    let p0 = pts[0];
    let mut u_opt = None;
    for p in &pts[1..] {
        if let Some(u) = normalize3([p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]]) {
            u_opt = Some(u);
            break;
        }
    }
    let u = u_opt?;
    for p in &pts[1..] {
        let d = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
        if let Some(n) = normalize3(cross3(u, d)) {
            return Some((n, p0));
        }
    }
    None
}

fn polyline_sample_points(segments: &[PolySegment], is_lw: bool, normal: [f64; 3]) -> Vec<[f64; 3]> {
    let mut pts = Vec::with_capacity(segments.len() + 1);
    for (i, seg) in segments.iter().enumerate() {
        let p1 = seg.point_at_u(0.0);
        if i == 0 {
            pts.push(if is_lw { ocs_to_wcs(p1, normal) } else { p1 });
        }
        if matches!(seg, PolySegment::Arc { .. }) {
            let pm = seg.point_at_u(0.5);
            pts.push(if is_lw { ocs_to_wcs(pm, normal) } else { pm });
        }
        let p2 = seg.point_at_u(1.0);
        pts.push(if is_lw { ocs_to_wcs(p2, normal) } else { p2 });
    }
    pts
}

/// The normal of a planar curve's plane and a point on it.
fn curve_plane(info: &CurveInfo) -> ([f64; 3], [f64; 3]) {
    match &info.geometry {
        CurveGeometry::Line { start, .. } => (info.normal, *start),
        CurveGeometry::Ray { base, .. } | CurveGeometry::XLine { base, .. } => (info.normal, *base),
        CurveGeometry::Arc { center, .. } | CurveGeometry::Circle { center, .. } => (info.normal, *center),
        CurveGeometry::Polyline { segments, fallback_point, .. } => {
            let is_lw = info.entity_type == "LWPOLYLINE";
            if is_lw {
                let raw = match segments.first() {
                    Some(PolySegment::Line { p1, .. }) | Some(PolySegment::Arc { p1, .. }) => *p1,
                    None => fallback_point.unwrap_or([0.0; 3]),
                };
                (info.normal, ocs_to_wcs(raw, info.normal))
            } else {
                let pts = polyline_sample_points(segments, false, info.normal);
                if let Some((n, o)) = fit_plane(&pts) {
                    (n, o)
                } else {
                    (info.normal, pts.first().copied().or(*fallback_point).unwrap_or([0.0; 3]))
                }
            }
        }
        CurveGeometry::Parametric(c) => {
            if let Some((o, _, _, n)) = c.plane_basis() {
                (n, o)
            } else {
                (info.normal, c.start_point())
            }
        }
        CurveGeometry::Empty => ([0.0, 0.0, 1.0], [0.0; 3]),
    }
}

/// `vlax-curve-getClosestPointToProjection`: the point is moved along `dir` onto
/// the curve's plane, then the closest point of the curve is taken. `None` when
/// `dir` lies in the plane.
pub fn curve_closest_point_to_projection(info: &CurveInfo, pt: [f64; 3], dir: [f64; 3], extend: bool) -> Option<[f64; 3]> {
    let (n, origin) = match &info.geometry {
        // A line has no plane of its own: use the plane through it that holds `dir`'s
        // normal component, i.e. project onto the plane of the line and Z.
        CurveGeometry::Line { start, end, .. } => {
            let d = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
            if d[2].abs() <= GEOM_EPS {
                ([0.0, 0.0, 1.0], *start)
            } else {
                return Some(curve_closest_point_to_ext(info, pt, false));
            }
        }
        _ => curve_plane(info),
    };
    let dn = dir[0] * n[0] + dir[1] * n[1] + dir[2] * n[2];
    if dn.abs() <= GEOM_EPS {
        return None;
    }
    let t = ((origin[0] - pt[0]) * n[0] + (origin[1] - pt[1]) * n[1] + (origin[2] - pt[2]) * n[2]) / dn;
    let on_plane = [pt[0] + t * dir[0], pt[1] + t * dir[1], pt[2] + t * dir[2]];
    // The reference stays on the curve here even with `extend`.
    let _ = extend;
    Some(curve_closest_point_to_ext(info, on_plane, false))
}

pub fn curve_is_planar(info: &CurveInfo) -> bool {
    match &info.geometry {
        CurveGeometry::Empty => false,
        CurveGeometry::Parametric(c) => c.is_planar(),
        CurveGeometry::Polyline { segments, .. } => {
            if info.entity_type == "LWPOLYLINE" {
                return true;
            }
            let pts = polyline_sample_points(segments, false, info.normal);
            if pts.len() <= 3 {
                return true;
            }
            let Some((n, origin)) = fit_plane(&pts) else {
                return true;
            };
            pts.iter()
                .all(|p| dot3([p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]], n).abs() <= 1e-6)
        }
        _ => true,
    }
}
