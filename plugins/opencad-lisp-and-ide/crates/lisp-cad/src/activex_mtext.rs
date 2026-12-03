//! MTEXT properties behind the `vla-` functions: the background mask.

use lisp_core::{LispError, Value};

use crate::activex::{dxf_i64, val_to_bool};
use crate::activex_items::vlax_bool;
use crate::bridge::DxfValue;

pub(crate) const DXF_NAME: &str = "MTEXT";

/// Mask flag bits (group 90): fill with the mask colour, use the drawing window colour.
const FILL: i64 = 1;
const WINDOW: i64 = 2;

pub(crate) fn has_property(prop_upper: &str) -> bool {
    prop_upper == "BACKGROUNDFILL"
}

pub(crate) fn get_property(records: &[(i16, DxfValue)], prop_upper: &str) -> Option<Value> {
    match prop_upper {
        "BACKGROUNDFILL" => Some(vlax_bool(dxf_i64(records, 90).unwrap_or(0) & FILL != 0)),
        _ => None,
    }
}

/// The groups to write for a property, or `None` when it is not one of these.
/// Switching on an active mask keeps its colour; switching on from off masks with
/// the drawing window colour (the stored colour stays for a later `entmod`).
/// The text frame bit (16) is kept either way.
pub(crate) fn put_property(
    records: &[(i16, DxfValue)],
    prop_upper: &str,
    val: &Value,
) -> Option<Result<Vec<(i16, DxfValue)>, LispError>> {
    if prop_upper != "BACKGROUNDFILL" {
        return None;
    }
    let flags = dxf_i64(records, 90).unwrap_or(0);
    let had_mask = flags & (FILL | WINDOW) != 0;
    let flags = match (val_to_bool(val), had_mask) {
        (true, true) => flags | FILL,
        (true, false) => flags | FILL | WINDOW,
        (false, _) => flags & !(FILL | WINDOW),
    };
    Some(Ok(vec![(90, DxfValue::Int(flags))]))
}
