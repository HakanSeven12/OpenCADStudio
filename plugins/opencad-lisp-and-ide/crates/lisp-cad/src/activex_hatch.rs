//! The HATCH object behind the `vla-` functions: argument checks here, the hatch itself in the
//! host ([`CadBridge::hatch_edit`]). Its box is read from the `entget` list.

use lisp_core::{LispError, Value};

use crate::activex::{self, dxf_f64, dxf_i64, dxf_str, val_to_bool, val_to_f64, val_to_point};
use crate::activex_items::vlax_bool;
use crate::bridge::{CadBridge, DxfValue, HatchEdit};

pub(crate) const DXF_NAME: &str = "HATCH";

const OUTER_LOOP: u32 = 1;
const INNER_LOOP: u32 = 16;

const METHODS: [&str; 4] = [
    "APPENDOUTERLOOP",
    "APPENDINNERLOOP",
    "EVALUATE",
    "SETPATTERN",
];

fn count(args: &[Value], n: usize, expected: &'static str) -> Result<(), LispError> {
    if args.len() == n {
        Ok(())
    } else {
        Err(LispError::WrongArgCount {
            expected,
            actual: args.len(),
        })
    }
}

fn positive(val: &Value) -> Result<f64, LispError> {
    let n = val_to_f64(val)?;
    if n.is_finite() && n > 0.0 {
        Ok(n)
    } else {
        Err(LispError::TypeError {
            expected: "positive number",
            actual: val.to_string(),
        })
    }
}

fn int(val: &Value) -> Result<i64, LispError> {
    match val {
        Value::Int(n) => Ok(*n),
        other => Err(LispError::TypeError {
            expected: "integer",
            actual: other.to_string(),
        }),
    }
}

/// The type and the name of a pattern that comes from a pattern file.
fn pattern(kind: &Value, name: &Value) -> Result<(i64, String), LispError> {
    let kind = int(kind)?;
    if !matches!(kind, 1 | 2) {
        return Err(LispError::Cad(
            "only predefined (1) and custom (2) hatch patterns are supported".into(),
        ));
    }
    match name {
        Value::Str(s) if !s.trim().is_empty() => Ok((kind, s.trim().to_string())),
        other => Err(LispError::TypeError {
            expected: "pattern name",
            actual: other.to_string(),
        }),
    }
}

fn boundary(val: &Value) -> Result<Vec<u64>, LispError> {
    let wrong = || LispError::TypeError {
        expected: "array of objects",
        actual: val.to_string(),
    };
    let inner = match val {
        Value::Variant(v) => &v.value,
        other => other,
    };
    let raw_items = match inner {
        Value::SafeArray(a) => a.items.borrow().clone(),
        other => other.to_vec().ok_or_else(wrong)?,
    };
    let objects: Vec<u64> = raw_items
        .iter()
        .map(|item| match item {
            Value::VlaObject(h) | Value::Ename(h) => Ok(*h),
            _ => Err(wrong()),
        })
        .collect::<Result<_, _>>()?;
    if objects.is_empty() {
        return Err(wrong());
    }
    Ok(objects)
}

/// `(vla-AddHatch space type name associative [object-type])`
pub(crate) fn add_hatch(br: &mut dyn CadBridge, args: &[Value]) -> Result<Value, LispError> {
    if !matches!(args.len(), 3 | 4) {
        return Err(LispError::WrongArgCount {
            expected: "3 or 4 (pattern-type pattern-name associative [object-type])",
            actual: args.len(),
        });
    }
    let (kind, name) = pattern(&args[0], &args[1])?;
    if args.get(3).map(int).transpose()?.unwrap_or(0) != 0 {
        return Err(LispError::Cad("gradient hatches are not supported".into()));
    }
    let solid = name.eq_ignore_ascii_case("SOLID");
    let h = br
        .ent_make(&[
            (0, DxfValue::Str(DXF_NAME.into())),
            (100, DxfValue::Str("AcDbHatch".into())),
            (10, DxfValue::Point([0.0; 3])),
            (210, DxfValue::Point([0.0, 0.0, 1.0])),
            (2, DxfValue::Str(name)),
            (70, DxfValue::Int(i64::from(solid))),
            (71, DxfValue::Int(i64::from(val_to_bool(&args[2])))),
            (91, DxfValue::Int(0)),
            (75, DxfValue::Int(0)),
            (76, DxfValue::Int(kind)),
            (52, DxfValue::Real(0.0)),
            (41, DxfValue::Real(1.0)),
            (78, DxfValue::Int(0)),
            (98, DxfValue::Int(0)),
        ])
        .map_err(LispError::Cad)?;
    Ok(Value::VlaObject(h))
}

fn change(br: &mut dyn CadBridge, handle: u64, edit: HatchEdit) -> Result<Value, LispError> {
    br.hatch_edit(handle, &edit).map_err(LispError::Cad)?;
    Ok(Value::Nil)
}

/// `None`: a method every entity has.
pub(crate) fn invoke(
    br: &mut dyn CadBridge,
    handle: u64,
    method: &str,
    args: &[Value],
) -> Option<Result<Value, LispError>> {
    let moves = [
        "COPY",
        "MOVE",
        "ROTATE",
        "SCALEENTITY",
        "MIRROR",
        "TRANSFORMBY",
    ];
    (METHODS.contains(&method) || moves.contains(&method))
        .then(|| hatch_method(br, handle, method, args))
}

fn hatch_method(
    br: &mut dyn CadBridge,
    handle: u64,
    method: &str,
    args: &[Value],
) -> Result<Value, LispError> {
    let edit = match method {
        "APPENDOUTERLOOP" | "APPENDINNERLOOP" => {
            count(args, 1, "1 (objects)")?;
            let flags = if method == "APPENDOUTERLOOP" {
                OUTER_LOOP
            } else {
                INNER_LOOP
            };
            HatchEdit::Loop {
                flags,
                objects: boundary(&args[0])?,
            }
        }
        "EVALUATE" => {
            count(args, 0, "0")?;
            HatchEdit::Evaluate
        }
        "SETPATTERN" => {
            count(args, 2, "2 (pattern-type pattern-name)")?;
            let (kind, name) = pattern(&args[0], &args[1])?;
            HatchEdit::Pattern { kind, name }
        }
        "COPY" => {
            count(args, 0, "0")?;
            return Ok(Value::VlaObject(
                br.hatch_copy(handle, None).map_err(LispError::Cad)?,
            ));
        }
        "MIRROR" => {
            count(args, 2, "2 (pt1 pt2)")?;
            let (p1, p2) = (val_to_point(&args[0])?, val_to_point(&args[1])?);
            if (p2[0] - p1[0]).powi(2) + (p2[1] - p1[1]).powi(2) <= 1e-18 {
                return Err(LispError::Cad("Mirror axis points must be distinct".into()));
            }
            let made = br
                .hatch_copy(handle, Some((p1, p2)))
                .map_err(LispError::Cad)?;
            return Ok(Value::VlaObject(made));
        }
        "MOVE" => {
            count(args, 2, "2 (from-pt to-pt)")?;
            let (from, to) = (val_to_point(&args[0])?, val_to_point(&args[1])?);
            let d: Vec<f64> = (0..3).map(|i| to[i] - from[i]).collect();
            HatchEdit::Transform([
                [1.0, 0.0, 0.0, d[0]],
                [0.0, 1.0, 0.0, d[1]],
                [0.0, 0.0, 1.0, d[2]],
                [0.0, 0.0, 0.0, 1.0],
            ])
        }
        "ROTATE" => {
            count(args, 2, "2 (base-pt angle-rad)")?;
            let b = val_to_point(&args[0])?;
            let (sin, cos) = val_to_f64(&args[1])?.sin_cos();
            HatchEdit::Transform([
                [cos, -sin, 0.0, b[0] - cos * b[0] + sin * b[1]],
                [sin, cos, 0.0, b[1] - sin * b[0] - cos * b[1]],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ])
        }
        "SCALEENTITY" => {
            count(args, 2, "2 (base-pt scale-factor)")?;
            let (b, s) = (val_to_point(&args[0])?, positive(&args[1])?);
            HatchEdit::Transform([
                [s, 0.0, 0.0, b[0] * (1.0 - s)],
                [0.0, s, 0.0, b[1] * (1.0 - s)],
                [0.0, 0.0, s, b[2] * (1.0 - s)],
                [0.0, 0.0, 0.0, 1.0],
            ])
        }
        _ => {
            count(args, 1, "1 (4x4-tmatrix)")?;
            HatchEdit::Transform(activex::parse_tmatrix(&args[0])?)
        }
    };
    change(br, handle, edit)
}

/// `None`: a property every entity has.
pub(crate) fn get_property(
    br: &dyn CadBridge,
    handle: u64,
    records: &[(i16, DxfValue)],
    prop: &str,
) -> Option<Result<Value, LispError>> {
    // In front of and behind the boundary these groups are the hatch's own.
    let own = own_groups(records);
    let int = |code: i16| Value::Int(dxf_i64(&own, code).unwrap_or(0));
    Some(Ok(match prop {
        "PATTERNNAME" => Value::Str(dxf_str(&own, 2).unwrap_or("").to_string()),
        "PATTERNSCALE" => Value::Real(dxf_f64(&own, 41).unwrap_or(1.0)),
        "PATTERNANGLE" => Value::Real(dxf_f64(&own, 52).unwrap_or(0.0)),
        "PATTERNTYPE" => int(76),
        "HATCHSTYLE" => int(75),
        "HATCHOBJECTTYPE" => int(450),
        "NUMBEROFLOOPS" => int(91),
        "ASSOCIATIVEHATCH" => vlax_bool(dxf_i64(&own, 71).unwrap_or(0) != 0),
        "AREA" => {
            return Some(
                br.hatch_area(handle)
                    .map(Value::Real)
                    .map_err(LispError::Cad),
            )
        }
        _ => return None,
    }))
}

/// `None`: a property every entity has.
pub(crate) fn put_property(
    br: &mut dyn CadBridge,
    handle: u64,
    prop: &str,
    val: &Value,
) -> Option<Result<Value, LispError>> {
    let edit = match prop {
        "PATTERNSCALE" => positive(val).map(HatchEdit::Scale),
        "PATTERNANGLE" => val_to_f64(val).map(HatchEdit::Angle),
        "ASSOCIATIVEHATCH" => Ok(HatchEdit::Associative(val_to_bool(val))),
        "HATCHSTYLE" => int(val).and_then(|s| {
            if (0..=2).contains(&s) {
                Ok(HatchEdit::Style(s))
            } else {
                Err(LispError::Cad(format!("HatchStyle must be 0, 1, or 2, not {s}")))
            }
        }),
        _ => return None,
    };
    Some(edit.and_then(|edit| change(br, handle, edit)))
}

pub(crate) fn has_property(prop: &str, check_writable: bool) -> bool {
    matches!(
        prop,
        "PATTERNSCALE" | "PATTERNANGLE" | "ASSOCIATIVEHATCH" | "HATCHSTYLE"
    ) || (!check_writable
        && matches!(
            prop,
            "PATTERNNAME" | "PATTERNTYPE" | "HATCHOBJECTTYPE" | "NUMBEROFLOOPS" | "AREA"
        ))
}

/// The methods only a hatch has.
pub(crate) fn has_method(method: &str) -> bool {
    METHODS.contains(&method)
}

/// Where the boundary groups are: from the first path (92) up to the style (75).
fn boundary_span(records: &[(i16, DxfValue)]) -> (usize, usize) {
    let end = records
        .iter()
        .position(|(c, _)| *c == 75)
        .unwrap_or(records.len());
    let start = records[..end]
        .iter()
        .position(|(c, _)| *c == 92)
        .unwrap_or(end);
    (start, end)
}

fn own_groups(records: &[(i16, DxfValue)]) -> Vec<(i16, DxfValue)> {
    let (start, end) = boundary_span(records);
    [&records[..start], &records[end..]].concat()
}

/// The box around the boundary; `None` without one.
pub(crate) fn boundary_box(records: &[(i16, DxfValue)]) -> Option<([f64; 3], [f64; 3])> {
    let (start, end) = boundary_span(records);
    let own = &records[..start];
    let z = activex::dxf_pt(own, 10).map_or(0.0, |p| p[2]);
    let below = activex::dxf_pt(own, 210).is_some_and(|n| n[2] < 0.0);
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);

    let mut at = start;
    let mut polyline = false;
    while at < end {
        let (code, value) = &records[at];
        // A polyline path is one piece from 92 on, every other edge is one from its 72 on.
        let stops: &[i16] = match code {
            92 => {
                polyline = matches!(value, DxfValue::Int(n) if n & 2 != 0);
                if !polyline {
                    at += 1;
                    continue;
                }
                &[92, 97]
            }
            72 if !polyline => &[72, 92, 97],
            _ => {
                at += 1;
                continue;
            }
        };
        let len = records[at + 1..end]
            .iter()
            .take_while(|(c, _)| !stops.contains(c))
            .count()
            + 1;
        let piece = &records[at..at + len];
        if polyline {
            outline_box(&mut min, &mut max, piece);
        } else {
            edge_box(&mut min, &mut max, piece);
        }
        at += len;
    }
    if !min[0].is_finite() {
        return None;
    }
    if below {
        (min[0], max[0]) = (-max[0], -min[0]);
    }
    let z = if below { -z } else { z };
    (min[2], max[2]) = (z, z);
    Some((min, max))
}

fn outline_box(min: &mut [f64; 3], max: &mut [f64; 3], piece: &[(i16, DxfValue)]) {
    let mut list = vec![
        (0, DxfValue::Str("LWPOLYLINE".into())),
        (70, DxfValue::Int(1)),
    ];
    list.extend(piece.iter().filter(|(c, _)| matches!(c, 10 | 42)).cloned());
    let (low, high) = activex::compute_entity_bbox(&list);
    activex::expand_bbox(min, max, low);
    activex::expand_bbox(min, max, high);
}

fn edge_box(min: &mut [f64; 3], max: &mut [f64; 3], edge: &[(i16, DxfValue)]) {
    let kind = dxf_i64(edge, 72).unwrap_or(0);
    let center = activex::dxf_pt(edge, 10).unwrap_or([0.0; 3]);
    let (start, end) = (
        dxf_f64(edge, 50).unwrap_or(0.0),
        dxf_f64(edge, 51).unwrap_or(0.0),
    );
    // A clockwise edge has its angles negated.
    let turn = if dxf_i64(edge, 73).unwrap_or(1) != 0 {
        1.0
    } else {
        -1.0
    };
    let size = dxf_f64(edge, 40).unwrap_or(0.0);
    match kind {
        2 => activex::expand_arc_bbox(min, max, center, size, turn * start, turn * (end - start)),
        3 => {
            let major = activex::dxf_pt(edge, 11).unwrap_or([0.0; 3]);
            let minor = [-major[1] * size, major[0] * size];
            let at = |p: f64| {
                let (sin, cos) = p.sin_cos();
                [
                    center[0] + major[0] * cos + minor[0] * sin,
                    center[1] + major[1] * cos + minor[1] * sin,
                    0.0,
                ]
            };
            // The groups have the angles of the points, the curve runs by its parameter.
            let param = |angle: f64| (angle.sin() / size).atan2(angle.cos());
            let full = (end - start).abs() > std::f64::consts::TAU - 1e-9;
            let from = param(turn * if turn > 0.0 { start } else { end });
            let to = param(turn * if turn > 0.0 { end } else { start });
            let sweep = if full {
                std::f64::consts::TAU
            } else {
                (to - from).rem_euclid(std::f64::consts::TAU)
            };
            activex::expand_bbox(min, max, at(from));
            activex::expand_bbox(min, max, at(from + sweep));
            for axis in 0..2 {
                let top = minor[axis].atan2(major[axis]);
                for p in [top, top + std::f64::consts::PI] {
                    if (p - from).rem_euclid(std::f64::consts::TAU) <= sweep {
                        activex::expand_bbox(min, max, at(p));
                    }
                }
            }
        }
        // A line has its two ends, a spline lies inside its control points.
        _ => {
            for (code, value) in edge {
                if let (10 | 11, DxfValue::Point(p)) = (*code, value) {
                    activex::expand_bbox(min, max, *p);
                }
            }
        }
    }
}
