//! ActiveX properties of layers, layouts, linetypes and block definitions that
//! the table search records do not carry, and the `Linetypes` collection.

use lisp_core::{LispError, Symbol, Value};

use crate::activex::{self, TableItemKind, TableItemRef, VLA_DOC, VLA_SYNTHETIC_PREFIX};
use crate::bridge::{BlockProps, CadBridge, LayerProps};

pub const VLA_LINETYPES: u64 = VLA_SYNTHETIC_PREFIX | 10;

/// An ActiveX boolean. `:vlax-false` is not nil, so scripts compare with the constants.
pub(crate) fn vlax_bool(on: bool) -> Value {
    Value::Sym(Symbol::new(if on { ":VLAX-TRUE" } else { ":VLAX-FALSE" }))
}

pub(crate) fn text(val: &Value) -> Result<String, LispError> {
    match val {
        Value::Str(s) => Ok(s.clone()),
        other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
    }
}

/// Is this a property served here? `write` asks for a writable one.
pub(crate) fn has_property(kind: &TableItemKind, prop: &str, write: bool) -> bool {
    match kind {
        TableItemKind::Layer => {
            matches!(prop, "PLOTTABLE" | "DESCRIPTION" | "LINEWEIGHT")
                || (write && matches!(prop, "NAME" | "LINETYPE"))
        }
        TableItemKind::Layout => {
            prop == "TABORDER"
                || (write && prop == "NAME")
                || (!write && prop == "MODELTYPE")
                || crate::activex_layouts::is_plot_property(prop)
        }
        TableItemKind::Linetype => {
            !write && matches!(prop, "NAME" | "DESCRIPTION" | "OBJECTNAME" | "DOCUMENT")
        }
        TableItemKind::Block => matches!(prop, "UNITS" | "COMMENTS" | "EXPLODABLE" | "BLOCKSCALING"),
        TableItemKind::Group | TableItemKind::TextStyle => false,
    }
}

pub(crate) fn get_property(
    br: &dyn CadBridge,
    item: &TableItemRef,
    prop: &str,
) -> Result<Value, LispError> {
    let gone = |what: &str| LispError::Cad(format!("{what} '{}' not found", item.name));
    match item.kind {
        TableItemKind::Layer => {
            let props = br.layer_props(&item.name).ok_or_else(|| gone("Layer"))?;
            Ok(match prop {
                "PLOTTABLE" => vlax_bool(props.plottable.unwrap_or(true)),
                "LINEWEIGHT" => Value::Int(props.lineweight.unwrap_or(-3).into()),
                _ => Value::Str(props.description.unwrap_or_default()),
            })
        }
        TableItemKind::Layout if crate::activex_layouts::is_plot_property(prop) => {
            crate::activex_layouts::plot_property(br, &item.name, prop)
        }
        TableItemKind::Layout if prop == "MODELTYPE" => {
            Ok(vlax_bool(item.name.eq_ignore_ascii_case("Model")))
        }
        TableItemKind::Block => {
            let props = br.block_props(&item.name).ok_or_else(|| gone("Block"))?;
            Ok(match prop {
                "UNITS" => Value::Int(props.units.unwrap_or(0).into()),
                "COMMENTS" => Value::Str(props.description.unwrap_or_default()),
                "EXPLODABLE" => vlax_bool(props.explodable.unwrap_or(true)),
                // acAny 0, acUniform 1.
                _ => Value::Int(props.scale_uniformly.unwrap_or(false).into()),
            })
        }
        TableItemKind::Layout => activex::all_layout_names(br)
            .iter()
            .position(|n| n.eq_ignore_ascii_case(&item.name))
            .map(|i| Value::Int(i as i64))
            .ok_or_else(|| gone("Layout")),
        _ => match prop {
            "NAME" => Ok(Value::Str(item.name.clone())),
            "OBJECTNAME" => Ok(Value::Str("IAcadLineType".into())),
            "DOCUMENT" => Ok(Value::VlaObject(VLA_DOC)),
            _ => {
                let rec = br.tbl_search("LTYPE", &item.name).ok_or_else(|| gone("Linetype"))?;
                Ok(Value::Str(activex::dxf_str(&rec, 3).unwrap_or("").to_string()))
            }
        },
    }
}

/// Set a property for which [`has_property`] answers true.
pub(crate) fn put_property(
    br: &mut dyn CadBridge,
    item: &TableItemRef,
    prop: &str,
    val: &Value,
) -> Result<Value, LispError> {
    match (&item.kind, prop) {
        (kind, "NAME") => {
            let to = text(val)?.trim().to_string();
            if to == item.name {
                return Ok(Value::Nil);
            }
            match kind {
                TableItemKind::Layer => br.rename_layer(&item.name, &to),
                _ => br.rename_layout(&item.name, &to),
            }
            .map_err(LispError::Cad)?;
            activex::rename_table_item(kind, &item.name, &to);
        }
        (TableItemKind::Block, _) => {
            let mut props = BlockProps::default();
            match prop {
                "UNITS" => {
                    let code = activex::val_to_f64(val)?;
                    if code.fract() != 0.0 || !(0.0..=24.0).contains(&code) {
                        return Err(LispError::Cad(format!("{code} is not an insertion units code")));
                    }
                    props.units = Some(code as i16);
                }
                "COMMENTS" => props.description = Some(text(val)?),
                "EXPLODABLE" => props.explodable = Some(activex::val_to_bool(val)),
                _ => {
                    props.scale_uniformly = Some(match val {
                        Value::Int(0) => false,
                        Value::Int(1) => true,
                        other => {
                            return Err(LispError::Cad(format!(
                                "BlockScaling is 0 (any) or 1 (uniform), not {other}"
                            )))
                        }
                    })
                }
            }
            br.set_block_props(&item.name, props).map_err(LispError::Cad)?;
        }
        (TableItemKind::Layout, prop) if crate::activex_layouts::is_plot_property(prop) => {
            crate::activex_layouts::put_plot_property(br, &item.name, prop, val)?;
        }
        (TableItemKind::Layout, _) => {
            let order = match val {
                Value::Int(n) => *n,
                other => {
                    return Err(LispError::TypeError { expected: "integer", actual: other.to_string() })
                }
            };
            let mut names = br.layout_names();
            let from = names
                .iter()
                .position(|n| n.eq_ignore_ascii_case(&item.name))
                .ok_or_else(|| LispError::Cad("the Model tab always comes first".into()))?;
            let to = usize::try_from(order)
                .ok()
                .filter(|n| (1..=names.len()).contains(n))
                .ok_or_else(|| {
                    LispError::Cad(format!("TabOrder {order} is not from 1 to {}", names.len()))
                })?;
            let name = names.remove(from);
            names.insert(to - 1, name);
            br.set_layout_order(&names).map_err(LispError::Cad)?;
        }
        _ => {
            let mut props = LayerProps::default();
            match prop {
                "PLOTTABLE" => props.plottable = Some(activex::val_to_bool(val)),
                "DESCRIPTION" => props.description = Some(text(val)?),
                "LINETYPE" => props.linetype = Some(text(val)?),
                _ => {
                    let weight = activex::val_to_f64(val)?;
                    // The host knows the standard widths; this only keeps the cast exact.
                    if weight.fract() != 0.0 || !(-3.0..=211.0).contains(&weight) {
                        return Err(LispError::Cad(format!("{weight} is not a lineweight")));
                    }
                    props.lineweight = Some(weight as i16);
                }
            }
            br.set_layer_props(&item.name, props).map_err(LispError::Cad)?;
        }
    }
    Ok(Value::Nil)
}

pub(crate) fn linetype_names(br: &mut dyn CadBridge) -> Vec<String> {
    activex::collect_table_names(br, "LTYPE")
}

/// `Item` of the `Linetypes` collection, by index or name.
pub(crate) fn linetype_item(br: &mut dyn CadBridge, extra: &[Value]) -> Result<Value, LispError> {
    let [key] = extra else {
        return Err(LispError::WrongArgCount { expected: "1 (index or name)", actual: extra.len() });
    };
    let names = linetype_names(br);
    let found = match key {
        Value::Int(i) => usize::try_from(*i).ok().and_then(|i| names.get(i)),
        Value::Str(s) => names.iter().find(|n| n.eq_ignore_ascii_case(s)),
        other => {
            return Err(LispError::TypeError {
                expected: "integer index or linetype name string",
                actual: other.to_string(),
            })
        }
    };
    let name = found.ok_or_else(|| LispError::Cad(format!("Linetype {key} not found")))?;
    Ok(Value::VlaObject(activex::intern_table_item(TableItemKind::Linetype, name)))
}
