//! Making and copying layouts behind the `vla-` functions: `Add` on the layouts collection,
//! `Block` and `CopyFrom` of a layout, and `CopyObjects` of the document.

use crate::activex_items::text as string;
use std::cell::RefCell;
use std::rc::Rc;

use lisp_core::{Env, LispError, Symbol, Value};

use crate::activex::{intern_table_item, lookup_table_item, TableItemKind};
use crate::bridge::{CadBridge, DxfValue};

fn count(extra: &[Value], n: usize, expected: &'static str) -> Result<(), LispError> {
    if extra.len() == n {
        Ok(())
    } else {
        Err(LispError::WrongArgCount {
            expected,
            actual: extra.len(),
        })
    }
}

fn item_of(val: &Value, kind: TableItemKind, what: &str) -> Result<String, LispError> {
    match val {
        Value::VlaObject(h) => lookup_table_item(*h)
            .filter(|item| item.kind == kind)
            .map(|item| item.name)
            .ok_or_else(|| LispError::Cad(format!("{val} is not {what}"))),
        other => Err(LispError::TypeError {
            expected: "VLA-object",
            actual: other.to_string(),
        }),
    }
}

/// `(vla-Add layouts name)`: a new empty paper-space layout, the last tab.
pub(crate) fn add(br: &mut dyn CadBridge, extra: &[Value]) -> Result<Value, LispError> {
    count(extra, 1, "1 (name)")?;
    let name = match &extra[0] {
        Value::Str(s) => s.trim().to_string(),
        other => {
            return Err(LispError::TypeError {
                expected: "string",
                actual: other.to_string(),
            })
        }
    };
    if crate::activex::all_layout_names(br)
        .iter()
        .any(|n| n.eq_ignore_ascii_case(&name))
    {
        return Err(LispError::Cad(format!("Layout '{name}' already exists")));
    }
    br.add_layout(&name).map_err(LispError::Cad)?;
    Ok(Value::VlaObject(intern_table_item(
        TableItemKind::Layout,
        &name,
    )))
}

/// `(vla-get-Block layout)`: the block holding the layout's entities.
pub(crate) fn block(br: &dyn CadBridge, layout: &str) -> Result<Value, LispError> {
    let name = br
        .layout_block_name(layout)
        .ok_or_else(|| LispError::Cad(format!("Layout '{layout}' not found")))?;
    Ok(Value::VlaObject(intern_table_item(
        TableItemKind::Block,
        &name,
    )))
}

/// `(vla-CopyFrom layout other)`: the page setup of `other`.
pub(crate) fn copy_from(
    br: &mut dyn CadBridge,
    layout: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    count(extra, 1, "1 (layout)")?;
    let from = item_of(&extra[0], TableItemKind::Layout, "a layout")?;
    if layout.eq_ignore_ascii_case("Model") || from.eq_ignore_ascii_case("Model") {
        return Err(LispError::Cad(
            "CopyFrom copies between paper-space layouts".into(),
        ));
    }
    br.copy_page_setup(&from, layout).map_err(LispError::Cad)?;
    Ok(Value::Nil)
}

/// `(vla-CopyObjects doc objects owner [id-pairs])`: copies of the objects in the layout
/// whose block is `owner`, in a safearray.
pub(crate) fn copy_objects(br: &mut dyn CadBridge, extra: &[Value]) -> Result<Value, LispError> {
    if !(2..=3).contains(&extra.len()) {
        return Err(LispError::WrongArgCount {
            expected: "2 or 3 (objects owner [id-pairs])",
            actual: extra.len(),
        });
    }
    let objects_arg = match &extra[0] {
        Value::Variant(v) => &v.value,
        other => other,
    };
    let objects = match objects_arg {
        Value::SafeArray(a) => a.items.borrow().clone(),
        Value::VlaObject(_) => vec![objects_arg.clone()],
        other => other.to_vec().ok_or_else(|| LispError::TypeError {
            expected: "array of objects",
            actual: other.to_string(),
        })?,
    };
    let owner = match &extra[1] {
        Value::VlaObject(crate::activex::VLA_MODELSPACE) => br
            .layout_block_name("Model")
            .ok_or_else(|| LispError::Cad("model space not found".into()))?,
        Value::VlaObject(crate::activex::VLA_PAPERSPACE) => {
            let active_tab = match br.get_var("CTAB") {
                Ok(DxfValue::Str(s)) if !s.trim().is_empty() && !s.eq_ignore_ascii_case("Model") => Some(s),
                _ => None,
            };
            active_tab
                .and_then(|tab| br.layout_block_name(&tab))
                .or_else(|| {
                    crate::activex::all_layout_names(br)
                        .into_iter()
                        .find(|l| !l.eq_ignore_ascii_case("Model"))
                        .and_then(|l| br.layout_block_name(&l))
                })
                .ok_or_else(|| LispError::Cad("paper space not found".into()))?
        }
        other => item_of(other, TableItemKind::Block, "a block")?,
    };
    let is_layout_block = crate::activex::all_layout_names(br).iter().any(|l| {
        br.layout_block_name(l)
            .is_some_and(|b| b.eq_ignore_ascii_case(&owner))
    });
    if !is_layout_block && br.tbl_search("BLOCK", &owner).is_none() {
        return Err(LispError::Cad(format!("Block '{owner}' not found")));
    }
    let mut copies = Vec::with_capacity(objects.len());
    for object in &objects {
        let Value::VlaObject(h) = object else {
            return Err(LispError::TypeError {
                expected: "VLA-object",
                actual: object.to_string(),
            });
        };
        let copy = if is_layout_block {
            br.copy_entity_to_layout_block(*h, &owner)
        } else {
            br.copy_entity_to_block(*h, &owner)
        }
        .map_err(LispError::Cad)?;
        copies.push(Value::VlaObject(copy));
    }
    Ok(lisp_core::SafeArray::from_items(9, copies))
}

/// The IAcadLayout plot properties, read from and written to the layout's
/// PLOTSETTINGS groups.
pub(crate) fn is_plot_property(prop: &str) -> bool {
    matches!(
        prop,
        "PLOTROTATION"
            | "PLOTTYPE"
            | "CENTERPLOT"
            | "CONFIGNAME"
            | "CANONICALMEDIANAME"
            | "PLOTORIGIN"
            | "STYLESHEET"
            | "PAPERUNITS"
    )
}

pub(crate) fn is_plot_method(method: &str) -> bool {
    matches!(method, "GETPAPERSIZE" | "GETPAPERMARGINS" | "GETCANONICALMEDIANAMES")
}

/// The PLOTSETTINGS groups of a LAYOUT object: those before its `AcDbLayout` part.
pub fn plot_settings_part(groups: &[(i16, DxfValue)]) -> &[(i16, DxfValue)] {
    let end = groups
        .iter()
        .position(|(code, value)| *code == 100 && matches!(value, DxfValue::Str(s) if s == "AcDbLayout"))
        .unwrap_or(groups.len());
    &groups[..end]
}

fn plot_settings(br: &dyn CadBridge, layout: &str) -> Result<Vec<(i16, DxfValue)>, LispError> {
    let groups = br
        .layout_object(layout)
        .ok_or_else(|| LispError::Cad(format!("Layout '{layout}' not found")))?;
    Ok(plot_settings_part(&groups).to_vec())
}

fn number(groups: &[(i16, DxfValue)], code: i16) -> f64 {
    groups
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, value)| match value {
            DxfValue::Int(n) => *n as f64,
            DxfValue::Real(r) => *r,
            _ => 0.0,
        })
        .unwrap_or(0.0)
}

fn doubles(values: &[f64]) -> Value {
    // 5: vlax-vbDouble.
    lisp_core::SafeArray::from_items(5, values.iter().map(|v| Value::Real(*v)).collect())
}

pub(crate) fn plot_property(br: &dyn CadBridge, layout: &str, prop: &str) -> Result<Value, LispError> {
    let groups = plot_settings(br, layout)?;
    let text = |code| Value::Str(crate::activex::dxf_str(&groups, code).unwrap_or("").to_string());
    Ok(match prop {
        "PLOTROTATION" => Value::Int(number(&groups, 73) as i64),
        "PLOTTYPE" => Value::Int(number(&groups, 74) as i64),
        "PAPERUNITS" => Value::Int(number(&groups, 72) as i64),
        "CENTERPLOT" => crate::activex_items::vlax_bool(number(&groups, 70) as i64 & 4 != 0),
        "CONFIGNAME" => text(2),
        "CANONICALMEDIANAME" => text(4),
        "STYLESHEET" => text(7),
        _ => doubles(&[number(&groups, 46), number(&groups, 47)]),
    })
}

fn whole_in(val: &Value, range: std::ops::RangeInclusive<i64>, what: &str) -> Result<i64, LispError> {
    match val {
        Value::Int(n) if range.contains(n) => Ok(*n),
        other => Err(LispError::Cad(format!(
            "{what} is from {} to {}, not {other}",
            range.start(),
            range.end()
        ))),
    }
}

pub(crate) fn put_plot_property(
    br: &mut dyn CadBridge,
    layout: &str,
    prop: &str,
    val: &Value,
) -> Result<(), LispError> {
    let groups = match prop {
        "PLOTROTATION" => vec![(73, DxfValue::Int(whole_in(val, 0..=3, "PlotRotation")?))],
        "PLOTTYPE" => vec![(74, DxfValue::Int(whole_in(val, 0..=5, "PlotType")?))],
        "PAPERUNITS" => vec![(72, DxfValue::Int(whole_in(val, 0..=2, "PaperUnits")?))],
        "CENTERPLOT" => {
            let flags = number(&plot_settings(br, layout)?, 70) as i64;
            let flags = if crate::activex::val_to_bool(val) { flags | 4 } else { flags & !4 };
            vec![(70, DxfValue::Int(flags))]
        }
        "CONFIGNAME" => vec![(2, DxfValue::Str(string(val)?))],
        "CANONICALMEDIANAME" => vec![(4, DxfValue::Str(string(val)?))],
        "STYLESHEET" => vec![(7, DxfValue::Str(string(val)?))],
        _ => {
            let [x, y, _] = crate::activex::val_to_point(val)?;
            vec![(46, DxfValue::Real(x)), (47, DxfValue::Real(y))]
        }
    };
    br.set_layout_plot(layout, &groups).map_err(LispError::Cad)
}

/// `(vla-GetPaperSize layout 'width 'height)` and
/// `(vla-GetPaperMargins layout 'lowerleft 'upperright)`, in millimetres;
/// `(vla-GetCanonicalMediaNames layout)`, the paper sizes of the layout's
/// plot device as an array of strings.
pub(crate) fn plot_method(
    br: &dyn CadBridge,
    layout: &str,
    method: &str,
    extra: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Result<Value, LispError> {
    if method == "GETCANONICALMEDIANAMES" {
        count(extra, 0, "0")?;
        let groups = plot_settings(br, layout)?;
        let device = crate::activex::dxf_str(&groups, 2).unwrap_or("");
        let names = br.plot_media_names(device).map_err(LispError::Cad)?;
        // 8: vlax-vbString.
        return Ok(lisp_core::SafeArray::from_items(8, names.into_iter().map(Value::Str).collect()));
    }
    count(extra, 2, "2 (output variables)")?;
    let groups = plot_settings(br, layout)?;
    let (first, second) = if method == "GETPAPERSIZE" {
        (Value::Real(number(&groups, 44)), Value::Real(number(&groups, 45)))
    } else {
        (
            doubles(&[number(&groups, 40), number(&groups, 41)]),
            doubles(&[number(&groups, 42), number(&groups, 43)]),
        )
    };
    for (out, value) in extra.iter().zip([first, second]) {
        let symbol = match out {
            Value::Sym(s) => s.clone(),
            Value::Str(s) => Symbol::new(s),
            other => {
                return Err(LispError::TypeError {
                    expected: "output variable symbol",
                    actual: other.to_string(),
                })
            }
        };
        Env::setq(env_rc, symbol, value);
    }
    Ok(Value::Nil)
}
