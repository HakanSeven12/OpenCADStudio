//! ActiveX `IAcadAcCmColor` true-color objects created via
//! `vla-GetInterfaceObject` (e.g. `"AutoCAD.AcCmColor.24"`) or `vla-get-TrueColor`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use lisp_core::{LispError, Value};

use crate::activex;
use crate::bridge::CadBridge;

const COLOR_PREFIX: u64 = crate::handle_space::COLOR_OBJ;
pub(crate) const LABEL: &str = "IAcadAcCmColor";

pub const AC_COLOR_METHOD_BY_LAYER: i64 = 192;
pub const AC_COLOR_METHOD_BY_BLOCK: i64 = 193;
pub const AC_COLOR_METHOD_BY_RGB: i64 = 194;
pub const AC_COLOR_METHOD_BY_ACI: i64 = 195;
pub const AC_COLOR_METHOD_FOREGROUND: i64 = 197;

#[derive(Clone, Debug)]
pub(crate) struct ColorState {
    pub color_method: i64,
    pub color_index: i64,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub color_name: String,
    pub book_name: String,
}

impl Default for ColorState {
    fn default() -> Self {
        Self {
            color_method: AC_COLOR_METHOD_BY_LAYER,
            color_index: 256,
            red: 0,
            green: 0,
            blue: 0,
            color_name: String::new(),
            book_name: String::new(),
        }
    }
}

#[derive(Default)]
struct ColorRegistry {
    next_seq: u64,
    by_id: HashMap<u64, ColorState>,
}

fn registry() -> &'static Mutex<HashMap<u64, ColorRegistry>> {
    static COLORS: OnceLock<Mutex<HashMap<u64, ColorRegistry>>> = OnceLock::new();
    COLORS.get_or_init(Default::default)
}

pub(crate) fn drop_scope(scope: u64) {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&scope);
}

pub(crate) fn is_color(handle: u64) -> bool {
    crate::handle_space::is_kind(handle, COLOR_PREFIX)
}

pub(crate) fn exists(handle: u64) -> bool {
    let scope = activex::current_scope();
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&scope)
        .is_some_and(|reg| reg.by_id.contains_key(&handle))
}

pub(crate) fn remove(handle: u64) {
    let scope = activex::current_scope();
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(reg) = map.get_mut(&scope) {
        reg.by_id.remove(&handle);
    }
}

fn allocate(state: ColorState) -> u64 {
    let scope = activex::current_scope();
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    let reg = map.entry(scope).or_default();
    reg.next_seq += 1;
    let id = COLOR_PREFIX | reg.next_seq;
    reg.by_id.insert(id, state);
    id
}

/// Create an interface object for `IAcadApplication.GetInterfaceObject`.
pub(crate) fn create_from_progid(progid: &str) -> Result<u64, LispError> {
    let lower = progid.trim().to_ascii_lowercase();
    if lower == "accmcolor"
        || lower == "autocad.accmcolor"
        || lower.starts_with("autocad.accmcolor.")
    {
        return Ok(allocate(ColorState::default()));
    }
    Err(LispError::Cad(format!(
        "Interface object '{}' is not supported",
        progid
    )))
}

/// Create a `COLOR_OBJ` initialized from DXF group 62 (ACI), 420 (true color), and 430 (color book).
pub(crate) fn from_dxf(
    br: &dyn CadBridge,
    aci: Option<i64>,
    true_color: Option<i64>,
    color_book: Option<&str>,
) -> u64 {
    let mut state = ColorState::default();
    if let Some(packed) = true_color {
        let r = ((packed >> 16) & 0xFF) as u8;
        let g = ((packed >> 8) & 0xFF) as u8;
        let b = (packed & 0xFF) as u8;
        state.color_method = AC_COLOR_METHOD_BY_RGB;
        state.red = r;
        state.green = g;
        state.blue = b;
        state.color_index = nearest_aci(br, [r, g, b]) as i64;
    } else if let Some(idx) = aci {
        apply_color_index(br, &mut state, idx.abs());
    }
    if let Some(cb) = color_book.filter(|s| !s.is_empty()) {
        if let Some((book, name)) = cb.split_once('$') {
            state.book_name = book.to_string();
            state.color_name = name.to_string();
        } else {
            state.color_name = cb.to_string();
        }
    }
    allocate(state)
}

pub(crate) fn snapshot(handle: u64) -> Option<ColorState> {
    let scope = activex::current_scope();
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&scope)
        .and_then(|reg| reg.by_id.get(&handle).cloned())
}

fn fallback_aci_rgb(index: u8) -> [u8; 3] {
    match index {
        1 => [255, 0, 0],
        2 => [255, 255, 0],
        3 => [0, 255, 0],
        4 => [0, 255, 255],
        5 => [0, 0, 255],
        6 => [255, 0, 255],
        7 => [255, 255, 255],
        8 => [128, 128, 128],
        9 => [192, 192, 192],
        _ => [255, 255, 255],
    }
}

fn aci_rgb(br: &dyn CadBridge, index: u8) -> [u8; 3] {
    br.aci_rgb(index).unwrap_or_else(|| fallback_aci_rgb(index))
}

fn nearest_aci(br: &dyn CadBridge, rgb: [u8; 3]) -> u8 {
    if let Some(idx) = br.nearest_aci(rgb) {
        return idx;
    }
    let mut best_idx = 7u8;
    let mut best_dist = u32::MAX;
    for idx in 1..=9u8 {
        let [r, g, b] = fallback_aci_rgb(idx);
        let dr = i32::from(rgb[0]) - i32::from(r);
        let dg = i32::from(rgb[1]) - i32::from(g);
        let db = i32::from(rgb[2]) - i32::from(b);
        let dist = (dr * dr + dg * dg + db * db) as u32;
        if dist < best_dist {
            best_dist = dist;
            best_idx = idx;
        }
    }
    best_idx
}

fn apply_color_index(br: &dyn CadBridge, state: &mut ColorState, idx: i64) {
    match idx {
        0 => {
            state.color_method = AC_COLOR_METHOD_BY_BLOCK;
            state.color_index = 0;
            state.red = 0;
            state.green = 0;
            state.blue = 0;
        }
        256 => {
            state.color_method = AC_COLOR_METHOD_BY_LAYER;
            state.color_index = 256;
            state.red = 0;
            state.green = 0;
            state.blue = 0;
        }
        1..=255 => {
            state.color_method = AC_COLOR_METHOD_BY_ACI;
            state.color_index = idx;
            let [r, g, b] = aci_rgb(br, idx as u8);
            state.red = r;
            state.green = g;
            state.blue = b;
        }
        _ => {}
    }
}

fn pack_entity_color(state: &ColorState) -> i64 {
    let method = (state.color_method as u32) & 0xFF;
    let low = match state.color_method {
        AC_COLOR_METHOD_BY_RGB => {
            (u32::from(state.red) << 16) | (u32::from(state.green) << 8) | u32::from(state.blue)
        }
        AC_COLOR_METHOD_BY_ACI => (state.color_index as u32) & 0xFF,
        _ => 0,
    };
    let raw = (method << 24) | low;
    (raw as i32) as i64
}

fn parse_byte(v: &Value, name: &'static str) -> Result<u8, LispError> {
    let n = match v {
        Value::Int(i) => *i,
        Value::Real(r)
            if r.is_finite()
                && r.fract() == 0.0
                && *r >= (i64::MIN as f64)
                && *r <= (i64::MAX as f64) =>
        {
            *r as i64
        }
        other => {
            return Err(LispError::TypeError {
                expected: name,
                actual: other.to_string(),
            })
        }
    };
    u8::try_from(n).map_err(|_| {
        LispError::Cad(format!(
            "RGB component {} out of range 0..=255: {}",
            name, n
        ))
    })
}

fn parse_i64(v: &Value, name: &'static str) -> Result<i64, LispError> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Real(r)
            if r.is_finite()
                && r.fract() == 0.0
                && *r >= (i64::MIN as f64)
                && *r <= (i64::MAX as f64) =>
        {
            Ok(*r as i64)
        }
        other => Err(LispError::TypeError {
            expected: name,
            actual: other.to_string(),
        }),
    }
}

pub(crate) fn has_property(prop_upper: &str, check_writable: bool) -> bool {
    if check_writable {
        matches!(prop_upper, "COLORINDEX" | "COLORMETHOD" | "ENTITYCOLOR")
    } else {
        matches!(
            prop_upper,
            "OBJECTNAME"
                | "RED"
                | "GREEN"
                | "BLUE"
                | "COLORINDEX"
                | "COLORMETHOD"
                | "ENTITYCOLOR"
                | "COLORNAME"
                | "BOOKNAME"
        )
    }
}

pub(crate) fn has_method(method_upper: &str) -> bool {
    matches!(
        method_upper,
        "SETRGB" | "SETNAMES" | "SETCOLORBOOKCOLOR" | "DELETE"
    )
}

pub(crate) fn get_property(handle: u64, prop_upper: &str) -> Result<Value, LispError> {
    let state = snapshot(handle)
        .ok_or_else(|| LispError::Cad("Color object no longer exists".into()))?;
    match prop_upper {
        "OBJECTNAME" => Ok(Value::Str(LABEL.into())),
        "RED" => Ok(Value::Int(i64::from(state.red))),
        "GREEN" => Ok(Value::Int(i64::from(state.green))),
        "BLUE" => Ok(Value::Int(i64::from(state.blue))),
        "COLORINDEX" => Ok(Value::Int(state.color_index)),
        "COLORMETHOD" => Ok(Value::Int(state.color_method)),
        "ENTITYCOLOR" => Ok(Value::Int(pack_entity_color(&state))),
        "COLORNAME" => Ok(Value::Str(state.color_name)),
        "BOOKNAME" => Ok(Value::Str(state.book_name)),
        _ => Err(LispError::Cad(format!(
            "ActiveX property '{}' is not supported on {}",
            prop_upper, LABEL
        ))),
    }
}

pub(crate) fn put_property(
    br: &dyn CadBridge,
    handle: u64,
    prop_upper: &str,
    val: &Value,
) -> Result<Value, LispError> {
    let scope = activex::current_scope();
    let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
    let state = map
        .get_mut(&scope)
        .and_then(|reg| reg.by_id.get_mut(&handle))
        .ok_or_else(|| LispError::Cad("Color object no longer exists".into()))?;
    match prop_upper {
        "COLORINDEX" => {
            let idx = parse_i64(val, "color index")?;
            if !(0..=256).contains(&idx) {
                return Err(LispError::Cad(format!(
                    "ColorIndex out of range 0..=256: {}",
                    idx
                )));
            }
            apply_color_index(br, state, idx);
            state.color_name.clear();
            state.book_name.clear();
            Ok(Value::Nil)
        }
        "COLORMETHOD" => {
            let method = parse_i64(val, "color method")?;
            match method {
                AC_COLOR_METHOD_BY_LAYER => apply_color_index(br, state, 256),
                AC_COLOR_METHOD_BY_BLOCK => apply_color_index(br, state, 0),
                AC_COLOR_METHOD_BY_RGB | AC_COLOR_METHOD_BY_ACI => {
                    state.color_method = method;
                }
                AC_COLOR_METHOD_FOREGROUND => {
                    state.color_method = AC_COLOR_METHOD_FOREGROUND;
                    state.color_index = 7;
                    state.red = 255;
                    state.green = 255;
                    state.blue = 255;
                }
                _ => {
                    return Err(LispError::Cad(format!(
                        "Invalid ColorMethod: {}",
                        method
                    )));
                }
            }
            Ok(Value::Nil)
        }
        "ENTITYCOLOR" => {
            let raw = parse_i64(val, "entity color")? as u32;
            let method = i64::from((raw >> 24) & 0xFF);
            match method {
                AC_COLOR_METHOD_BY_RGB => {
                    let r = ((raw >> 16) & 0xFF) as u8;
                    let g = ((raw >> 8) & 0xFF) as u8;
                    let b = (raw & 0xFF) as u8;
                    state.color_method = AC_COLOR_METHOD_BY_RGB;
                    state.red = r;
                    state.green = g;
                    state.blue = b;
                    state.color_index = i64::from(nearest_aci(br, [r, g, b]));
                    state.color_name.clear();
                    state.book_name.clear();
                }
                AC_COLOR_METHOD_BY_ACI => {
                    let idx = i64::from(raw & 0xFF);
                    apply_color_index(br, state, idx);
                    state.color_name.clear();
                    state.book_name.clear();
                }
                AC_COLOR_METHOD_BY_LAYER => {
                    apply_color_index(br, state, 256);
                    state.color_name.clear();
                    state.book_name.clear();
                }
                AC_COLOR_METHOD_BY_BLOCK => {
                    apply_color_index(br, state, 0);
                    state.color_name.clear();
                    state.book_name.clear();
                }
                AC_COLOR_METHOD_FOREGROUND => {
                    state.color_method = AC_COLOR_METHOD_FOREGROUND;
                    state.color_index = 7;
                    state.red = 255;
                    state.green = 255;
                    state.blue = 255;
                    state.color_name.clear();
                    state.book_name.clear();
                }
                _ => {
                    return Err(LispError::Cad(format!(
                        "Invalid EntityColor method byte: {}",
                        method
                    )));
                }
            }
            Ok(Value::Nil)
        }
        _ => Err(LispError::Cad(format!(
            "ActiveX property '{}' is not writable on {}",
            prop_upper, LABEL
        ))),
    }
}

pub(crate) fn invoke(
    br: &dyn CadBridge,
    handle: u64,
    method_upper: &str,
    extra: &[Value],
) -> Result<Value, LispError> {
    match method_upper {
        "SETRGB" => {
            if extra.len() != 3 {
                return Err(LispError::WrongArgCount {
                    expected: "3 (r g b)",
                    actual: extra.len(),
                });
            }
            let r = parse_byte(&extra[0], "red")?;
            let g = parse_byte(&extra[1], "green")?;
            let b = parse_byte(&extra[2], "blue")?;
            let aci = nearest_aci(br, [r, g, b]);
            let scope = activex::current_scope();
            let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
            let state = map
                .get_mut(&scope)
                .and_then(|reg| reg.by_id.get_mut(&handle))
                .ok_or_else(|| LispError::Cad("Color object no longer exists".into()))?;
            state.color_method = AC_COLOR_METHOD_BY_RGB;
            state.red = r;
            state.green = g;
            state.blue = b;
            state.color_index = i64::from(aci);
            state.color_name.clear();
            state.book_name.clear();
            Ok(Value::Nil)
        }
        "SETNAMES" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (colorName bookName)",
                    actual: extra.len(),
                });
            }
            let color_name = match &extra[0] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            let book_name = match &extra[1] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            let scope = activex::current_scope();
            let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
            let state = map
                .get_mut(&scope)
                .and_then(|reg| reg.by_id.get_mut(&handle))
                .ok_or_else(|| LispError::Cad("Color object no longer exists".into()))?;
            state.color_name = color_name;
            state.book_name = book_name;
            Ok(Value::Nil)
        }
        "SETCOLORBOOKCOLOR" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (bookName colorName)",
                    actual: extra.len(),
                });
            }
            let book_name = match &extra[0] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            let color_name = match &extra[1] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            let scope = activex::current_scope();
            let mut map = registry().lock().unwrap_or_else(|e| e.into_inner());
            let state = map
                .get_mut(&scope)
                .and_then(|reg| reg.by_id.get_mut(&handle))
                .ok_or_else(|| LispError::Cad("Color object no longer exists".into()))?;
            state.book_name = book_name;
            state.color_name = color_name;
            Ok(Value::Nil)
        }
        "DELETE" => {
            activex::mark_vla_released(handle);
            Ok(Value::Nil)
        }
        _ => Err(LispError::Cad(format!(
            "ActiveX method '{}' is not supported on {}",
            method_upper, LABEL
        ))),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use lisp_core::eval_str;

    use crate::{create_cad_env, MockCadBridge};

    fn eval(code: &str) -> Result<lisp_core::Value, lisp_core::LispError> {
        let br = Arc::new(Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(br);
        eval_str(code, &mut env)
    }

    #[test]
    fn getinterfaceobject_accmcolor_rgb_and_aci() {
        let val = eval(
            r#"
            (progn
              (setq app (vlax-get-acad-object))
              (setq o (vla-getinterfaceobject app "autocad.accmcolor.24"))
              (vla-setrgb o 255 0 0)
              (setq res (list
                (vla-get-objectname o)
                (vla-get-red o)
                (vla-get-green o)
                (vla-get-blue o)
                (vla-get-colorindex o)
                (vla-get-colormethod o)))
              (vlax-release-object o)
              res)
            "#,
        )
        .expect("eval");
        assert_eq!(
            val.to_string(),
            "(\"IAcadAcCmColor\" 255 0 0 1 194)"
        );
    }

    #[test]
    fn accmcolor_put_colorindex_and_entity_truecolor_roundtrip() {
        let val = eval(
            r#"
            (progn
              (setq app (vlax-get-acad-object))
              (setq o (vla-getinterfaceobject app "AutoCAD.AcCmColor.24"))
              (vla-setrgb o 0 128 255)
              (setq line (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0))))
              (setq obj (vlax-ename->vla-object line))
              (vla-put-truecolor obj o)
              (setq tc (vla-get-truecolor obj))
              (setq res (list (vla-get-red tc) (vla-get-green tc) (vla-get-blue tc) (vla-get-colormethod tc)))
              (vlax-release-object o)
              (vlax-release-object tc)
              res)
            "#,
        )
        .expect("eval");
        assert_eq!(val.to_string(), "(0 128 255 194)");
    }

    #[test]
    fn accmcolor_out_of_range_rgb_errors() {
        let res = eval(
            r#"
            (progn
              (setq o (vla-getinterfaceobject (vlax-get-acad-object) "autocad.accmcolor.24"))
              (vla-setrgb o 300 0 0))
            "#,
        );
        assert!(res.is_err());
    }

    #[test]
    fn accmcolor_release_frees_object_and_rejects_reuse() {
        let val = eval(
            r#"
            (progn
              (setq app (vlax-get-acad-object))
              (setq o (vl-catch-all-apply 'vla-getinterfaceobject (list app "autocad.accmcolor.24")))
              (apply 'vla-setrgb (list o 0 255 0))
              (setq before (vlax-object-released-p o))
              (vlax-release-object o)
              (setq after (vlax-object-released-p o))
              (setq reused (vl-catch-all-error-p (vl-catch-all-apply 'vla-get-colorindex (list o))))
              (list before after reused))
            "#,
        )
        .expect("eval");
        assert_eq!(val.to_string(), "(nil T T)");
    }

    #[test]
    fn accmcolor_entitycolor_and_progid_validation() {
        let val = eval(
            r#"
            (progn
              (setq app (vlax-get-acad-object))
              (setq o (vla-getinterfaceobject app "AutoCAD.AcCmColor"))
              (vla-setrgb o 18 52 86)
              (setq ec (vla-get-entitycolor o))
              (setq o2 (vla-getinterfaceobject app "AcCmColor"))
              (vla-put-entitycolor o2 ec)
              (setq bad (vl-catch-all-error-p (vl-catch-all-apply 'vla-getinterfaceobject (list app "Fake.AcCmColor.1"))))
              (setq res (list (vla-get-red o2) (vla-get-green o2) (vla-get-blue o2) bad))
              (vlax-release-object o)
              (vlax-release-object o2)
              res)
            "#,
        )
        .expect("eval");
        assert_eq!(val.to_string(), "(18 52 86 T)");
    }
}
