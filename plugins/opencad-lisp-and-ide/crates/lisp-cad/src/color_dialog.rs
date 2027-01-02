//! `acad_colordlg` and `acad_truecolordlg`: the colour dialogs, built from the
//! host's dialog controls (a colour number, a true-colour switch and an RGB picker).
//! Also the COM object functions, which find no objects here.

use std::sync::{Arc, Mutex};

use lisp_core::{Env, LispError, Value};

use crate::bridge::CadBridge;
use crate::ui_types::{DialogControl, DialogDef, DialogResponse, DialogRow, DialogValue};

const INDEX: &str = "index";
const TRUE_COLOR: &str = "truecolor";
const RGB: &str = "rgb";

pub fn register(env: &mut Env, bridge: Arc<Mutex<dyn CadBridge>>) {
    let b = bridge.clone();
    // (acad_colordlg colornum [flag]): a colour number, or nil on Cancel. With flag
    // nil ByBlock (0) and ByLayer (256) cannot be chosen.
    env.def_subr("ACAD_COLORDLG", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (colornum [flag])",
                actual: args.len(),
            });
        }
        let start = int(&args[0], "colour number")?;
        let by_layer = args.get(1).map_or(true, |v| !v.is_nil());
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let rows = vec![index_row(start, by_layer)];
        Ok(match show(&mut *br, "Select Color", rows)? {
            Some(values) => Value::Int(chosen_index(&values, start, by_layer)),
            None => Value::Nil,
        })
    });

    let b = bridge.clone();
    // (acad_truecolordlg color [allowbylayer [currentlayercolor]]): `color` is a
    // (62 . n) or (420 . rgb) pair. Gives ((62 . n)) or ((62 . n) (420 . rgb)), nil on Cancel.
    env.def_subr("ACAD_TRUECOLORDLG", move |args, _| {
        if args.is_empty() || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 3 (color [allowbylayer [currentlayercolor]])",
                actual: args.len(),
            });
        }
        let (index, rgb) = start_color(&args[0])?;
        let by_layer = args.get(1).map_or(true, |v| !v.is_nil());
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let index = index
            .or_else(|| rgb.and_then(|c| br.nearest_aci(c)).map(i64::from))
            .unwrap_or(7);
        let shown_rgb = rgb
            .or_else(|| u8::try_from(index).ok().and_then(|i| br.aci_rgb(i)))
            .unwrap_or([255; 3]);
        let rows = vec![
            index_row(index, by_layer),
            DialogRow::new(vec![DialogControl::Checkbox {
                id: TRUE_COLOR.into(),
                label: "True color".into(),
                default: rgb.is_some(),
            }]),
            DialogRow::new(vec![DialogControl::Color {
                id: RGB.into(),
                label: "RGB".into(),
                default: shown_rgb,
            }]),
        ];
        let Some(values) = show(&mut *br, "Select Color", rows)? else {
            return Ok(Value::Nil);
        };
        let pair = |code: i64, v: i64| Value::cons(Value::Int(code), Value::Int(v));
        let true_color = matches!(values.get(TRUE_COLOR), Some(DialogValue::Bool(true)));
        if true_color {
            let [r, g, b] = match values.get(RGB) {
                Some(DialogValue::Color(c)) => *c,
                _ => shown_rgb,
            };
            let near = br
                .nearest_aci([r, g, b])
                .map_or_else(|| chosen_index(&values, index, by_layer), i64::from);
            let packed = (i64::from(r) << 16) | (i64::from(g) << 8) | i64::from(b);
            Ok(Value::from_slice(&[pair(62, near), pair(420, packed)]))
        } else {
            Ok(Value::from_slice(&[pair(
                62,
                chosen_index(&values, index, by_layer),
            )]))
        }
    });

    // No COM here: an object that is not one of our own is nil, as when a ProgID
    // is not registered.
    for name in [
        "VLAX-CREATE-OBJECT",
        "VLAX-GET-OBJECT",
        "VLAX-GET-OR-CREATE-OBJECT",
    ] {
        let b = bridge.clone();
        env.def_subr(name, move |args, _| {
            let _scope = crate::activex::ScopeGuard::for_bridge(&b);
            if args.len() != 1 {
                return Err(LispError::WrongArgCount {
                    expected: "1 (prog-id)",
                    actual: args.len(),
                });
            }
            match &args[0] {
                // vlax-get-object finds a running one, and none of ours runs.
                Value::Str(_) if name == "VLAX-GET-OBJECT" => Ok(Value::Nil),
                Value::Str(progid) => Ok(crate::activex_http::create_from_progid(progid)
                    .or_else(|| crate::activex_color::create_from_progid(progid).ok())
                    .map_or(Value::Nil, Value::VlaObject)),
                other => Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                }),
            }
        });
    }
}

fn int(v: &Value, what: &'static str) -> Result<i64, LispError> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Real(r) if r.fract() == 0.0 => Ok(*r as i64),
        other => Err(LispError::TypeError {
            expected: what,
            actual: other.to_string(),
        }),
    }
}

/// The colour a `color` argument names: a colour number, an RGB value or both.
fn start_color(v: &Value) -> Result<(Option<i64>, Option<[u8; 3]>), LispError> {
    if v.is_nil() {
        return Ok((None, None));
    }
    if let Value::Int(i) = v {
        return Ok((Some(*i), None));
    }
    let bad = || LispError::TypeError {
        expected: "(62 . n) or (420 . rgb) pair",
        actual: v.to_string(),
    };
    if !matches!(v, Value::Cons(_)) {
        return Err(bad());
    }
    match int(&v.car(), "DXF code")? {
        62 => Ok((Some(int(&v.cdr(), "colour value")?), None)),
        420 => {
            let value = int(&v.cdr(), "colour value")?;
            Ok((
                None,
                Some([(value >> 16) as u8, (value >> 8) as u8, value as u8]),
            ))
        }
        // A colour book name: no books here, start from white.
        430 => match v.cdr() {
            Value::Str(_) => Ok((None, None)),
            other => Err(LispError::TypeError {
                expected: "string",
                actual: other.to_string(),
            }),
        },
        _ => Err(bad()),
    }
}

fn index_row(index: i64, by_layer: bool) -> DialogRow {
    let (min, max, label) = if by_layer {
        (0.0, 256.0, "Color number (0 ByBlock, 256 ByLayer)")
    } else {
        (1.0, 255.0, "Color number (1-255)")
    };
    DialogRow::new(vec![DialogControl::Number {
        id: INDEX.into(),
        label: label.into(),
        default: (index as f64).clamp(min, max),
        min: Some(min),
        max: Some(max),
        step: Some(1.0),
    }])
}

fn chosen_index(
    values: &std::collections::HashMap<String, DialogValue>,
    start: i64,
    by_layer: bool,
) -> i64 {
    let (min, max) = if by_layer { (0, 256) } else { (1, 255) };
    match values.get(INDEX) {
        Some(DialogValue::Number(n)) => (n.round() as i64).clamp(min, max),
        _ => start.clamp(min, max),
    }
}

fn show(
    br: &mut dyn CadBridge,
    title: &str,
    rows: Vec<DialogRow>,
) -> Result<Option<std::collections::HashMap<String, DialogValue>>, LispError> {
    let mut def = DialogDef::new(title);
    def.rows = rows;
    let json =
        serde_json::to_string(&def).map_err(|e| LispError::Eval(format!("colour dialog: {e}")))?;
    let answer = br.show_dialog(&json).map_err(LispError::Cad)?;
    match serde_json::from_str(&answer)
        .map_err(|e| LispError::Eval(format!("colour dialog answer: {e}")))?
    {
        DialogResponse::Cancelled => Ok(None),
        DialogResponse::Submitted(values) => Ok(Some(values)),
    }
}
