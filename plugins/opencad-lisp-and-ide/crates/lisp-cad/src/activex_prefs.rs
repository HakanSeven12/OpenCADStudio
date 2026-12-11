//! ActiveX application preferences: `Preferences` and its `Drafting` page.
//!
//! The host has no such settings for LISP to read, so the values start at the
//! reference defaults. Routines that draw their own snap markers read them; a
//! value a routine sets is kept for the session, so reading it back gives what
//! was set.

use std::cell::RefCell;
use std::collections::HashMap;

use lisp_core::{LispError, Value};

use crate::activex::VLA_SYNTHETIC_PREFIX;
use crate::activex_items::vlax_bool;

pub const VLA_PREFERENCES: u64 = VLA_SYNTHETIC_PREFIX | 12;
pub const VLA_PREF_DRAFTING: u64 = VLA_SYNTHETIC_PREFIX | 13;

#[derive(Clone, Copy)]
enum Kind {
    Bool(bool),
    /// Default, lowest and highest value.
    Int(i64, i64, i64),
}

/// The `Drafting` properties with their defaults.
const DRAFTING: &[(&str, Kind)] = &[
    ("ALIGNMENTPOINTACQUISITION", Kind::Int(0, 0, 1)),
    ("AUTOSNAPAPERTURE", Kind::Bool(false)),
    ("AUTOSNAPAPERTURESIZE", Kind::Int(10, 1, 50)),
    ("AUTOSNAPMAGNET", Kind::Bool(true)),
    ("AUTOSNAPMARKER", Kind::Bool(true)),
    // acYellow
    ("AUTOSNAPMARKERCOLOR", Kind::Int(2, 1, 7)),
    ("AUTOSNAPMARKERSIZE", Kind::Int(5, 1, 20)),
    ("AUTOSNAPTOOLTIP", Kind::Bool(true)),
    ("AUTOTRACKTOOLTIP", Kind::Bool(true)),
    ("FULLSCREENTRACKINGVECTOR", Kind::Bool(true)),
    ("POLARTRACKINGVECTOR", Kind::Bool(true)),
];

thread_local! {
    static SET: RefCell<HashMap<(u64, &'static str), Value>> = RefCell::new(HashMap::new());
}

pub(crate) fn drop_scope(scope: u64) {
    SET.with(|s| s.borrow_mut().retain(|(sc, _), _| *sc != scope));
}

pub fn is_prefs(handle: u64) -> bool {
    handle == VLA_PREFERENCES || handle == VLA_PREF_DRAFTING
}

pub fn label(handle: u64) -> &'static str {
    if handle == VLA_PREFERENCES {
        "IAcadPreferences"
    } else {
        "IAcadPreferencesDrafting"
    }
}

fn drafting(prop: &str) -> Option<(&'static str, Kind)> {
    DRAFTING.iter().find(|(name, _)| *name == prop).copied()
}

fn common(handle: u64, prop: &str) -> Option<Value> {
    match prop {
        "OBJECTNAME" => Some(Value::Str(label(handle).into())),
        "APPLICATION" => Some(Value::VlaObject(crate::activex::VLA_APP)),
        _ => None,
    }
}

pub fn get_property(handle: u64, prop: &str) -> Result<Value, LispError> {
    if let Some(v) = common(handle, prop) {
        return Ok(v);
    }
    if handle == VLA_PREFERENCES && prop == "DRAFTING" {
        return Ok(Value::VlaObject(VLA_PREF_DRAFTING));
    }
    if handle == VLA_PREF_DRAFTING {
        if let Some((name, kind)) = drafting(prop) {
            let scope = crate::activex::current_scope();
            let set = SET.with(|s| s.borrow().get(&(scope, name)).cloned());
            return Ok(set.unwrap_or(match kind {
                Kind::Bool(on) => vlax_bool(on),
                Kind::Int(v, _, _) => Value::Int(v),
            }));
        }
    }
    Err(LispError::Cad(format!(
        "ActiveX property '{}' is not supported on {}",
        prop,
        label(handle)
    )))
}

pub fn has_property(handle: u64, prop: &str, check_writable: bool) -> bool {
    if handle == VLA_PREF_DRAFTING && drafting(prop).is_some() {
        return true;
    }
    !check_writable
        && (common(handle, prop).is_some() || (handle == VLA_PREFERENCES && prop == "DRAFTING"))
}

pub fn put_property(handle: u64, prop: &str, val: &Value) -> Result<Value, LispError> {
    let found = if handle == VLA_PREF_DRAFTING {
        drafting(prop)
    } else {
        None
    };
    let Some((name, kind)) = found else {
        return Err(LispError::Cad(format!(
            "ActiveX property '{}' is not writable on {}",
            prop,
            label(handle)
        )));
    };
    let value = match (kind, val) {
        (Kind::Int(_, lo, hi), Value::Int(n)) if (lo..=hi).contains(n) => Value::Int(*n),
        (Kind::Int(_, lo, hi), _) => {
            return Err(LispError::Cad(format!(
                "{} takes an integer from {} to {}",
                prop, lo, hi
            )))
        }
        (Kind::Bool(_), Value::Sym(s)) if s.as_str() == ":VLAX-TRUE" => vlax_bool(true),
        (Kind::Bool(_), Value::Sym(s)) if s.as_str() == ":VLAX-FALSE" => vlax_bool(false),
        (Kind::Bool(_), Value::Nil) => vlax_bool(false),
        (Kind::Bool(_), Value::T) => vlax_bool(true),
        (Kind::Bool(_), other) => {
            return Err(LispError::TypeError {
                expected: ":vlax-true or :vlax-false",
                actual: other.to_string(),
            })
        }
    };
    let scope = crate::activex::current_scope();
    SET.with(|s| s.borrow_mut().insert((scope, name), value));
    Ok(Value::Nil)
}
