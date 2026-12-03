//! Multileader content behind the `vla-` functions: `ContentType`, `ContentBlockName`,
//! `TextString`, and `GetBlockAttributeValue` / `SetBlockAttributeValue` (with their
//! `32` forms) for the attributes of block content.
//!
//! They work on the `entget` list: 172 content type, 304 text, 344 block record, and
//! per attribute a 330 (its definition) followed by 177, 44 and 302.

use lisp_core::{LispError, Value};

use crate::activex::{dxf_i64, dxf_str};
use crate::bridge::{CadBridge, DxfValue};

pub(crate) const DXF_NAME: &str = "MULTILEADER";

const BLOCK_CONTENT: i64 = 1;
const MTEXT_CONTENT: i64 = 2;

pub(crate) fn has_property(prop: &str, write: bool) -> bool {
    match prop {
        "TEXTSTRING" => true,
        "CONTENTTYPE" | "CONTENTBLOCKNAME" => !write,
        _ => false,
    }
}

pub(crate) fn has_method(method: &str) -> bool {
    matches!(
        method,
        "GETBLOCKATTRIBUTEVALUE"
            | "GETBLOCKATTRIBUTEVALUE32"
            | "SETBLOCKATTRIBUTEVALUE"
            | "SETBLOCKATTRIBUTEVALUE32"
    )
}

/// `None`: not a property of its own.
pub(crate) fn get_property(
    br: &dyn CadBridge,
    records: &[(i16, DxfValue)],
    prop: &str,
) -> Option<Result<Value, LispError>> {
    let content = dxf_i64(records, 172).unwrap_or(0);
    Some(match prop {
        "CONTENTTYPE" => Ok(Value::Int(content)),
        "TEXTSTRING" => Ok(Value::Str(dxf_str(records, 304).unwrap_or("").to_owned())),
        "CONTENTBLOCKNAME" => Ok(Value::Str(
            block_record(records)
                .and_then(|record| br.block_record_name(record))
                .unwrap_or_default(),
        )),
        _ => return None,
    })
}

/// `None`: not a property of its own.
pub(crate) fn put_property(
    br: &mut dyn CadBridge,
    records: &[(i16, DxfValue)],
    prop: &str,
    val: &Value,
) -> Option<Result<Value, LispError>> {
    if prop != "TEXTSTRING" {
        return None;
    }
    let mut run = || -> Result<Value, LispError> {
        let Value::Str(text) = val else {
            return Err(LispError::TypeError {
                expected: "string",
                actual: val.to_string(),
            });
        };
        if dxf_i64(records, 172) != Some(MTEXT_CONTENT) {
            return Err(LispError::Cad("The multileader has no text content".into()));
        }
        let mut records = records.to_vec();
        match records.iter().position(|(c, _)| *c == 304) {
            Some(i) => records[i].1 = DxfValue::Str(text.clone()),
            None => records.push((304, DxfValue::Str(text.clone()))),
        }
        br.ent_mod(&records)
            .map(|_| Value::Nil)
            .map_err(LispError::Cad)
    };
    Some(run())
}

fn block_record(records: &[(i16, DxfValue)]) -> Option<u64> {
    records.iter().find_map(|(c, v)| match (c, v) {
        (344, DxfValue::Handle(h)) => Some(*h),
        _ => None,
    })
}

/// The attribute definition named by an object id or an object.
fn definition_id(val: &Value) -> Result<u64, LispError> {
    match val {
        Value::Int(id) if *id > 0 => Ok(*id as u64),
        Value::VlaObject(h) => Ok(*h),
        other => Err(LispError::TypeError {
            expected: "attribute definition id",
            actual: other.to_string(),
        }),
    }
}

/// Index in `records` of the 302 of the attribute of `definition`.
fn value_index(records: &[(i16, DxfValue)], definition: u64) -> Option<usize> {
    let start = records.windows(2).position(
        |pair| matches!(pair, [(330, DxfValue::Handle(h)), (177, _)] if *h == definition),
    )?;
    records[start + 2..]
        .iter()
        .take_while(|(c, _)| *c != 330)
        .position(|(c, _)| *c == 302)
        .map(|offset| start + 2 + offset)
}

/// `None`: not a method of its own.
pub(crate) fn invoke(
    br: &mut dyn CadBridge,
    records: &[(i16, DxfValue)],
    method: &str,
    extra: &[Value],
) -> Option<Result<Value, LispError>> {
    if !has_method(method) {
        return None;
    }
    let set = method.starts_with("SET");
    let mut run = || -> Result<Value, LispError> {
        let wanted = if set { 2 } else { 1 };
        if extra.len() != wanted {
            return Err(LispError::WrongArgCount {
                expected: if set {
                    "2 (attribute definition id, value)"
                } else {
                    "1 (attribute definition id)"
                },
                actual: extra.len(),
            });
        }
        if dxf_i64(records, 172) != Some(BLOCK_CONTENT) {
            return Err(LispError::Cad(
                "The multileader has no block content".into(),
            ));
        }
        let definition = definition_id(&extra[0])?;
        let own = value_index(records, definition);
        if !set {
            if let Some(i) = own {
                return Ok(Value::Str(
                    dxf_str(&records[i..=i], 302).unwrap_or("").to_owned(),
                ));
            }
            // Not set on this multileader: the definition's default value.
            let defaults = br.ent_get(definition, None).map_err(LispError::Cad)?;
            if dxf_str(&defaults, 0) != Some("ATTDEF") {
                return Err(LispError::Cad("Not an attribute definition".into()));
            }
            return Ok(Value::Str(dxf_str(&defaults, 1).unwrap_or("").to_owned()));
        }
        let Value::Str(text) = &extra[1] else {
            return Err(LispError::TypeError {
                expected: "string",
                actual: extra[1].to_string(),
            });
        };
        let mut records = records.to_vec();
        match own {
            Some(i) => records[i].1 = DxfValue::Str(text.clone()),
            None => {
                let defaults = br.ent_get(definition, None).map_err(LispError::Cad)?;
                if dxf_str(&defaults, 0) != Some("ATTDEF") {
                    return Err(LispError::Cad("Not an attribute definition".into()));
                }
                let index = records.iter().filter(|(c, _)| *c == 177).count() as i64;
                records.extend([
                    (330, DxfValue::Handle(definition)),
                    (177, DxfValue::Int(index)),
                    (44, DxfValue::Real(0.0)),
                    (302, DxfValue::Str(text.clone())),
                ]);
            }
        }
        br.ent_mod(&records)
            .map(|_| Value::Nil)
            .map_err(LispError::Cad)
    };
    Some(run())
}
