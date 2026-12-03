//! Attribute definitions (ATTDEF) behind the `vla-` functions, and the settings an attribute
//! (ATTRIB) shares with its definition. A property that is not here is `None`: the caller
//! handles the ones every entity has.

use lisp_core::{LispError, Symbol, Value};

use crate::activex::{
    dxf_f64, dxf_i64, dxf_pt, dxf_str, pt_to_lisp, val_to_bool, val_to_f64, val_to_point,
};
use crate::bridge::{CadBridge, DxfValue};

type Records = Vec<(i16, DxfValue)>;

/// The bit of group 70 behind a yes/no property.
fn flag(prop: &str) -> Option<i64> {
    Some(match prop {
        "INVISIBLE" => 1,
        "CONSTANT" => 2,
        "VERIFY" => 4,
        "PRESET" => 8,
        _ => return None,
    })
}

/// Whether the property is one of these, for `vlax-property-available-p`.
pub(crate) fn has_property(etype: &str, prop: &str, writable: bool) -> bool {
    match etype {
        "ATTRIB" => {
            matches!(prop, "LOCKPOSITION" | "INVISIBLE") || (prop == "CONSTANT" && !writable)
        }
        "ATTDEF" => {
            flag(prop).is_some()
                || matches!(
                    prop,
                    "LOCKPOSITION"
                        | "TAGSTRING"
                        | "PROMPTSTRING"
                        | "TEXTSTRING"
                        | "HEIGHT"
                        | "ROTATION"
                        | "SCALEFACTOR"
                        | "OBLIQUEANGLE"
                        | "INSERTIONPOINT"
                        | "TEXTALIGNMENTPOINT"
                        | "STYLENAME"
                        | "ALIGNMENT"
                )
        }
        _ => false,
    }
}

/// The Alignment property: 0 to 5 are the horizontal justifications on the baseline, then
/// three each for top, middle and bottom.
fn alignment(records: &[(i16, DxfValue)]) -> i64 {
    let h = dxf_i64(records, 72).unwrap_or(0);
    match dxf_i64(records, 74).unwrap_or(0) {
        3 => 6 + h.clamp(0, 2),
        2 => 9 + h.clamp(0, 2),
        1 => 12 + h.clamp(0, 2),
        _ => h,
    }
}

pub(crate) fn get_property(records: &[(i16, DxfValue)], etype: &str, prop: &str) -> Option<Value> {
    if etype == "ATTDEF" && matches!(prop, "OBJECTNAME" | "ENTITYNAME") {
        return Some(Value::Str("AcDbAttributeDefinition".into()));
    }
    if !has_property(etype, prop, false) {
        return None;
    }
    let truth = |on: bool| Value::Sym(Symbol::new(if on { ":VLAX-TRUE" } else { ":VLAX-FALSE" }));
    let text = |code| Value::Str(dxf_str(records, code).unwrap_or("").to_string());
    let real = |code, default| Value::Real(dxf_f64(records, code).unwrap_or(default));
    let point = |code| pt_to_lisp(dxf_pt(records, code).unwrap_or([0.0; 3]));
    if let Some(bit) = flag(prop) {
        return Some(truth(dxf_i64(records, 70).unwrap_or(0) & bit != 0));
    }
    Some(match prop {
        "LOCKPOSITION" => truth(dxf_i64(records, 280).unwrap_or(0) != 0),
        "TAGSTRING" => text(2),
        "PROMPTSTRING" => text(3),
        "TEXTSTRING" => text(1),
        "STYLENAME" => text(7),
        "HEIGHT" => real(40, 2.5),
        "ROTATION" => real(50, 0.0),
        "SCALEFACTOR" => real(41, 1.0),
        "OBLIQUEANGLE" => real(51, 0.0),
        "INSERTIONPOINT" => point(10),
        "TEXTALIGNMENTPOINT" => point(11),
        "ALIGNMENT" => Value::Int(alignment(records)),
        _ => return None,
    })
}

/// Changes the entity's list. `None`: not one of these properties.
pub(crate) fn put_property(
    br: &mut dyn CadBridge,
    records: &mut Records,
    etype: &str,
    prop: &str,
    val: &Value,
) -> Option<Result<(), LispError>> {
    has_property(etype, prop, true).then(|| set(br, records, prop, val))
}

fn string(val: &Value) -> Result<String, LispError> {
    match val {
        Value::Str(s) => Ok(s.clone()),
        other => Err(LispError::TypeError {
            expected: "string",
            actual: other.to_string(),
        }),
    }
}

fn set(
    br: &mut dyn CadBridge,
    records: &mut Records,
    prop: &str,
    val: &Value,
) -> Result<(), LispError> {
    if let Some(bit) = flag(prop) {
        let old = dxf_i64(records, 70).unwrap_or(0);
        let new = if val_to_bool(val) {
            old | bit
        } else {
            old & !bit
        };
        set_dxf_code(records, 70, DxfValue::Int(new));
        return Ok(());
    }
    let (code, new) = match prop {
        "LOCKPOSITION" => (280, DxfValue::Int(val_to_bool(val) as i64)),
        "TAGSTRING" => {
            let tag = string(val)?;
            if tag.is_empty() || tag.contains(char::is_whitespace) {
                return Err(LispError::Cad(
                    "An attribute tag cannot be empty or have spaces".into(),
                ));
            }
            (2, DxfValue::Str(tag))
        }
        "PROMPTSTRING" => (3, DxfValue::Str(string(val)?)),
        "TEXTSTRING" => (1, DxfValue::Str(string(val)?)),
        "STYLENAME" => {
            let style = string(val)?;
            if br.tbl_search("STYLE", &style).is_none() {
                return Err(LispError::Cad(format!("Text style '{style}' not found")));
            }
            (7, DxfValue::Str(style))
        }
        "HEIGHT" | "SCALEFACTOR" => {
            let n = val_to_f64(val)?;
            if !(n.is_finite() && n > 0.0) {
                return Err(LispError::TypeError {
                    expected: "positive number",
                    actual: val.to_string(),
                });
            }
            (if prop == "HEIGHT" { 40 } else { 41 }, DxfValue::Real(n))
        }
        "ROTATION" => (50, DxfValue::Real(val_to_f64(val)?)),
        "OBLIQUEANGLE" => (51, DxfValue::Real(val_to_f64(val)?)),
        "INSERTIONPOINT" => (10, DxfValue::Point(val_to_point(val)?)),
        "TEXTALIGNMENTPOINT" => {
            if alignment(records) == 0 {
                return Err(LispError::Cad(
                    "TextAlignmentPoint does not apply to left-aligned text; use InsertionPoint"
                        .into(),
                ));
            }
            (11, DxfValue::Point(val_to_point(val)?))
        }
        _ => {
            let n = val_to_f64(val)? as i64;
            let (h, v) = match n {
                0..=5 => (n, 0),
                6..=8 => (n - 6, 3),
                9..=11 => (n - 9, 2),
                12..=14 => (n - 12, 1),
                _ => {
                    return Err(LispError::Cad(format!(
                        "Alignment must be 0 to 14, not {n}"
                    )))
                }
            };
            // Left text has no alignment point yet: it starts where the text is.
            if alignment(records) == 0 {
                let at = dxf_pt(records, 10).unwrap_or([0.0; 3]);
                set_dxf_code(records, 11, DxfValue::Point(at));
            }
            set_dxf_code(records, 72, DxfValue::Int(h));
            (74, DxfValue::Int(v))
        }
    };
    set_dxf_code(records, code, new);
    Ok(())
}

fn set_dxf_code(records: &mut Vec<(i16, DxfValue)>, code: i16, val: DxfValue) {
    match records.iter_mut().find(|(c, _)| *c == code) {
        Some(record) => record.1 = val,
        None => records.push((code, val)),
    }
}
