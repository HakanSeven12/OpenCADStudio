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

/// The dimension variables one dimension overrides: the `ACAD` XDATA record that starts
/// with "DSTYLE" and lists (variable group code, typed value) pairs between braces.
const DSTYLE_APP: &str = "ACAD";
const DSTYLE_TAG: &str = "DSTYLE";
/// DIMTXT, the text height, in the style's groups and in an override list.
const DIMTXT_CODE: i16 = 140;

type Override = (i16, (i16, DxfValue));

fn dstyle_record(br: &dyn CadBridge, handle: u64) -> Option<Records> {
    let records = br.ent_get(handle, Some(&[DSTYLE_APP.to_string()])).ok()?;
    records.into_iter().find_map(|(code, value)| match value {
        DxfValue::XData(apps) if code == -3 => {
            apps.into_iter().find(|(app, _)| app.eq_ignore_ascii_case(DSTYLE_APP)).map(|(_, r)| r)
        }
        _ => None,
    })
}

/// The overrides in a record, `None` when the record is not a DSTYLE list.
fn dstyle_overrides(record: &Records) -> Option<Vec<Override>> {
    match record.first() {
        Some((1000, DxfValue::Str(tag))) if tag == DSTYLE_TAG => {}
        _ => return None,
    }
    let mut out = Vec::new();
    let mut it = record[1..].iter().filter(|(c, _)| *c != 1002);
    while let Some((code, value)) = it.next() {
        if *code != 1070 {
            continue;
        }
        let (Some(var), Some(typed)) = (match value {
            DxfValue::Int(n) => i16::try_from(*n).ok(),
            _ => None,
        }, it.next()) else {
            break;
        };
        out.push((var, typed.clone()));
    }
    Some(out)
}

fn dstyle_record_from(overrides: &[Override]) -> Records {
    let mut record = vec![(1000, DxfValue::Str(DSTYLE_TAG.into())), (1002, DxfValue::Str("{".into()))];
    for (var, typed) in overrides {
        record.push((1070, DxfValue::Int(i64::from(*var))));
        record.push(typed.clone());
    }
    record.push((1002, DxfValue::Str("}".into())));
    record
}

/// The text height of a dimension: its own override, else its style's, else DIMTXT.
fn text_height(br: &dyn CadBridge, handle: u64, records: &Records) -> f64 {
    let own = dstyle_record(br, handle)
        .as_ref()
        .and_then(dstyle_overrides)
        .and_then(|list| list.into_iter().find(|(var, _)| *var == DIMTXT_CODE))
        .and_then(|(_, (_, value))| match value {
            DxfValue::Real(r) => Some(r),
            DxfValue::Int(n) => Some(n as f64),
            _ => None,
        });
    own.or_else(|| {
        let style = dxf_str(records, 3)?;
        dxf_f64(&br.tbl_search("DIMSTYLE", style)?, DIMTXT_CODE)
    })
    .or_else(|| match br.get_var("DIMTXT") {
        Ok(DxfValue::Real(r)) => Some(r),
        Ok(DxfValue::Int(n)) => Some(n as f64),
        _ => None,
    })
    .unwrap_or(0.0)
}

pub(crate) fn has_property(records: &Records, prop: &str, write: bool) -> bool {
    match prop {
        "TEXTSTRING" | "TEXTOVERRIDE" | "TEXTROTATION" | "STYLENAME" | "TEXTHEIGHT" => true,
        "MEASUREMENT" => !write,
        "EXTLINE1POINT" | "EXTLINE2POINT" => kind(records) <= 1,
        "ROTATION" => kind(records) == 0,
        _ => false,
    }
}

/// `None`: not a property of its own, the common ones answer.
pub(crate) fn get_property(br: &dyn CadBridge, handle: u64, records: &Records, prop: &str) -> Option<Value> {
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
        "TEXTHEIGHT" => Value::Real(text_height(br, handle, records)),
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
    handle: u64,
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
            "TEXTHEIGHT" => {
                let height = val_to_f64(val)?;
                if !height.is_finite() || height <= 0.0 {
                    return Err(LispError::Cad("The text height must be greater than zero".into()));
                }
                // Only this dimension's own DIMTXT changes; the other overrides stay.
                let mut overrides = match dstyle_record(br, handle) {
                    None => Vec::new(),
                    Some(record) => dstyle_overrides(&record).ok_or_else(|| {
                        LispError::Cad("This dimension's ACAD data is not a dimension variable list".into())
                    })?,
                };
                let typed = (1040, DxfValue::Real(height));
                match overrides.iter_mut().find(|(var, _)| *var == DIMTXT_CODE) {
                    Some(slot) => slot.1 = typed,
                    None => overrides.push((DIMTXT_CODE, typed)),
                }
                (-3, DxfValue::XData(vec![(DSTYLE_APP.to_string(), dstyle_record_from(&overrides))]))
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
