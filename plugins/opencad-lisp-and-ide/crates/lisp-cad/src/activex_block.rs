//! ActiveX block definitions: their members, making and deleting one, and the `Add...` methods
//! that draw into it.

use lisp_core::{LispError, Value};

use crate::activex::{self, TableItemKind, TableItemRef};
use crate::activex_dynamic;
use crate::activex_items::vlax_bool;
use crate::bridge::CadBridge;

fn is_layout(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("*MODEL_SPACE") || name.starts_with("*PAPER_SPACE")
}

fn count_args(extra: &[Value], count: usize, expected: &'static str) -> Result<(), LispError> {
    if extra.len() == count {
        return Ok(());
    }
    Err(LispError::WrongArgCount {
        expected,
        actual: extra.len(),
    })
}

/// The entities of the definition, for `vlax-for`, `Count` and `Item`.
pub(crate) fn items(br: &dyn CadBridge, name: &str) -> Result<Vec<Value>, LispError> {
    let members = br
        .block_members(name)
        .ok_or_else(|| LispError::Cad(format!("Block '{name}' not found")))?;
    Ok(members.into_iter().map(Value::VlaObject).collect())
}

pub(crate) fn has_property(prop: &str) -> bool {
    matches!(
        prop,
        "COUNT" | "ORIGIN" | "ISLAYOUT" | "ISXREF" | "ISDYNAMICBLOCK" | "HASEXTENSIONDICTIONARY"
    )
}

/// `None`: not a property served here.
pub(crate) fn get_property(
    br: &dyn CadBridge,
    name: &str,
    prop: &str,
) -> Option<Result<Value, LispError>> {
    if !has_property(prop) {
        return None;
    }
    if prop == "COUNT" {
        return Some(items(br, name).map(|all| Value::Int(all.len() as i64)));
    }
    if let Some(value) = activex_dynamic::definition_property(br, name, prop) {
        return Some(Ok(value));
    }
    let Some(record) = br.tbl_search("BLOCK", name) else {
        return Some(Err(LispError::Cad(format!("Block '{name}' not found"))));
    };
    Some(Ok(match prop {
        "ORIGIN" => activex::pt_to_lisp(activex::dxf_pt(&record, 10).unwrap_or([0.0; 3])),
        "ISLAYOUT" => vlax_bool(is_layout(name)),
        _ => vlax_bool(activex::dxf_i64(&record, 70).unwrap_or(0) & 4 != 0),
    }))
}

pub(crate) fn has_method(name: &str, method: &str) -> bool {
    matches!(method, "ITEM" | "GETEXTENSIONDICTIONARY")
        || (!is_layout(name) && (method == "DELETE" || draws(method)))
}

/// The methods of model space that work in a definition. A table cannot be made there.
fn draws(method: &str) -> bool {
    matches!(
        method,
        "ADDLINE"
            | "ADDCIRCLE"
            | "ADDARC"
            | "ADDTEXT"
            | "ADDMTEXT"
            | "ADDPOINT"
            | "ADDLIGHTWEIGHTPOLYLINE"
            | "ADDHATCH"
            | "ADDDIMALIGNED"
            | "ADDDIMARC"
            | "ADDDIMROTATED"
            | "INSERTBLOCK"
    )
}

/// A method of one definition.
pub(crate) fn invoke(
    br: &mut dyn CadBridge,
    handle: u64,
    item: &TableItemRef,
    method: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    let name = item.name.as_str();
    if !has_method(name, method) {
        return Err(LispError::Cad(format!(
            "ActiveX method '{method}' is not supported on IAcadBlock '{name}'"
        )));
    }
    match method {
        "ITEM" => {
            count_args(extra, 1, "1 (index)")?;
            let index = activex::val_to_f64(&extra[0])?;
            let all = items(br, name)?;
            (index >= 0.0)
                .then(|| all.get(index as usize).cloned())
                .flatten()
                .ok_or_else(|| LispError::Cad(format!("Collection index {index} out of range")))
        }
        "GETEXTENSIONDICTIONARY" => {
            activex_dynamic::dictionary(activex_dynamic::definition_dictionary(br, name), extra)
        }
        "DELETE" => {
            count_args(extra, 0, "0")?;
            br.block_delete(name).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        _ => {
            br.block_target(Some(name));
            let made = activex::invoke_space_method(br, handle, method, extra);
            br.block_target(None);
            made
        }
    }
}

/// `Blocks.Add`: a new, empty definition, or the one that has the name already.
pub(crate) fn add(br: &mut dyn CadBridge, extra: &[Value]) -> Result<Value, LispError> {
    count_args(extra, 2, "2 (origin name)")?;
    let origin = activex::val_to_point(&extra[0])?;
    let Value::Str(name) = &extra[1] else {
        return Err(LispError::TypeError {
            expected: "block name string",
            actual: extra[1].to_string(),
        });
    };
    let name = name.trim();
    let existing = activex::collect_table_names(br, "BLOCK")
        .into_iter()
        .find(|n| n.eq_ignore_ascii_case(name));
    let name = match existing {
        Some(name) => name,
        None => {
            if origin.iter().any(|v| *v != 0.0) {
                return Err(LispError::Cad(format!(
                    "Block '{name}': only the origin 0,0,0 is supported"
                )));
            }
            br.block_make(name).map_err(LispError::Cad)?;
            name.to_string()
        }
    };
    Ok(Value::VlaObject(activex::intern_table_item(
        TableItemKind::Block,
        &name,
    )))
}
