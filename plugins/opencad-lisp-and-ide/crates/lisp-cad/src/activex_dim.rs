//! Linear and aligned dimensions behind the `vla-` functions.

use lisp_core::{LispError, Value};

use crate::activex::{dxf_f64, dxf_i64, dxf_pt, dxf_str, pt_to_lisp, val_to_f64, val_to_point};
use crate::bridge::{CadBridge, DxfValue};

pub(crate) const DXF_NAME: &str = "DIMENSION";

type Records = Vec<(i16, DxfValue)>;

/// `(vla-AddDimAligned space pt1 pt2 line-pt)` and
/// `(vla-AddDimRotated space pt1 pt2 line-pt angle)`, in the current dimension style.
pub(crate) fn add_dimension(br: &mut dyn CadBridge, args: &[Value], rotated: bool) -> Result<Value, LispError> {
    let (n, expected) = if rotated {
        (4, "4 (ext-line-pt1 ext-line-pt2 dim-line-pt angle-rad)")
    } else {
        (3, "3 (ext-line-pt1 ext-line-pt2 text-pt)")
    };
    if args.len() != n {
        return Err(LispError::WrongArgCount { expected, actual: args.len() });
    }
    let (p1, p2, at) = (val_to_point(&args[0])?, val_to_point(&args[1])?, val_to_point(&args[2])?);
    let angle = match args.get(3) {
        Some(a) => val_to_f64(a)?,
        None => (p2[1] - p1[1]).atan2(p2[0] - p1[0]),
    };
    // The definition point is the end of the dimension line at the second point.
    let (nx, ny) = (-angle.sin(), angle.cos());
    let offset = (at[0] - p2[0]) * nx + (at[1] - p2[1]) * ny;
    let mut records = vec![
        (0, DxfValue::Str(DXF_NAME.into())),
        (70, DxfValue::Int(if rotated { 0 } else { 1 })),
        (10, DxfValue::Point([p2[0] + nx * offset, p2[1] + ny * offset, p2[2]])),
        (13, DxfValue::Point(p1)),
        (14, DxfValue::Point(p2)),
    ];
    if rotated {
        records.push((50, DxfValue::Real(angle)));
    }
    if let Ok(DxfValue::Str(style)) = br.get_var("DIMSTYLE") {
        records.push((3, DxfValue::Str(style)));
    }
    br.ent_make(&records).map(Value::VlaObject).map_err(LispError::Cad)
}

/// `(vla-AddDimArc space center pt1 pt2 arc-pt)`, in the current dimension style: the
/// length of the arc from `pt1` to `pt2` around `center` that `arc-pt` lies on.
pub(crate) fn add_dim_arc(br: &mut dyn CadBridge, args: &[Value]) -> Result<Value, LispError> {
    if args.len() != 4 {
        return Err(LispError::WrongArgCount {
            expected: "4 (center ext-line-pt1 ext-line-pt2 arc-pt)",
            actual: args.len(),
        });
    }
    let center = val_to_point(&args[0])?;
    let (p1, p2, at) = (val_to_point(&args[1])?, val_to_point(&args[2])?, val_to_point(&args[3])?);
    let mut records = vec![
        (0, DxfValue::Str("ARC_DIMENSION".into())),
        (10, DxfValue::Point(at)),
        (13, DxfValue::Point(p1)),
        (14, DxfValue::Point(p2)),
        (15, DxfValue::Point(center)),
    ];
    if let Ok(DxfValue::Str(style)) = br.get_var("DIMSTYLE") {
        records.push((3, DxfValue::Str(style)));
    }
    br.ent_make(&records).map(Value::VlaObject).map_err(LispError::Cad)
}

fn kind(records: &Records) -> i64 {
    dxf_i64(records, 70).unwrap_or(0) & 7
}

pub(crate) fn has_property(records: &Records, prop: &str, write: bool) -> bool {
    match prop {
        "TEXTSTRING" | "TEXTOVERRIDE" | "TEXTROTATION" | "STYLENAME" => true,
        "MEASUREMENT" => !write,
        "EXTLINE1POINT" | "EXTLINE2POINT" => kind(records) <= 1,
        "ROTATION" => kind(records) == 0,
        _ => false,
    }
}

/// `None`: not a property of its own, the common ones answer.
pub(crate) fn get_property(records: &Records, prop: &str) -> Option<Value> {
    if prop == "OBJECTNAME" {
        return match kind(records) {
            0 => Some(Value::Str("AcDbRotatedDimension".into())),
            1 => Some(Value::Str("AcDbAlignedDimension".into())),
            2 => Some(Value::Str("AcDb2LineAngularDimension".into())),
            3 => Some(Value::Str("AcDbDiametricDimension".into())),
            4 => Some(Value::Str("AcDbRadialDimension".into())),
            5 => Some(Value::Str("AcDb3PointAngularDimension".into())),
            6 => Some(Value::Str("AcDbOrdinateDimension".into())),
            _ => None,
        };
    }
    if !has_property(records, prop, false) {
        return None;
    }
    let real = |code| Value::Real(dxf_f64(records, code).unwrap_or(0.0));
    let text = |code| Value::Str(dxf_str(records, code).unwrap_or("").to_string());
    let point = |code| pt_to_lisp(dxf_pt(records, code).unwrap_or([0.0; 3]));
    Some(match prop {
        "STYLENAME" => text(3),
        "MEASUREMENT" => real(42),
        "TEXTROTATION" => real(53),
        "ROTATION" => real(50),
        "EXTLINE1POINT" => point(13),
        "EXTLINE2POINT" => point(14),
        _ => text(1),
    })
}

/// The group a new value goes to. `None`: not a property of its own.
pub(crate) fn put_property(
    br: &dyn CadBridge,
    records: &Records,
    prop: &str,
    val: &Value,
) -> Option<Result<(i16, DxfValue), LispError>> {
    if !has_property(records, prop, true) {
        return None;
    }
    let change = || -> Result<(i16, DxfValue), LispError> {
        let text = || match val {
            Value::Str(s) => Ok(s.clone()),
            other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        Ok(match prop {
            "STYLENAME" => {
                let style = text()?;
                if br.tbl_search("DIMSTYLE", &style).is_none() {
                    return Err(LispError::Cad(format!("Dimension style '{}' not found", style)));
                }
                (3, DxfValue::Str(style))
            }
            "TEXTROTATION" => (53, DxfValue::Real(val_to_f64(val)?)),
            "ROTATION" => (50, DxfValue::Real(val_to_f64(val)?)),
            "EXTLINE1POINT" => (13, DxfValue::Point(val_to_point(val)?)),
            "EXTLINE2POINT" => (14, DxfValue::Point(val_to_point(val)?)),
            _ => (1, DxfValue::Str(text()?)),
        })
    };
    Some(change())
}
