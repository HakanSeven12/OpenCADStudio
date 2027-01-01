//! Named groups behind the `vla-` functions (`Groups` of the document, `Add`, `Item`,
//! `AppendItems`), and `SaveAs` of the document.

use lisp_core::{LispError, Value};

use crate::activex::{intern_table_item, TableItemKind, VLA_DOC, VLA_SYNTHETIC_PREFIX};
use crate::bridge::CadBridge;

pub const VLA_GROUPS: u64 = VLA_SYNTHETIC_PREFIX | 11;

fn group_object(name: &str) -> Value {
    Value::VlaObject(intern_table_item(TableItemKind::Group, name))
}

fn one_arg<'a>(extra: &'a [Value], expected: &'static str) -> Result<&'a Value, LispError> {
    match extra {
        [only] => Ok(only),
        _ => Err(LispError::WrongArgCount {
            expected,
            actual: extra.len(),
        }),
    }
}

/// The members of `name`, as the group holds them.
fn members(br: &dyn CadBridge, name: &str) -> Result<Vec<u64>, LispError> {
    br.group_members(name)
        .ok_or_else(|| LispError::Cad(format!("Group '{name}' not found")))
}

/// `vlax-for` over the document's groups.
pub(crate) fn collection(br: &dyn CadBridge) -> Vec<Value> {
    br.group_names().iter().map(|n| group_object(n)).collect()
}

/// `vlax-for` over one group: its entities.
pub(crate) fn items(br: &dyn CadBridge, name: &str) -> Result<Vec<Value>, LispError> {
    Ok(members(br, name)?
        .into_iter()
        .map(Value::VlaObject)
        .collect())
}

pub(crate) fn collection_property(br: &dyn CadBridge, prop: &str) -> Result<Value, LispError> {
    match prop {
        "COUNT" => Ok(Value::Int(br.group_names().len() as i64)),
        "OBJECTNAME" => Ok(Value::Str("IAcadGroups".into())),
        "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
        _ => Err(LispError::Cad(format!(
            "ActiveX property '{prop}' is not supported on IAcadGroups"
        ))),
    }
}

pub(crate) fn collection_has_property(prop: &str, write: bool) -> bool {
    !write && matches!(prop, "COUNT" | "OBJECTNAME" | "DOCUMENT")
}

/// `Item` by index or name, and `Add` of an empty group.
pub(crate) fn collection_method(
    br: &mut dyn CadBridge,
    method: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    match method {
        "ITEM" => {
            let names = br.group_names();
            let found = match one_arg(extra, "1 (index or name)")? {
                Value::Int(i) => usize::try_from(*i).ok().and_then(|i| names.get(i)),
                Value::Str(s) => names.iter().find(|n| n.eq_ignore_ascii_case(s)),
                other => {
                    return Err(LispError::TypeError {
                        expected: "integer index or group name string",
                        actual: other.to_string(),
                    })
                }
            };
            let name =
                found.ok_or_else(|| LispError::Cad(format!("Group {} not found", extra[0])))?;
            Ok(group_object(name))
        }
        "ADD" => {
            let name = match one_arg(extra, "1 (name)")? {
                Value::Str(s) => s.trim().to_string(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            let before = br.group_names();
            br.add_group(&name).map_err(LispError::Cad)?;
            // `*` makes an unnamed group; the drawing names it (`*A1`, ...).
            let name = if name == "*" {
                br.group_names()
                    .into_iter()
                    .find(|made| !before.contains(made))
                    .unwrap_or(name)
            } else {
                name
            };
            Ok(group_object(&name))
        }
        _ => Err(LispError::Cad(format!(
            "ActiveX method '{method}' is not supported on IAcadGroups"
        ))),
    }
}

pub(crate) fn collection_has_method(method: &str) -> bool {
    matches!(method, "ITEM" | "ADD")
}

pub(crate) fn property(br: &dyn CadBridge, name: &str, prop: &str) -> Result<Value, LispError> {
    match prop {
        "NAME" => Ok(Value::Str(name.to_string())),
        "COUNT" => Ok(Value::Int(members(br, name)?.len() as i64)),
        "OBJECTNAME" => Ok(Value::Str("IAcadGroup".into())),
        "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
        _ => Err(LispError::Cad(format!(
            "ActiveX property '{prop}' is not supported on IAcadGroup"
        ))),
    }
}

pub(crate) fn has_property(prop: &str, write: bool) -> bool {
    !write && matches!(prop, "NAME" | "COUNT" | "OBJECTNAME" | "DOCUMENT")
}

/// The objects of `AppendItems`: an array of objects, a list of them or one object.
fn objects(val: &Value) -> Result<Vec<u64>, LispError> {
    let val = match val {
        Value::Variant(v) => &v.value,
        other => other,
    };
    let list = match val {
        Value::SafeArray(a) => a.items.borrow().clone(),
        Value::VlaObject(_) => vec![val.clone()],
        other => other.to_vec().ok_or_else(|| LispError::TypeError {
            expected: "array of objects",
            actual: other.to_string(),
        })?,
    };
    list.iter()
        .map(|object| match object {
            Value::VlaObject(h) => Ok(*h),
            other => Err(LispError::TypeError {
                expected: "VLA-object",
                actual: other.to_string(),
            }),
        })
        .collect()
}

/// `AppendItems` and `Item` (a member by index) of one group.
pub(crate) fn invoke(
    br: &mut dyn CadBridge,
    name: &str,
    method: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    match method {
        "APPENDITEMS" => {
            let handles = objects(one_arg(extra, "1 (objects)")?)?;
            br.append_to_group(name, &handles).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        "REMOVEITEMS" => {
            let handles = objects(one_arg(extra, "1 (objects)")?)?;
            br.remove_from_group(name, &handles).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        "DELETE" => {
            if !extra.is_empty() {
                return Err(LispError::WrongArgCount { expected: "0", actual: extra.len() });
            }
            br.delete_group(name).map_err(LispError::Cad)?;
            Ok(Value::Nil)
        }
        "ITEM" => {
            let all = members(br, name)?;
            match one_arg(extra, "1 (index)")? {
                Value::Int(i) => usize::try_from(*i)
                    .ok()
                    .and_then(|i| all.get(i))
                    .map(|h| Value::VlaObject(*h))
                    .ok_or_else(|| LispError::Cad(format!("Group '{name}' has no item {i}"))),
                other => Err(LispError::TypeError {
                    expected: "integer index",
                    actual: other.to_string(),
                }),
            }
        }
        _ => Err(LispError::Cad(format!(
            "ActiveX method '{method}' is not supported on IAcadGroup"
        ))),
    }
}

pub(crate) fn has_method(method: &str) -> bool {
    matches!(method, "APPENDITEMS" | "REMOVEITEMS" | "DELETE" | "ITEM")
}

/// `(vla-SaveAs doc path [type])`: the type, when given, is not used; the file's
/// extension says DWG or DXF.
pub(crate) fn save_as(br: &mut dyn CadBridge, extra: &[Value]) -> Result<Value, LispError> {
    if !(1..=3).contains(&extra.len()) {
        return Err(LispError::WrongArgCount {
            expected: "1 to 3 (path [type [options]])",
            actual: extra.len(),
        });
    }
    let path = match &extra[0] {
        Value::Str(s) if !s.trim().is_empty() => s.trim().to_string(),
        other => {
            return Err(LispError::TypeError {
                expected: "file name string",
                actual: other.to_string(),
            })
        }
    };
    br.save_document_as(&path).map_err(LispError::Cad)?;
    Ok(Value::Nil)
}
