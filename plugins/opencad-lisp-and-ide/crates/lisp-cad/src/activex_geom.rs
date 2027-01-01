//! Additional core ActiveX geometry APIs:
//! - Space `Add*` constructors: `AddEllipse`, `AddRay`, `AddXline`, `AddSolid`,
//!   `Add3DFace`, `AddPolyline`, `Add3DPoly`, `AddSpline`, `AddAttribute`, `AddLeader`.
//! - Entity properties for `LINE`, `RAY`, `XLINE`, `ELLIPSE`, and `SPLINE`.
//! - Entity methods: `ArrayRectangular`, `ArrayPolar`, `Rotate3D`, `Mirror3D`,
//!   `Offset`, and `IntersectWith`.

use std::f64::consts::TAU;

use lisp_core::{LispError, SafeArray, Value};

use crate::activex::{
    copy_entity, dxf_f64, dxf_i64, dxf_pt, dxf_str, is_vla_released, make_sequence, mark_vla_alive,
    pt_to_lisp, set_dxf_code, transform_entity, transform_records, val_to_f64, val_to_point,
};
use crate::activex_items::vlax_bool;
use crate::bridge::{CadBridge, DxfValue};
use crate::curve;

// ---------------------------------------------------------------------------
// Space Add* methods
// ---------------------------------------------------------------------------

pub(crate) fn is_space_method(method_upper: &str) -> bool {
    matches!(
        method_upper,
        "ADDELLIPSE"
            | "ADDRAY"
            | "ADDXLINE"
            | "ADDSOLID"
            | "ADD3DFACE"
            | "ADDPOLYLINE"
            | "ADD3DPOLY"
            | "ADDSPLINE"
            | "ADDATTRIBUTE"
            | "ADDLEADER"
    )
}

fn parse_flat_3d_points(val: &Value, method: &str, min_pts: usize) -> Result<Vec<[f64; 3]>, LispError> {
    let nums = val.to_vec().ok_or_else(|| LispError::TypeError {
        expected: "3D coordinate list",
        actual: val.to_string(),
    })?;
    if nums.len() < min_pts * 3 || nums.len() % 3 != 0 {
        return Err(LispError::Cad(format!(
            "{method} requires a list of at least {min_pts} 3D points (multiple of 3 numbers)"
        )));
    }
    let mut pts = Vec::with_capacity(nums.len() / 3);
    for chunk in nums.chunks(3) {
        let x = val_to_f64(&chunk[0])?;
        let y = val_to_f64(&chunk[1])?;
        let z = val_to_f64(&chunk[2])?;
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return Err(LispError::Cad(format!("{method}: non-finite coordinate")));
        }
        pts.push([x, y, z]);
    }
    Ok(pts)
}

fn normalize_vec3(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        None
    } else {
        Some([v[0] / len, v[1] / len, v[2] / len])
    }
}

pub(crate) fn invoke_space_method(
    br: &mut dyn CadBridge,
    method_upper: &str,
    extra: &[Value],
) -> Option<Result<Value, LispError>> {
    if !is_space_method(method_upper) {
        return None;
    }
    Some(match method_upper {
        "ADDELLIPSE" => {
            if extra.len() != 3 {
                return Some(Err(LispError::WrongArgCount {
                    expected: "3 (center major-axis radius-ratio)",
                    actual: extra.len(),
                }));
            }
            let center = match val_to_point(&extra[0]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let major = match val_to_point(&extra[1]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            if normalize_vec3(major).is_none() {
                return Some(Err(LispError::Cad(
                    "AddEllipse: major axis vector must be non-zero".into(),
                )));
            }
            let ratio = match val_to_f64(&extra[2]) {
                Ok(r) => r,
                Err(e) => return Some(Err(e)),
            };
            if !ratio.is_finite() || ratio <= 0.0 || ratio > 1.0 {
                return Some(Err(LispError::Cad(format!(
                    "AddEllipse: radius ratio must be in (0, 1], got {ratio}"
                ))));
            }
            br.ent_make(&[
                (0, DxfValue::Str("ELLIPSE".into())),
                (10, DxfValue::Point(center)),
                (11, DxfValue::Point(major)),
                (40, DxfValue::Real(ratio)),
                (41, DxfValue::Real(0.0)),
                (42, DxfValue::Real(TAU)),
            ])
            .map(Value::VlaObject)
            .map_err(LispError::Cad)
        }
        "ADDRAY" | "ADDXLINE" => {
            if extra.len() != 2 {
                return Some(Err(LispError::WrongArgCount {
                    expected: "2 (point1 point2)",
                    actual: extra.len(),
                }));
            }
            let p1 = match val_to_point(&extra[0]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let p2 = match val_to_point(&extra[1]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let Some(dir) = normalize_vec3([p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]]) else {
                return Some(Err(LispError::Cad(format!(
                    "{method_upper}: points must be distinct"
                ))));
            };
            let dxf_type = if method_upper == "ADDRAY" { "RAY" } else { "XLINE" };
            br.ent_make(&[
                (0, DxfValue::Str(dxf_type.into())),
                (10, DxfValue::Point(p1)),
                (11, DxfValue::Point(dir)),
            ])
            .map(Value::VlaObject)
            .map_err(LispError::Cad)
        }
        "ADDSOLID" | "ADD3DFACE" => {
            if extra.len() < 3 || extra.len() > 4 {
                return Some(Err(LispError::WrongArgCount {
                    expected: "3 or 4 (pt1 pt2 pt3 [pt4])",
                    actual: extra.len(),
                }));
            }
            let p1 = match val_to_point(&extra[0]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let p2 = match val_to_point(&extra[1]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let p3 = match val_to_point(&extra[2]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let p4 = match extra.get(3) {
                Some(v) => match val_to_point(v) {
                    Ok(p) => p,
                    Err(e) => return Some(Err(e)),
                },
                None => p3,
            };
            let dxf_type = if method_upper == "ADDSOLID" {
                "SOLID"
            } else {
                "3DFACE"
            };
            br.ent_make(&[
                (0, DxfValue::Str(dxf_type.into())),
                (10, DxfValue::Point(p1)),
                (11, DxfValue::Point(p2)),
                (12, DxfValue::Point(p3)),
                (13, DxfValue::Point(p4)),
            ])
            .map(Value::VlaObject)
            .map_err(LispError::Cad)
        }
        "ADDPOLYLINE" | "ADD3DPOLY" => {
            if extra.len() != 1 {
                return Some(Err(LispError::WrongArgCount {
                    expected: "1 (3D-vertex-list)",
                    actual: extra.len(),
                }));
            }
            let pts = match parse_flat_3d_points(&extra[0], method_upper, 2) {
                Ok(pts) => pts,
                Err(e) => return Some(Err(e)),
            };
            let is_3d = method_upper == "ADD3DPOLY";
            let poly_flags = if is_3d { 8 } else { 0 };
            let vtx_flags = if is_3d { 32 } else { 0 };
            // A 2D polyline lies at one height, which its own point gives.
            let elevation = if is_3d { 0.0 } else { pts[0][2] };
            let mut lists = vec![vec![
                (0, DxfValue::Str("POLYLINE".into())),
                (66, DxfValue::Int(1)),
                (70, DxfValue::Int(poly_flags)),
                (10, DxfValue::Point([0.0, 0.0, elevation])),
            ]];
            lists.extend(pts.into_iter().map(|pt| {
                vec![
                    (0, DxfValue::Str("VERTEX".into())),
                    (10, DxfValue::Point(if is_3d { pt } else { [pt[0], pt[1], elevation] })),
                    (70, DxfValue::Int(vtx_flags)),
                ]
            }));
            make_sequence(br, &lists).map(Value::VlaObject)
        }
        "ADDSPLINE" => {
            if extra.len() != 3 {
                return Some(Err(LispError::WrongArgCount {
                    expected: "3 (fit-points start-tangent end-tangent)",
                    actual: extra.len(),
                }));
            }
            let pts = match parse_flat_3d_points(&extra[0], "AddSpline", 2) {
                Ok(pts) => pts,
                Err(e) => return Some(Err(e)),
            };
            let start_tan = match val_to_point(&extra[1]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let end_tan = match val_to_point(&extra[2]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let mut elist = vec![
                (0, DxfValue::Str("SPLINE".into())),
                (70, DxfValue::Int(8)),
                (71, DxfValue::Int(3)),
                (74, DxfValue::Int(pts.len() as i64)),
                (12, DxfValue::Point(start_tan)),
                (13, DxfValue::Point(end_tan)),
            ];
            for pt in pts {
                elist.push((11, DxfValue::Point(pt)));
            }
            br.ent_make(&elist)
                .map(Value::VlaObject)
                .map_err(LispError::Cad)
        }
        "ADDATTRIBUTE" => {
            if extra.len() != 6 {
                return Some(Err(LispError::WrongArgCount {
                    expected: "6 (height mode prompt insertion-point tag value)",
                    actual: extra.len(),
                }));
            }
            let height = match val_to_f64(&extra[0]) {
                Ok(h) => h,
                Err(e) => return Some(Err(e)),
            };
            if !height.is_finite() || height <= 0.0 {
                return Some(Err(LispError::Cad(format!(
                    "AddAttribute: invalid height {height}"
                ))));
            }
            let mode = match &extra[1] {
                Value::Int(n) if (0..=63).contains(n) => *n,
                Value::Int(n) => {
                    return Some(Err(LispError::Cad(format!(
                        "AddAttribute: mode flags must be in 0..=63, got {n}"
                    ))))
                }
                other => {
                    return Some(Err(LispError::TypeError {
                        expected: "integer attribute mode",
                        actual: other.to_string(),
                    }))
                }
            };
            let prompt = match &extra[2] {
                Value::Str(s) => s.clone(),
                other => {
                    return Some(Err(LispError::TypeError {
                        expected: "string (prompt)",
                        actual: other.to_string(),
                    }))
                }
            };
            let pt = match val_to_point(&extra[3]) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let tag = match &extra[4] {
                Value::Str(s) => s.clone(),
                other => {
                    return Some(Err(LispError::TypeError {
                        expected: "string (tag)",
                        actual: other.to_string(),
                    }))
                }
            };
            let value = match &extra[5] {
                Value::Str(s) => s.clone(),
                other => {
                    return Some(Err(LispError::TypeError {
                        expected: "string (value)",
                        actual: other.to_string(),
                    }))
                }
            };
            br.ent_make(&[
                (0, DxfValue::Str("ATTDEF".into())),
                (10, DxfValue::Point(pt)),
                (40, DxfValue::Real(height)),
                (1, DxfValue::Str(value)),
                (3, DxfValue::Str(prompt)),
                (2, DxfValue::Str(tag)),
                (70, DxfValue::Int(mode)),
            ])
            .map(Value::VlaObject)
            .map_err(LispError::Cad)
        }
        "ADDLEADER" => {
            if extra.len() != 3 {
                return Some(Err(LispError::WrongArgCount {
                    expected: "3 (points annotation leader-type)",
                    actual: extra.len(),
                }));
            }
            let pts = match parse_flat_3d_points(&extra[0], "AddLeader", 2) {
                Ok(pts) => pts,
                Err(e) => return Some(Err(e)),
            };
            let ann_handle = match &extra[1] {
                Value::Nil => None,
                Value::VlaObject(h) => Some(*h),
                other => {
                    return Some(Err(LispError::TypeError {
                        expected: "vla-object or nil (annotation)",
                        actual: other.to_string(),
                    }))
                }
            };
            let leader_type = match &extra[2] {
                Value::Int(n) if (0..=3).contains(n) => *n,
                Value::Int(n) => {
                    return Some(Err(LispError::Cad(format!(
                        "AddLeader: leader type must be 0..=3, got {n}"
                    ))))
                }
                other => {
                    return Some(Err(LispError::TypeError {
                        expected: "integer (leader type 0..=3)",
                        actual: other.to_string(),
                    }))
                }
            };
            let has_arrow = if leader_type >= 2 { 1 } else { 0 };
            let is_spline = if leader_type == 1 || leader_type == 3 {
                1
            } else {
                0
            };
            let mut elist = vec![
                (0, DxfValue::Str("LEADER".into())),
                (71, DxfValue::Int(has_arrow)),
                (72, DxfValue::Int(is_spline)),
                (76, DxfValue::Int(pts.len() as i64)),
            ];
            for pt in pts {
                elist.push((10, DxfValue::Point(pt)));
            }
            if let Some(h) = ann_handle {
                let recs = match br.ent_get(h, None) {
                    Ok(recs) => recs,
                    Err(e) => return Some(Err(LispError::Cad(e))),
                };
                let kind = match dxf_str(&recs, 0).unwrap_or("") {
                    "MTEXT" => 0,
                    "TOLERANCE" => 1,
                    "INSERT" => 2,
                    other => {
                        return Some(Err(LispError::Cad(format!(
                            "AddLeader: the annotation must be an MText, a Tolerance or a block reference, not {other}"
                        ))))
                    }
                };
                elist.push((73, DxfValue::Int(kind)));
                elist.push((340, DxfValue::Handle(h)));
            }
            br.ent_make(&elist)
                .map(Value::VlaObject)
                .map_err(LispError::Cad)
        }
        _ => unreachable!(),
    })
}

// ---------------------------------------------------------------------------
// Additional Entity properties (LINE, RAY, XLINE, ELLIPSE, SPLINE)
// ---------------------------------------------------------------------------

pub(crate) fn has_entity_property(etype: &str, prop_upper: &str, check_writable: bool) -> bool {
    let rw = match etype {
        "RAY" | "XLINE" => matches!(prop_upper, "DIRECTIONVECTOR" | "SECONDPOINT"),
        "ELLIPSE" => matches!(
            prop_upper,
            "MAJORAXIS"
                | "RADIUSRATIO"
                | "STARTANGLE"
                | "ENDANGLE"
                | "STARTPARAMETER"
                | "ENDPARAMETER"
        ),
        _ => false,
    };
    if check_writable {
        return rw;
    }
    let ro = match etype {
        "LINE" => matches!(prop_upper, "ANGLE" | "DELTA"),
        "SPLINE" => matches!(
            prop_upper,
            "DEGREE"
                | "CONTROLPOINTS"
                | "FITPOINTS"
                | "NUMBEROFCONTROLPOINTS"
                | "NUMBEROFFITPOINTS"
                | "CLOSED"
        ),
        _ => false,
    };
    rw || ro
}

/// The angle of a direction after its part across the major axis is scaled by
/// `ratio`, whole turns kept: with the radius ratio of an ellipse it turns a
/// parameter into the angle seen from the center, with its inverse back again.
fn stretch_angle(angle: f64, ratio: f64) -> f64 {
    let turns = (angle / TAU).floor() * TAU;
    let (s, c) = (angle - turns).sin_cos();
    turns + (s * ratio).atan2(c).rem_euclid(TAU)
}

pub(crate) fn get_entity_property(
    records: &[(i16, DxfValue)],
    etype: &str,
    prop_upper: &str,
) -> Option<Value> {
    match (etype, prop_upper) {
        ("LINE", "ANGLE") => {
            let p1 = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let p2 = dxf_pt(records, 11).unwrap_or([0.0; 3]);
            Some(Value::Real((p2[1] - p1[1]).atan2(p2[0] - p1[0]).rem_euclid(TAU)))
        }
        ("LINE", "DELTA") => {
            let p1 = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let p2 = dxf_pt(records, 11).unwrap_or([0.0; 3]);
            Some(pt_to_lisp([p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]]))
        }
        ("RAY" | "XLINE", "DIRECTIONVECTOR") => {
            let dir = dxf_pt(records, 11).unwrap_or([1.0, 0.0, 0.0]);
            Some(pt_to_lisp(dir))
        }
        ("RAY" | "XLINE", "SECONDPOINT") => {
            let base = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let dir = dxf_pt(records, 11).unwrap_or([1.0, 0.0, 0.0]);
            Some(pt_to_lisp([
                base[0] + dir[0],
                base[1] + dir[1],
                base[2] + dir[2],
            ]))
        }
        ("ELLIPSE", "MAJORAXIS") => {
            let major = dxf_pt(records, 11).unwrap_or([1.0, 0.0, 0.0]);
            Some(pt_to_lisp(major))
        }
        ("ELLIPSE", "RADIUSRATIO") => Some(Value::Real(dxf_f64(records, 40).unwrap_or(1.0))),
        ("ELLIPSE", "STARTPARAMETER") => Some(Value::Real(dxf_f64(records, 41).unwrap_or(0.0))),
        ("ELLIPSE", "ENDPARAMETER") => Some(Value::Real(dxf_f64(records, 42).unwrap_or(TAU))),
        ("ELLIPSE", "STARTANGLE" | "ENDANGLE") => {
            let param = if prop_upper == "STARTANGLE" {
                dxf_f64(records, 41).unwrap_or(0.0)
            } else {
                dxf_f64(records, 42).unwrap_or(TAU)
            };
            Some(Value::Real(stretch_angle(param, dxf_f64(records, 40).unwrap_or(1.0))))
        }
        ("SPLINE", "DEGREE") => Some(Value::Int(dxf_i64(records, 71).unwrap_or(3))),
        ("SPLINE", "CLOSED") => {
            let flags = dxf_i64(records, 70).unwrap_or(0);
            Some(vlax_bool((flags & 1) != 0))
        }
        ("SPLINE", "CONTROLPOINTS") => {
            let mut flat = Vec::new();
            for (c, v) in records {
                if *c == 10 {
                    if let DxfValue::Point(p) = v {
                        flat.extend(p.map(Value::Real));
                    }
                }
            }
            Some(Value::from_slice(&flat))
        }
        ("SPLINE", "FITPOINTS") => {
            let mut flat = Vec::new();
            for (c, v) in records {
                if *c == 11 {
                    if let DxfValue::Point(p) = v {
                        flat.extend(p.map(Value::Real));
                    }
                }
            }
            Some(Value::from_slice(&flat))
        }
        ("SPLINE", "NUMBEROFCONTROLPOINTS") => {
            let count = records
                .iter()
                .filter(|(c, v)| *c == 10 && matches!(v, DxfValue::Point(_)))
                .count();
            Some(Value::Int(count as i64))
        }
        ("SPLINE", "NUMBEROFFITPOINTS") => {
            let count = records
                .iter()
                .filter(|(c, v)| *c == 11 && matches!(v, DxfValue::Point(_)))
                .count();
            Some(Value::Int(count as i64))
        }
        _ => None,
    }
}

pub(crate) fn put_entity_property(
    records: &mut Vec<(i16, DxfValue)>,
    etype: &str,
    prop_upper: &str,
    val: &Value,
) -> Option<Result<(), LispError>> {
    match (etype, prop_upper) {
        ("RAY" | "XLINE", "DIRECTIONVECTOR") => {
            let v = match val_to_point(val) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let Some(dir) = normalize_vec3(v) else {
                return Some(Err(LispError::Cad(
                    "DirectionVector must be non-zero".into(),
                )));
            };
            set_dxf_code(records, 11, DxfValue::Point(dir));
            Some(Ok(()))
        }
        ("RAY" | "XLINE", "SECONDPOINT") => {
            let p2 = match val_to_point(val) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            let base = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let Some(dir) = normalize_vec3([p2[0] - base[0], p2[1] - base[1], p2[2] - base[2]])
            else {
                return Some(Err(LispError::Cad(
                    "SecondPoint must differ from BasePoint".into(),
                )));
            };
            set_dxf_code(records, 11, DxfValue::Point(dir));
            Some(Ok(()))
        }
        ("ELLIPSE", "MAJORAXIS") => {
            let v = match val_to_point(val) {
                Ok(p) => p,
                Err(e) => return Some(Err(e)),
            };
            if normalize_vec3(v).is_none() {
                return Some(Err(LispError::Cad("MajorAxis must be non-zero".into())));
            }
            set_dxf_code(records, 11, DxfValue::Point(v));
            Some(Ok(()))
        }
        ("ELLIPSE", "RADIUSRATIO") => {
            let r = match val_to_f64(val) {
                Ok(r) => r,
                Err(e) => return Some(Err(e)),
            };
            if !r.is_finite() || r <= 0.0 || r > 1.0 {
                return Some(Err(LispError::Cad(format!(
                    "RadiusRatio must be in (0, 1], got {r}"
                ))));
            }
            set_dxf_code(records, 40, DxfValue::Real(r));
            Some(Ok(()))
        }
        ("ELLIPSE", "STARTANGLE" | "ENDANGLE" | "STARTPARAMETER" | "ENDPARAMETER") => {
            let a = match val_to_f64(val) {
                Ok(a) => a,
                Err(e) => return Some(Err(e)),
            };
            if !a.is_finite() {
                return Some(Err(LispError::Cad(format!("Invalid {prop_upper}: {a}"))));
            }
            let param = if prop_upper.ends_with("ANGLE") {
                stretch_angle(a, 1.0 / dxf_f64(records, 40).filter(|r| *r > 0.0).unwrap_or(1.0))
            } else {
                a
            };
            let code = if prop_upper.starts_with("START") { 41 } else { 42 };
            set_dxf_code(records, code, DxfValue::Real(param));
            Some(Ok(()))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Additional Entity methods (ArrayRectangular, ArrayPolar, Rotate3D, Mirror3D,
// Offset, IntersectWith)
// ---------------------------------------------------------------------------

pub(crate) fn is_entity_method(method_upper: &str) -> bool {
    matches!(
        method_upper,
        "ARRAYRECTANGULAR"
            | "ARRAYPOLAR"
            | "ROTATE3D"
            | "MIRROR3D"
            | "OFFSET"
            | "INTERSECTWITH"
    )
}

const MAX_ARRAY_COPIES: usize = 100_000;

/// Whether `mat` can be applied to the object. One that lies in a plane (a
/// circle, a text, a block) has its plane given apart from its points, and only
/// a turn about Z or a mirror across an upright plane leaves that as it is.
fn check_plane(
    records: &[(i16, DxfValue)],
    etype: &str,
    method: &str,
    mat: &[[f64; 4]; 4],
) -> Result<(), LispError> {
    let of_points = match etype {
        "LINE" | "POINT" | "RAY" | "XLINE" | "3DFACE" | "SPLINE" => true,
        "POLYLINE" => dxf_i64(records, 70).unwrap_or(0) & 8 != 0,
        _ => false,
    };
    let stays_level = [mat[0][2], mat[1][2], mat[2][0], mat[2][1]].iter().all(|v| v.abs() < 1e-9);
    if of_points || (stays_level && mat[2][2] > 0.0) {
        Ok(())
    } else {
        Err(LispError::Cad(format!("{method}: turning {etype} out of its plane is not supported")))
    }
}

fn translation_matrix(dx: f64, dy: f64, dz: f64) -> [[f64; 4]; 4] {
    [
        [1.0, 0.0, 0.0, dx],
        [0.0, 1.0, 0.0, dy],
        [0.0, 0.0, 1.0, dz],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn z_rotation_about_matrix(center: [f64; 3], angle: f64) -> [[f64; 4]; 4] {
    let (s, c) = angle.sin_cos();
    let tx = center[0] - (center[0] * c - center[1] * s);
    let ty = center[1] - (center[0] * s + center[1] * c);
    [
        [c, -s, 0.0, tx],
        [s, c, 0.0, ty],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn axis_rotation_matrix(p1: [f64; 3], axis: [f64; 3], angle: f64) -> [[f64; 4]; 4] {
    let [ux, uy, uz] = axis;
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    let r00 = c + ux * ux * t;
    let r01 = ux * uy * t - uz * s;
    let r02 = ux * uz * t + uy * s;
    let r10 = uy * ux * t + uz * s;
    let r11 = c + uy * uy * t;
    let r12 = uy * uz * t - ux * s;
    let r20 = uz * ux * t - uy * s;
    let r21 = uz * uy * t + ux * s;
    let r22 = c + uz * uz * t;
    let tx = p1[0] - (r00 * p1[0] + r01 * p1[1] + r02 * p1[2]);
    let ty = p1[1] - (r10 * p1[0] + r11 * p1[1] + r12 * p1[2]);
    let tz = p1[2] - (r20 * p1[0] + r21 * p1[1] + r22 * p1[2]);
    [
        [r00, r01, r02, tx],
        [r10, r11, r12, ty],
        [r20, r21, r22, tz],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn plane_reflection_matrix(p1: [f64; 3], normal: [f64; 3]) -> [[f64; 4]; 4] {
    let [nx, ny, nz] = normal;
    let d = nx * p1[0] + ny * p1[1] + nz * p1[2];
    [
        [1.0 - 2.0 * nx * nx, -2.0 * nx * ny, -2.0 * nx * nz, 2.0 * nx * d],
        [-2.0 * ny * nx, 1.0 - 2.0 * ny * ny, -2.0 * ny * nz, 2.0 * ny * d],
        [-2.0 * nz * nx, -2.0 * nz * ny, 1.0 - 2.0 * nz * nz, 2.0 * nz * d],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

pub(crate) fn invoke_entity_method(
    br: &mut dyn CadBridge,
    handle: u64,
    records: &[(i16, DxfValue)],
    etype: &str,
    method_upper: &str,
    extra: &[Value],
) -> Option<Result<Value, LispError>> {
    if !is_entity_method(method_upper) {
        return None;
    }
    Some(match method_upper {
        "ARRAYRECTANGULAR" => invoke_array_rectangular(br, handle, etype, extra),
        "ARRAYPOLAR" => invoke_array_polar(br, handle, etype, extra),
        "ROTATE3D" => invoke_rotate3d(br, handle, records, etype, extra),
        "MIRROR3D" => invoke_mirror3d(br, handle, records, etype, extra),
        "OFFSET" => invoke_offset(br, records, etype, extra),
        "INTERSECTWITH" => invoke_intersect_with(br, handle, records, etype, extra),
        _ => unreachable!(),
    })
}

fn parse_pos_count(val: &Value, name: &str) -> Result<usize, LispError> {
    match val {
        Value::Int(n) if *n >= 1 => Ok(*n as usize),
        Value::Int(n) => Err(LispError::Cad(format!("{name} must be >= 1, got {n}"))),
        other => Err(LispError::TypeError {
            expected: "positive integer",
            actual: other.to_string(),
        }),
    }
}

fn invoke_array_rectangular(
    br: &mut dyn CadBridge,
    handle: u64,
    etype: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    if extra.len() != 6 {
        return Err(LispError::WrongArgCount {
            expected: "6 (num-rows num-cols num-levels dist-rows dist-cols dist-levels)",
            actual: extra.len(),
        });
    }
    let rows = parse_pos_count(&extra[0], "numberOfRows")?;
    let cols = parse_pos_count(&extra[1], "numberOfColumns")?;
    let levels = parse_pos_count(&extra[2], "numberOfLevels")?;
    let total = rows
        .checked_mul(cols)
        .and_then(|n| n.checked_mul(levels))
        .ok_or_else(|| LispError::Cad("ArrayRectangular: array dimensions overflow".into()))?;
    if total.saturating_sub(1) > MAX_ARRAY_COPIES {
        return Err(LispError::Cad(format!(
            "ArrayRectangular: copy count exceeds maximum ({MAX_ARRAY_COPIES})"
        )));
    }
    let dy = val_to_f64(&extra[3])?;
    let dx = val_to_f64(&extra[4])?;
    let dz = val_to_f64(&extra[5])?;
    if !dx.is_finite() || !dy.is_finite() || !dz.is_finite() {
        return Err(LispError::Cad("ArrayRectangular: distances must be finite".into()));
    }
    let mut created = Vec::new();
    for l in 0..levels {
        for r in 0..rows {
            for c in 0..cols {
                if l == 0 && r == 0 && c == 0 {
                    continue;
                }
                let mat = translation_matrix(c as f64 * dx, r as f64 * dy, l as f64 * dz);
                created.push(copy_entity(br, handle, etype, &|kind, recs| transform_records(kind, recs, &mat))?);
            }
        }
    }
    Ok(SafeArray::from_items(9, created))
}

fn invoke_array_polar(
    br: &mut dyn CadBridge,
    handle: u64,
    etype: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    if extra.len() != 3 {
        return Err(LispError::WrongArgCount {
            expected: "3 (num-objects angle-to-fill center-point)",
            actual: extra.len(),
        });
    }
    let count = parse_pos_count(&extra[0], "numberOfObjects")?;
    if count.saturating_sub(1) > MAX_ARRAY_COPIES {
        return Err(LispError::Cad(format!(
            "ArrayPolar: copy count exceeds maximum ({MAX_ARRAY_COPIES})"
        )));
    }
    let fill = val_to_f64(&extra[1])?;
    if !fill.is_finite() {
        return Err(LispError::Cad("ArrayPolar: angleToFill must be finite".into()));
    }
    let center = val_to_point(&extra[2])?;
    if count <= 1 {
        return Ok(SafeArray::from_items(9, Vec::new()));
    }
    let step = if (fill.abs() - TAU).abs() < 1e-9 {
        fill / count as f64
    } else {
        fill / (count - 1) as f64
    };
    let mut created = Vec::with_capacity(count - 1);
    for i in 1..count {
        let mat = z_rotation_about_matrix(center, step * i as f64);
        created.push(copy_entity(br, handle, etype, &|kind, recs| transform_records(kind, recs, &mat))?);
    }
    Ok(SafeArray::from_items(9, created))
}

fn invoke_rotate3d(
    br: &mut dyn CadBridge,
    handle: u64,
    records: &[(i16, DxfValue)],
    etype: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    if extra.len() != 3 {
        return Err(LispError::WrongArgCount {
            expected: "3 (point1 point2 rotation-angle)",
            actual: extra.len(),
        });
    }
    let p1 = val_to_point(&extra[0])?;
    let p2 = val_to_point(&extra[1])?;
    let angle = val_to_f64(&extra[2])?;
    if !angle.is_finite() {
        return Err(LispError::Cad("Rotate3D: angle must be finite".into()));
    }
    let Some(axis) = normalize_vec3([p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]]) else {
        return Err(LispError::Cad("Rotate3D: axis points must be distinct".into()));
    };
    let mat = axis_rotation_matrix(p1, axis, angle);
    check_plane(records, etype, "Rotate3D", &mat)?;
    transform_entity(br, handle, etype, &mat)?;
    Ok(Value::Nil)
}

fn invoke_mirror3d(
    br: &mut dyn CadBridge,
    handle: u64,
    records: &[(i16, DxfValue)],
    etype: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    if extra.len() != 3 {
        return Err(LispError::WrongArgCount {
            expected: "3 (point1 point2 point3)",
            actual: extra.len(),
        });
    }
    let p1 = val_to_point(&extra[0])?;
    let p2 = val_to_point(&extra[1])?;
    let p3 = val_to_point(&extra[2])?;
    let u = [p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]];
    let v = [p3[0] - p1[0], p3[1] - p1[1], p3[2] - p1[2]];
    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let Some(normal) = normalize_vec3(cross) else {
        return Err(LispError::Cad(
            "Mirror3D: plane points must not be collinear".into(),
        ));
    };
    let mat = plane_reflection_matrix(p1, normal);
    check_plane(records, etype, "Mirror3D", &mat)?;
    copy_entity(br, handle, etype, &|kind, recs| transform_records(kind, recs, &mat))
}

fn invoke_offset(
    br: &mut dyn CadBridge,
    records: &[(i16, DxfValue)],
    etype: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    if extra.len() != 1 {
        return Err(LispError::WrongArgCount {
            expected: "1 (distance)",
            actual: extra.len(),
        });
    }
    let dist = val_to_f64(&extra[0])?;
    if !dist.is_finite() || dist == 0.0 {
        return Err(LispError::Cad(format!(
            "Offset: distance must be finite and non-zero, got {dist}"
        )));
    }
    let mut copy = records.to_vec();
    copy.retain(|(c, _)| *c != 5 && *c != -1);
    match etype {
        "LINE" => {
            let p1 = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let p2 = dxf_pt(records, 11).unwrap_or([0.0; 3]);
            let dx = p2[0] - p1[0];
            let dy = p2[1] - p1[1];
            let len = dx.hypot(dy);
            if len <= 1e-12 {
                return Err(LispError::Cad("Offset: degenerate line".into()));
            }
            // To the right of its direction, as an arc gets larger.
            let ox = dy / len * dist;
            let oy = -dx / len * dist;
            set_dxf_code(&mut copy, 10, DxfValue::Point([p1[0] + ox, p1[1] + oy, p1[2]]));
            set_dxf_code(&mut copy, 11, DxfValue::Point([p2[0] + ox, p2[1] + oy, p2[2]]));
        }
        "CIRCLE" | "ARC" => {
            let r = dxf_f64(records, 40).unwrap_or(0.0);
            let new_r = r + dist;
            if new_r <= 1e-12 {
                return Err(LispError::Cad(format!(
                    "Offset: resulting radius must be positive (radius {r}, offset {dist})"
                )));
            }
            set_dxf_code(&mut copy, 40, DxfValue::Real(new_r));
        }
        "LWPOLYLINE" => {
            if records
                .iter()
                .any(|(c, v)| *c == 42 && matches!(v, DxfValue::Real(b) if b.abs() > 1e-9))
            {
                return Err(LispError::Cad(
                    "Offset: LWPOLYLINE with arc bulges is not yet supported".into(),
                ));
            }
            let verts: Vec<[f64; 3]> = records
                .iter()
                .filter_map(|(c, v)| match (*c, v) {
                    (10, DxfValue::Point(p)) => Some(*p),
                    _ => None,
                })
                .collect();
            if verts.len() < 2 {
                return Err(LispError::Cad("Offset: polyline needs at least 2 vertices".into()));
            }
            let closed = (dxf_i64(records, 70).unwrap_or(0) & 1) != 0;
            let offset_verts = offset_polyline_vertices(&verts, closed, dist)?;
            let mut v_idx = 0;
            for (c, v) in &mut copy {
                if *c == 10 {
                    if let Some(&pt) = offset_verts.get(v_idx) {
                        *v = DxfValue::Point(pt);
                        v_idx += 1;
                    }
                }
            }
        }
        _ => {
            return Err(LispError::Cad(format!(
                "Offset is not supported on {etype}"
            )));
        }
    }
    let h = br.ent_make(&copy).map_err(LispError::Cad)?;
    mark_vla_alive(h);
    Ok(SafeArray::from_items(9, vec![Value::VlaObject(h)]))
}

/// The vertices moved `dist` to the right of the direction they are drawn in, so
/// a counterclockwise polygon gets larger.
fn offset_polyline_vertices(
    verts: &[[f64; 3]],
    closed: bool,
    dist: f64,
) -> Result<Vec<[f64; 3]>, LispError> {
    let n = verts.len();
    let seg_count = if closed { n } else { n - 1 };
    let mut seg_lines: Vec<([f64; 2], [f64; 2])> = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let a = verts[i];
        let b = verts[(i + 1) % n];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len <= 1e-12 {
            return Err(LispError::Cad("Offset: zero-length polyline segment".into()));
        }
        let nx = dy / len * dist;
        let ny = -dx / len * dist;
        seg_lines.push(([a[0] + nx, a[1] + ny], [b[0] + nx, b[1] + ny]));
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let z = verts[i][2];
        if !closed && i == 0 {
            out.push([seg_lines[0].0[0], seg_lines[0].0[1], z]);
        } else if !closed && i == n - 1 {
            out.push([seg_lines[seg_count - 1].1[0], seg_lines[seg_count - 1].1[1], z]);
        } else {
            let prev = seg_lines[(i + seg_count - 1) % seg_count];
            let curr = seg_lines[i % seg_count];
            let back = (prev.1[0] - prev.0[0]) * (curr.1[0] - curr.0[0])
                + (prev.1[1] - prev.0[1]) * (curr.1[1] - curr.0[1])
                < 0.0;
            let crossing = intersect_infinite_lines_2d(prev.0, prev.1, curr.0, curr.1);
            if back && crossing.is_none() {
                return Err(LispError::Cad("Offset: a polyline that runs back over itself is not supported".into()));
            }
            if let Some(p) = crossing {
                out.push([p[0], p[1], z]);
            } else {
                out.push([curr.0[0], curr.0[1], z]);
            }
        }
    }
    // A segment that vanishes or turns round would have to be cut out.
    for i in 0..seg_count {
        let (a, b) = (out[i], out[(i + 1) % n]);
        let (from, to) = seg_lines[i];
        if (b[0] - a[0]) * (to[0] - from[0]) + (b[1] - a[1]) * (to[1] - from[1]) <= 0.0 {
            return Err(LispError::Cad("Offset: the distance is too large for a segment of the polyline".into()));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// IntersectWith (2D/XY analytic intersections for LINE, RAY, XLINE, CIRCLE,
// ARC, LWPOLYLINE)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum GeomPrim {
    Line {
        p1: [f64; 3],
        p2: [f64; 3],
        t_min: f64,
        t_max: f64,
        ext_start: bool,
        ext_end: bool,
    },
    Circle {
        center: [f64; 3],
        radius: f64,
        start_angle: f64,
        sweep: f64,
        full: bool,
        can_ext: bool,
    },
}

fn extract_prims(
    br: &dyn CadBridge,
    handle: u64,
    records: &[(i16, DxfValue)],
    etype: &str,
) -> Result<Vec<GeomPrim>, LispError> {
    match etype {
        "LINE" => {
            let p1 = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let p2 = dxf_pt(records, 11).unwrap_or([0.0; 3]);
            Ok(vec![GeomPrim::Line {
                p1,
                p2,
                t_min: 0.0,
                t_max: 1.0,
                ext_start: true,
                ext_end: true,
            }])
        }
        "RAY" => {
            let p1 = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let d = dxf_pt(records, 11).unwrap_or([1.0, 0.0, 0.0]);
            Ok(vec![GeomPrim::Line {
                p1,
                p2: [p1[0] + d[0], p1[1] + d[1], p1[2] + d[2]],
                t_min: 0.0,
                t_max: f64::INFINITY,
                ext_start: true,
                ext_end: true,
            }])
        }
        "XLINE" => {
            let p1 = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let d = dxf_pt(records, 11).unwrap_or([1.0, 0.0, 0.0]);
            Ok(vec![GeomPrim::Line {
                p1,
                p2: [p1[0] + d[0], p1[1] + d[1], p1[2] + d[2]],
                t_min: f64::NEG_INFINITY,
                t_max: f64::INFINITY,
                ext_start: true,
                ext_end: true,
            }])
        }
        "CIRCLE" => {
            let center = dxf_pt(records, 10).unwrap_or([0.0; 3]);
            let radius = dxf_f64(records, 40).unwrap_or(0.0).abs();
            Ok(vec![GeomPrim::Circle {
                center,
                radius,
                start_angle: 0.0,
                sweep: TAU,
                full: true,
                can_ext: true,
            }])
        }
        "ARC" => {
            let info = curve::extract_curve_info(records);
            if let curve::CurveGeometry::Arc {
                center,
                radius,
                start_angle,
                sweep,
            } = info.geometry
            {
                Ok(vec![GeomPrim::Circle {
                    center,
                    radius,
                    start_angle,
                    sweep,
                    full: false,
                    can_ext: true,
                }])
            } else {
                Ok(Vec::new())
            }
        }
        "LWPOLYLINE" | "POLYLINE" => {
            let info = crate::cad_builtins::curve_info(br, handle)?;
            let closed = info.is_closed;
            let mut prims = Vec::new();
            if let curve::CurveGeometry::Polyline { segments, .. } = info.geometry {
                let last = segments.len().saturating_sub(1);
                for (idx, seg) in segments.into_iter().enumerate() {
                    let ext_start = !closed && idx == 0;
                    let ext_end = !closed && idx == last;
                    match seg {
                        curve::PolySegment::Line { p1, p2, .. } => {
                            prims.push(GeomPrim::Line {
                                p1,
                                p2,
                                t_min: 0.0,
                                t_max: 1.0,
                                ext_start,
                                ext_end,
                            });
                        }
                        curve::PolySegment::Arc {
                            center,
                            radius,
                            start_angle,
                            sweep,
                            ..
                        } => {
                            prims.push(GeomPrim::Circle {
                                center,
                                radius,
                                start_angle,
                                sweep,
                                full: false,
                                can_ext: false,
                            });
                        }
                    }
                }
            }
            Ok(prims)
        }
        _ => Err(LispError::Cad(format!(
            "IntersectWith is not supported on {etype}"
        ))),
    }
}

fn intersect_infinite_lines_2d(
    a1: [f64; 2],
    a2: [f64; 2],
    b1: [f64; 2],
    b2: [f64; 2],
) -> Option<[f64; 2]> {
    let dax = a2[0] - a1[0];
    let day = a2[1] - a1[1];
    let dbx = b2[0] - b1[0];
    let dby = b2[1] - b1[1];
    let denom = dax * dby - day * dbx;
    if denom.abs() <= 1e-12 {
        return None;
    }
    let t = ((b1[0] - a1[0]) * dby - (b1[1] - a1[1]) * dbx) / denom;
    Some([a1[0] + t * dax, a1[1] + t * day])
}

fn angle_on_arc(ang: f64, start: f64, sweep: f64, full: bool) -> bool {
    if full {
        return true;
    }
    if sweep >= 0.0 {
        (ang - start).rem_euclid(TAU) <= sweep + 1e-7
    } else {
        (start - ang).rem_euclid(TAU) <= -sweep + 1e-7
    }
}

/// Objects that pass over each other at different heights do not meet.
fn same_height(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * (1.0 + a.abs().max(b.abs()))
}

fn intersect_prims(a: GeomPrim, ext_a: bool, b: GeomPrim, ext_b: bool, out: &mut Vec<[f64; 3]>) {
    const EPS: f64 = 1e-7;
    match (a, b) {
        (
            GeomPrim::Line {
                p1: a1,
                p2: a2,
                t_min: amin,
                t_max: amax,
                ext_start: a_ext_s,
                ext_end: a_ext_e,
            },
            GeomPrim::Line {
                p1: b1,
                p2: b2,
                t_min: bmin,
                t_max: bmax,
                ext_start: b_ext_s,
                ext_end: b_ext_e,
            },
        ) => {
            let dax = a2[0] - a1[0];
            let day = a2[1] - a1[1];
            let dbx = b2[0] - b1[0];
            let dby = b2[1] - b1[1];
            let denom = dax * dby - day * dbx;
            if denom.abs() <= 1e-12 {
                return;
            }
            let t = ((b1[0] - a1[0]) * dby - (b1[1] - a1[1]) * dbx) / denom;
            let u = ((b1[0] - a1[0]) * day - (b1[1] - a1[1]) * dax) / denom;
            let ok_a = ((ext_a && a_ext_s) || t >= amin - EPS)
                && ((ext_a && a_ext_e) || t <= amax + EPS);
            let ok_b = ((ext_b && b_ext_s) || u >= bmin - EPS)
                && ((ext_b && b_ext_e) || u <= bmax + EPS);
            let z = a1[2] + t * (a2[2] - a1[2]);
            if ok_a && ok_b && same_height(z, b1[2] + u * (b2[2] - b1[2])) {
                out.push([a1[0] + t * dax, a1[1] + t * day, z]);
            }
        }
        (
            GeomPrim::Line {
                p1,
                p2,
                t_min,
                t_max,
                ext_start,
                ext_end,
            },
            GeomPrim::Circle {
                center,
                radius,
                start_angle,
                sweep,
                full,
                can_ext,
            },
        ) => {
            let dx = p2[0] - p1[0];
            let dy = p2[1] - p1[1];
            let fx = p1[0] - center[0];
            let fy = p1[1] - center[1];
            let qa = dx * dx + dy * dy;
            if qa <= 1e-18 {
                return;
            }
            let qb = 2.0 * (fx * dx + fy * dy);
            let qc = fx * fx + fy * fy - radius * radius;
            let disc = qb * qb - 4.0 * qa * qc;
            if disc < -1e-9 {
                return;
            }
            let sdisc = disc.max(0.0).sqrt();
            let ts = if sdisc <= 1e-12 {
                vec![-qb / (2.0 * qa)]
            } else {
                vec![(-qb - sdisc) / (2.0 * qa), (-qb + sdisc) / (2.0 * qa)]
            };
            for t in ts {
                let ok_t = ((ext_a && ext_start) || t >= t_min - EPS)
                    && ((ext_a && ext_end) || t <= t_max + EPS);
                if !ok_t {
                    continue;
                }
                let x = p1[0] + t * dx;
                let y = p1[1] + t * dy;
                let ang = (y - center[1]).atan2(x - center[0]);
                if same_height(p1[2] + t * (p2[2] - p1[2]), center[2])
                    && ((ext_b && can_ext) || angle_on_arc(ang, start_angle, sweep, full))
                {
                    out.push([x, y, center[2]]);
                }
            }
        }
        (c @ GeomPrim::Circle { .. }, l @ GeomPrim::Line { .. }) => {
            intersect_prims(l, ext_b, c, ext_a, out);
        }
        (
            GeomPrim::Circle {
                center: c1,
                radius: r1,
                start_angle: s1,
                sweep: sw1,
                full: f1,
                can_ext: ce1,
            },
            GeomPrim::Circle {
                center: c2,
                radius: r2,
                start_angle: s2,
                sweep: sw2,
                full: f2,
                can_ext: ce2,
            },
        ) => {
            let dx = c2[0] - c1[0];
            let dy = c2[1] - c1[1];
            let d = dx.hypot(dy);
            if !same_height(c1[2], c2[2]) || d <= 1e-12 || d > r1 + r2 + EPS || d < (r1 - r2).abs() - EPS {
                return;
            }
            let a_dist = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
            let h_sq = (r1 * r1 - a_dist * a_dist).max(0.0);
            let h = h_sq.sqrt();
            let xm = c1[0] + a_dist * dx / d;
            let ym = c1[1] + a_dist * dy / d;
            let rx = -dy * (h / d);
            let ry = dx * (h / d);
            let cands = if h <= 1e-12 {
                vec![[xm, ym]]
            } else {
                vec![[xm + rx, ym + ry], [xm - rx, ym - ry]]
            };
            for [x, y] in cands {
                let ang1 = (y - c1[1]).atan2(x - c1[0]);
                let ang2 = (y - c2[1]).atan2(x - c2[0]);
                if ((ext_a && ce1) || angle_on_arc(ang1, s1, sw1, f1))
                    && ((ext_b && ce2) || angle_on_arc(ang2, s2, sw2, f2))
                {
                    out.push([x, y, c1[2]]);
                }
            }
        }
    }
}

fn invoke_intersect_with(
    br: &mut dyn CadBridge,
    handle: u64,
    records: &[(i16, DxfValue)],
    etype: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    if extra.len() != 2 {
        return Err(LispError::WrongArgCount {
            expected: "2 (other-object extend-option)",
            actual: extra.len(),
        });
    }
    let other_handle = match &extra[0] {
        Value::VlaObject(h) => *h,
        other => {
            return Err(LispError::TypeError {
                expected: "vla-object",
                actual: other.to_string(),
            })
        }
    };
    if is_vla_released(other_handle) {
        return Err(LispError::Cad("ActiveX object has been released".into()));
    }
    let ext_opt = match &extra[1] {
        Value::Int(n) if (0..=3).contains(n) => *n,
        Value::Int(n) => {
            return Err(LispError::Cad(format!(
                "IntersectWith: extend option must be 0..=3, got {n}"
            )))
        }
        other => {
            return Err(LispError::TypeError {
                expected: "integer (extend option 0..=3)",
                actual: other.to_string(),
            })
        }
    };
    let other_recs = br.ent_get(other_handle, None).map_err(LispError::Cad)?;
    let other_type = dxf_str(&other_recs, 0).unwrap_or("").to_ascii_uppercase();
    let prims_a = extract_prims(br, handle, records, etype)?;
    let prims_b = extract_prims(br, other_handle, &other_recs, &other_type)?;
    let ext_a = ext_opt == 1 || ext_opt == 3;
    let ext_b = ext_opt == 2 || ext_opt == 3;

    let mut pts = Vec::new();
    for &pa in &prims_a {
        for &pb in &prims_b {
            intersect_prims(pa, ext_a, pb, ext_b, &mut pts);
        }
    }
    // Deduplicate near-identical intersection points (e.g. shared polyline vertices).
    let mut unique: Vec<[f64; 3]> = Vec::new();
    for pt in pts {
        if !unique.iter().any(|u| {
            (u[0] - pt[0]).abs() < 1e-6
                && (u[1] - pt[1]).abs() < 1e-6
                && (u[2] - pt[2]).abs() < 1e-6
        }) {
            unique.push(pt);
        }
    }
    let flat: Vec<Value> = unique
        .into_iter()
        .flat_map(|p| p.map(Value::Real))
        .collect();
    Ok(SafeArray::from_items(5, flat))
}
