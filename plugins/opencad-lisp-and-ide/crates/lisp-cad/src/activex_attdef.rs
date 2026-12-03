//! Attribute definitions (ATTDEF) behind the `vla-` functions, and the settings an attribute
//! (ATTRIB) shares with its definition. A property that is not here is `None`: the caller
//! handles the ones every entity has.

use lisp_core::{LispError, Symbol, Value};

use crate::activex::{
    dxf_f64, dxf_i64, dxf_pt, dxf_str, pt_to_lisp, val_to_bool, val_to_f64, val_to_point,
};
use crate::bridge::{CadBridge, DxfValue};

type Records = Vec<(i16, DxfValue)>;

/// The groups of the entity itself, without the MTEXT that follows 101 in an attribute of
/// several lines.
pub(crate) fn own_groups(records: &[(i16, DxfValue)]) -> &[(i16, DxfValue)] {
    &records[..long_text(records).unwrap_or(records.len())]
}

/// Where the MTEXT of an attribute of several lines starts.
fn long_text(records: &[(i16, DxfValue)]) -> Option<usize> {
    records.iter().position(|(code, _)| *code == 101)
}

/// The width of the lines grows with the definition; the first 41 is the width factor and stays.
pub(crate) fn scale_width(records: &mut [(i16, DxfValue)], etype: &str, factor: f64) {
    if let (Some(at), "ATTDEF") = (long_text(records), etype) {
        for (code, val) in &mut records[at..] {
            if let (41, DxfValue::Real(width)) = (*code, val) {
                *width *= factor;
            }
        }
    }
}

/// The properties of several lines, on a definition and on an attribute.
fn is_long_property(prop: &str) -> bool {
    matches!(
        prop,
        "MTEXTATTRIBUTE" | "MTEXTBOUNDARYWIDTH" | "MTEXTATTRIBUTECONTENT"
    )
}

/// The properties read from the MTEXT. `None`: the attribute's own groups have it.
fn get_long(records: &[(i16, DxfValue)], prop: &str) -> Option<Value> {
    let text = long_text(records).map(|at| &records[at..]);
    let content = text.unwrap_or(records);
    Some(match prop {
        "MTEXTATTRIBUTE" => Value::Sym(Symbol::new(if text.is_some() {
            ":VLAX-TRUE"
        } else {
            ":VLAX-FALSE"
        })),
        "MTEXTBOUNDARYWIDTH" => Value::Real(text.and_then(|t| dxf_f64(t, 41)).unwrap_or(0.0)),
        "MTEXTATTRIBUTECONTENT" => Value::Str(dxf_str(content, 1).unwrap_or("").to_string()),
        "TEXTSTRING" => Value::Str(dxf_str(text?, 1).unwrap_or("").to_string()),
        "INSERTIONPOINT" => pt_to_lisp(dxf_pt(text?, 10).unwrap_or([0.0; 3])),
        _ => return None,
    })
}

/// Changes a property of the MTEXT. `None`: the attribute's own groups have it.
fn put_long(
    records: &mut Records,
    etype: &str,
    prop: &str,
    val: &Value,
) -> Option<Result<(), LispError>> {
    let at = long_text(records);
    let shared = at.is_some() && matches!(prop, "TEXTSTRING" | "INSERTIONPOINT");
    (shared || is_long_property(prop)).then(|| set_long(records, etype, at, prop, val))
}

fn set_long(
    records: &mut Records,
    etype: &str,
    at: Option<usize>,
    prop: &str,
    val: &Value,
) -> Result<(), LispError> {
    if prop == "MTEXTATTRIBUTE" {
        match (at, val_to_bool(val)) {
            (None, true) => {
                let text = dxf_str(records, 1).unwrap_or("").to_string();
                records.extend([
                    (71, DxfValue::Int(if etype == "ATTDEF" { 4 } else { 2 })),
                    (101, DxfValue::Str("Embedded Object".into())),
                    (10, DxfValue::Point(dxf_pt(records, 10).unwrap_or([0.0; 3]))),
                    (41, DxfValue::Real(0.0)),
                    (1, DxfValue::Str(text)),
                ]);
            }
            (Some(at), false) => {
                let text = dxf_str(&records[at..], 1).unwrap_or("").replace("\\P", " ");
                records.truncate(at);
                if let Some((_, flag)) = records.iter_mut().rev().find(|(code, _)| *code == 71) {
                    *flag = DxfValue::Int(0);
                }
                set_dxf_code(records, 1, DxfValue::Str(text));
            }
            _ => {}
        }
        return Ok(());
    }
    let Some(at) = at else {
        return Err(LispError::Cad(
            "The attribute has one line; set MTextAttribute first".into(),
        ));
    };
    let (code, new) = match prop {
        "MTEXTBOUNDARYWIDTH" => {
            let width = val_to_f64(val)?;
            if !(width.is_finite() && width >= 0.0) {
                return Err(LispError::TypeError {
                    expected: "number not below 0",
                    actual: val.to_string(),
                });
            }
            (41, DxfValue::Real(width))
        }
        "INSERTIONPOINT" => {
            let to = val_to_point(val)?;
            let from = dxf_pt(&records[at..], 10).unwrap_or([0.0; 3]);
            for (code, val) in &mut records[..at] {
                if let (10 | 11, DxfValue::Point(p)) = (*code, val) {
                    *p = std::array::from_fn(|i| p[i] + to[i] - from[i]);
                }
            }
            (10, DxfValue::Point(to))
        }
        _ => {
            let text = string(val)?;
            set_dxf_code(records, 1, DxfValue::Str(text.clone()));
            (1, DxfValue::Str(text))
        }
    };
    match records[at..].iter_mut().find(|(c, _)| *c == code) {
        Some(record) => record.1 = new,
        None => records.push((code, new)),
    }
    Ok(())
}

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
        "ATTRIB" | "ATTDEF" if is_long_property(prop) => true,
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
    if matches!(etype, "ATTRIB" | "ATTDEF") {
        if let Some(value) = get_long(records, prop) {
            return Some(value);
        }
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
    if matches!(etype, "ATTRIB" | "ATTDEF") {
        if let Some(done) = put_long(records, etype, prop, val) {
            return Some(done);
        }
    }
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
