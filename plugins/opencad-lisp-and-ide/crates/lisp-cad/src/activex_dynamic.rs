//! ActiveX dynamic blocks: the properties of an insert, and extension dictionaries.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use lisp_core::{LispError, Value};

use crate::activex;
use crate::activex_items::vlax_bool;
use crate::bridge::{CadBridge, DxfValue, DynamicProperty};

const PROPERTY_PREFIX: u64 = crate::handle_space::DYN_PROPERTY;
pub(crate) const LABEL: &str = "IAcadDynamicBlockReferenceProperty";

/// One property of one insert. Its value is read from the drawing each time.
#[derive(Clone, PartialEq)]
struct PropertyRef {
    insert: u64,
    parameter: u64,
    name: String,
}

fn registry() -> &'static Mutex<HashMap<u64, Vec<PropertyRef>>> {
    static PROPERTIES: OnceLock<Mutex<HashMap<u64, Vec<PropertyRef>>>> = OnceLock::new();
    PROPERTIES.get_or_init(Default::default)
}

pub(crate) fn drop_scope(scope: u64) {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&scope);
}

fn intern(item: PropertyRef) -> u64 {
    let scope = activex::current_scope();
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    let all = map.entry(scope).or_default();
    let at = all.iter().position(|p| *p == item).unwrap_or_else(|| {
        all.push(item);
        all.len() - 1
    });
    PROPERTY_PREFIX | at as u64
}

pub(crate) fn is_property(handle: u64) -> bool {
    crate::handle_space::is_kind(handle, PROPERTY_PREFIX)
}

#[cfg(test)]
pub(crate) fn intern_for_test(insert: u64, parameter: u64, name: &str) -> u64 {
    intern(PropertyRef {
        insert,
        parameter,
        name: name.to_string(),
    })
}

#[cfg(test)]
pub(crate) fn has_id_in_current_scope_for_test(handle: u64) -> bool {
    let scope = activex::current_scope();
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&scope)
        .and_then(|all| all.get((handle & !crate::handle_space::PREFIX_MASK) as usize))
        .is_some()
}

/// The property and the insert it belongs to.
fn find(br: &dyn CadBridge, handle: u64) -> Result<(u64, DynamicProperty), LispError> {
    let scope = activex::current_scope();
    let item = registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&scope)
        .and_then(|all| all.get((handle & !crate::handle_space::PREFIX_MASK) as usize))
        .cloned();
    item.and_then(|item| {
        let p = read(br, item.insert)
            .ok()?
            .into_iter()
            .find(|p| p.parameter == item.parameter && p.name == item.name)?;
        Some((item.insert, p))
    })
    .ok_or_else(|| LispError::Cad("The dynamic block property no longer exists".into()))
}

fn definition(br: &dyn CadBridge, insert: u64) -> Option<String> {
    br.effective_block_name(insert).or_else(|| {
        let records = br.ent_get(insert, None).ok()?;
        activex::dxf_str(&records, 2).map(str::to_string)
    })
}

fn read(br: &dyn CadBridge, insert: u64) -> Result<Vec<DynamicProperty>, LispError> {
    match definition(br, insert) {
        Some(name) if br.block_is_dynamic(&name) => {
            br.dynamic_properties(&name, insert).map_err(LispError::Cad)
        }
        _ => Ok(Vec::new()),
    }
}

/// `GetDynamicBlockProperties`: a list of objects, empty for a plain block.
pub(crate) fn properties(br: &dyn CadBridge, insert: u64) -> Result<Value, LispError> {
    let all: Vec<Value> = read(br, insert)?
        .into_iter()
        .map(|p| {
            Value::VlaObject(intern(PropertyRef {
                insert,
                parameter: p.parameter,
                name: p.name,
            }))
        })
        .collect();
    Ok(Value::from_slice(&all))
}

fn lisp(value: &DxfValue) -> Value {
    match value {
        DxfValue::Str(s) => Value::Str(s.clone()),
        DxfValue::Int(n) => Value::Int(*n),
        DxfValue::Real(r) => Value::Real(*r),
        DxfValue::Point(p) => activex::pt_to_lisp(*p),
        DxfValue::Handle(h) => Value::Ename(*h),
        DxfValue::XData(_) => Value::Nil,
    }
}

pub(crate) fn has_property(prop: &str, writable: bool) -> bool {
    match prop {
        "VALUE" => true,
        "PROPERTYNAME" | "ALLOWEDVALUES" | "DESCRIPTION" | "READONLY" | "SHOW" | "UNITSTYPE"
        | "OBJECTNAME" => !writable,
        _ => false,
    }
}

pub(crate) fn get_property(
    br: &dyn CadBridge,
    handle: u64,
    prop: &str,
) -> Result<Value, LispError> {
    if !has_property(prop, false) {
        return Err(LispError::Cad(format!(
            "ActiveX property '{prop}' is not supported on {LABEL}"
        )));
    }
    if prop == "OBJECTNAME" {
        return Ok(Value::Str(LABEL.into()));
    }
    let (_, p) = find(br, handle)?;
    Ok(match prop {
        "VALUE" => lisp(&p.value),
        "PROPERTYNAME" => Value::Str(p.name),
        "ALLOWEDVALUES" => Value::from_slice(&p.allowed.iter().map(lisp).collect::<Vec<_>>()),
        "DESCRIPTION" => Value::Str(p.description),
        "READONLY" => vlax_bool(p.read_only),
        "SHOW" => vlax_bool(p.show),
        _ => Value::Int(i64::from(p.units)),
    })
}

/// A visibility state can be changed. Of the other parameters only the value the insert has
/// already is accepted.
pub(crate) fn put_property(
    br: &mut dyn CadBridge,
    handle: u64,
    prop: &str,
    val: &Value,
) -> Result<Value, LispError> {
    if !has_property(prop, true) {
        return Err(LispError::Cad(format!(
            "ActiveX property '{prop}' is not writable on {LABEL}"
        )));
    }
    let (insert, p) = find(br, handle)?;
    if p.read_only {
        return Err(LispError::Cad(format!(
            "The dynamic block property '{}' is read-only",
            p.name
        )));
    }
    let val = match val {
        Value::Variant(v) => &v.value,
        other => other,
    };
    let same = match (&p.value, val) {
        (DxfValue::Str(old), Value::Str(new)) => old == new,
        (DxfValue::Int(_) | DxfValue::Real(_), Value::Int(_) | Value::Real(_)) => {
            activex::val_to_f64(&lisp(&p.value))? == activex::val_to_f64(val)?
        }
        _ => false,
    };
    if same {
        return Ok(Value::Nil);
    }
    if let (DxfValue::Str(_), Value::Str(new)) = (&p.value, val) {
        if !p.allowed.contains(&DxfValue::Str(new.clone())) {
            return Err(LispError::Cad(format!(
                "'{new}' is not a value of the dynamic block property '{}'",
                p.name
            )));
        }
        br.set_visibility_state(insert, p.parameter, new)
            .map_err(LispError::Cad)?;
        return Ok(Value::Nil);
    }
    Err(LispError::Cad(format!(
        "The dynamic block property '{}' cannot be changed from a script yet",
        p.name
    )))
}

/// `IsDynamicBlock` and `HasExtensionDictionary` of a block definition.
pub(crate) fn definition_property(br: &dyn CadBridge, name: &str, prop: &str) -> Option<Value> {
    match prop {
        "ISDYNAMICBLOCK" => Some(vlax_bool(br.block_is_dynamic(name))),
        "HASEXTENSIONDICTIONARY" => Some(vlax_bool(definition_dictionary(br, name).is_some())),
        _ => None,
    }
}

/// The same of an entity.
pub(crate) fn entity_property(
    br: &dyn CadBridge,
    handle: u64,
    etype: &str,
    prop: &str,
) -> Option<Value> {
    has_entity_property(etype, prop).then(|| {
        vlax_bool(match prop {
            "ISDYNAMICBLOCK" => {
                definition(br, handle).is_some_and(|name| br.block_is_dynamic(&name))
            }
            _ => br.extension_dictionary(handle).is_some(),
        })
    })
}

pub(crate) fn has_entity_property(etype: &str, prop: &str) -> bool {
    prop == "HASEXTENSIONDICTIONARY" || (etype == "INSERT" && prop == "ISDYNAMICBLOCK")
}

pub(crate) fn definition_dictionary(br: &dyn CadBridge, name: &str) -> Option<u64> {
    br.extension_dictionary(br.block_record(name)?)
}

/// `GetExtensionDictionary`. One that is not there is not made.
pub(crate) fn dictionary(found: Option<u64>, extra: &[Value]) -> Result<Value, LispError> {
    if !extra.is_empty() {
        return Err(LispError::WrongArgCount {
            expected: "0",
            actual: extra.len(),
        });
    }
    found
        .map(Value::VlaObject)
        .ok_or_else(|| LispError::Cad("The object has no extension dictionary".into()))
}
