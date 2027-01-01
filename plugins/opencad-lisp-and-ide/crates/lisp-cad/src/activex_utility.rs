//! `IAcadUtility` ActiveX methods: interactive prompts (`GetPoint`, `GetCorner`,
//! `GetDistance`, `GetAngle`, `GetInteger`, `GetReal`, `GetString`, `GetKeyword`,
//! `GetEntity`, `InitializeUserInput`, `Prompt`) and geometric helpers
//! (`PolarPoint`, `AngleFromXAxis`, `Distance`).

use std::cell::RefCell;
use std::f64::consts::TAU;
use std::rc::Rc;

use lisp_core::{Env, LispError, SafeArray, Symbol, Value};

use crate::activex::{mark_vla_alive, val_to_f64, val_to_point};
use crate::bridge::{CadBridge, GetInput};

pub(crate) fn has_method(method_upper: &str) -> bool {
    matches!(
        method_upper,
        "PROMPT"
            | "INITIALIZEUSERINPUT"
            | "GETPOINT"
            | "GETCORNER"
            | "GETDISTANCE"
            | "GETANGLE"
            | "GETINTEGER"
            | "GETREAL"
            | "GETSTRING"
            | "GETKEYWORD"
            | "GETENTITY"
            | "POLARPOINT"
            | "ANGLEFROMXAXIS"
            | "DISTANCE"
    )
}

fn pt_safearray(pt: [f64; 3]) -> Value {
    SafeArray::from_items(5, pt.map(Value::Real).to_vec())
}

fn opt_prompt(arg: Option<&Value>) -> Result<String, LispError> {
    match arg {
        None | Some(Value::Nil) => Ok(String::new()),
        Some(Value::Str(s)) => Ok(s.clone()),
        Some(other) => Err(LispError::TypeError {
            expected: "prompt string",
            actual: other.to_string(),
        }),
    }
}

fn opt_base_pt(arg: Option<&Value>) -> Result<Option<[f64; 3]>, LispError> {
    match arg {
        None | Some(Value::Nil) => Ok(None),
        Some(v) => Ok(Some(val_to_point(v)?)),
    }
}

fn out_sym(val: &Value, expected: &'static str) -> Result<Symbol, LispError> {
    match val {
        Value::Sym(s) => Ok(s.clone()),
        Value::Str(s) => Ok(Symbol::new(s)),
        other => Err(LispError::TypeError {
            expected,
            actual: other.to_string(),
        }),
    }
}

pub(crate) fn invoke(
    br: &mut dyn CadBridge,
    method_upper: &str,
    extra: &[Value],
    env_rc: &mut Rc<RefCell<Env>>,
) -> Result<Value, LispError> {
    match method_upper {
        "PROMPT" => {
            if extra.len() != 1 {
                return Err(LispError::WrongArgCount {
                    expected: "1 (message)",
                    actual: extra.len(),
                });
            }
            let msg = match &extra[0] {
                Value::Str(s) => s.as_str(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string",
                        actual: other.to_string(),
                    })
                }
            };
            lisp_core::write_output(msg);
            Ok(Value::Nil)
        }
        "INITIALIZEUSERINPUT" => {
            if extra.is_empty() || extra.len() > 2 {
                return Err(LispError::WrongArgCount {
                    expected: "1 or 2 (bits [keywords])",
                    actual: extra.len(),
                });
            }
            let bits = match &extra[0] {
                Value::Int(n) => i32::try_from(*n).map_err(|_| {
                    LispError::Cad(format!("InitializeUserInput bits out of range: {n}"))
                })?,
                other => {
                    return Err(LispError::TypeError {
                        expected: "integer",
                        actual: other.to_string(),
                    })
                }
            };
            let keywords = opt_prompt(extra.get(1))?;
            br.init_get(bits, &keywords);
            Ok(Value::Nil)
        }
        "GETPOINT" => {
            if extra.len() > 2 {
                return Err(LispError::WrongArgCount {
                    expected: "0 to 2 ([base-point] [prompt])",
                    actual: extra.len(),
                });
            }
            let (base, prompt) = match extra.len() {
                0 => (None, String::new()),
                1 => match &extra[0] {
                    Value::Str(s) => (None, s.clone()),
                    Value::Nil => (None, String::new()),
                    v => (Some(val_to_point(v)?), String::new()),
                },
                _ => (opt_base_pt(extra.first())?, opt_prompt(extra.get(1))?),
            };
            match br.get_point_ex(base, &prompt).map_err(LispError::Cad)? {
                GetInput::Value(pt) => Ok(pt_safearray(pt)),
                GetInput::Keyword(kw) => Ok(Value::Str(kw)),
                GetInput::None => Ok(Value::Nil),
            }
        }
        "GETCORNER" => {
            if extra.is_empty() || extra.len() > 2 {
                return Err(LispError::WrongArgCount {
                    expected: "1 or 2 (base-point [prompt])",
                    actual: extra.len(),
                });
            }
            let base = val_to_point(&extra[0])?;
            let prompt = opt_prompt(extra.get(1))?;
            match br.get_corner_ex(base, &prompt).map_err(LispError::Cad)? {
                GetInput::Value(pt) => Ok(pt_safearray(pt)),
                GetInput::Keyword(kw) => Ok(Value::Str(kw)),
                GetInput::None => Ok(Value::Nil),
            }
        }
        "GETDISTANCE" => {
            if extra.len() > 2 {
                return Err(LispError::WrongArgCount {
                    expected: "0 to 2 ([base-point] [prompt])",
                    actual: extra.len(),
                });
            }
            let (base, prompt) = match extra.len() {
                0 => (None, String::new()),
                1 => match &extra[0] {
                    Value::Str(s) => (None, s.clone()),
                    Value::Nil => (None, String::new()),
                    v => (Some(val_to_point(v)?), String::new()),
                },
                _ => (opt_base_pt(extra.first())?, opt_prompt(extra.get(1))?),
            };
            match br.get_dist_ex(base, &prompt).map_err(LispError::Cad)? {
                GetInput::Value(d) => Ok(Value::Real(d)),
                GetInput::Keyword(kw) => Ok(Value::Str(kw)),
                GetInput::None => Ok(Value::Nil),
            }
        }
        "GETANGLE" => {
            if extra.len() > 2 {
                return Err(LispError::WrongArgCount {
                    expected: "0 to 2 ([base-point] [prompt])",
                    actual: extra.len(),
                });
            }
            let (base, prompt) = match extra.len() {
                0 => (None, String::new()),
                1 => match &extra[0] {
                    Value::Str(s) => (None, s.clone()),
                    Value::Nil => (None, String::new()),
                    v => (Some(val_to_point(v)?), String::new()),
                },
                _ => (opt_base_pt(extra.first())?, opt_prompt(extra.get(1))?),
            };
            match br.get_angle_ex(base, &prompt, false).map_err(LispError::Cad)? {
                GetInput::Value(a) => Ok(Value::Real(a)),
                GetInput::Keyword(kw) => Ok(Value::Str(kw)),
                GetInput::None => Ok(Value::Nil),
            }
        }
        "GETINTEGER" => {
            if extra.len() > 1 {
                return Err(LispError::WrongArgCount {
                    expected: "0 or 1 ([prompt])",
                    actual: extra.len(),
                });
            }
            let prompt = opt_prompt(extra.first())?;
            match br.get_int_ex(&prompt).map_err(LispError::Cad)? {
                GetInput::Value(n) => Ok(Value::Int(n)),
                GetInput::Keyword(kw) => Ok(Value::Str(kw)),
                GetInput::None => Ok(Value::Nil),
            }
        }
        "GETREAL" => {
            if extra.len() > 1 {
                return Err(LispError::WrongArgCount {
                    expected: "0 or 1 ([prompt])",
                    actual: extra.len(),
                });
            }
            let prompt = opt_prompt(extra.first())?;
            match br.get_real_ex(&prompt).map_err(LispError::Cad)? {
                GetInput::Value(r) => Ok(Value::Real(r)),
                GetInput::Keyword(kw) => Ok(Value::Str(kw)),
                GetInput::None => Ok(Value::Nil),
            }
        }
        "GETSTRING" => {
            if extra.is_empty() || extra.len() > 2 {
                return Err(LispError::WrongArgCount {
                    expected: "1 or 2 (has-spaces [prompt])",
                    actual: extra.len(),
                });
            }
            let has_spaces = match &extra[0] {
                Value::Int(n) => *n != 0,
                Value::T => true,
                Value::Nil => false,
                Value::Sym(s) if s.as_str().eq_ignore_ascii_case(":VLAX-FALSE") => false,
                Value::Sym(_) => true,
                other => {
                    return Err(LispError::TypeError {
                        expected: "integer or boolean (has-spaces)",
                        actual: other.to_string(),
                    })
                }
            };
            let prompt = opt_prompt(extra.get(1))?;
            match br.get_string(has_spaces, &prompt).map_err(LispError::Cad)? {
                Some(s) => Ok(Value::Str(s)),
                None => Ok(Value::Nil),
            }
        }
        "GETKEYWORD" => {
            if extra.len() > 1 {
                return Err(LispError::WrongArgCount {
                    expected: "0 or 1 ([prompt])",
                    actual: extra.len(),
                });
            }
            let prompt = opt_prompt(extra.first())?;
            match br.get_kword(&prompt).map_err(LispError::Cad)? {
                Some(s) => Ok(Value::Str(s)),
                None => Ok(Value::Nil),
            }
        }
        "GETENTITY" => {
            if extra.len() < 2 || extra.len() > 3 {
                return Err(LispError::WrongArgCount {
                    expected: "2 or 3 ('object 'picked-point [prompt])",
                    actual: extra.len(),
                });
            }
            let obj_sym = out_sym(&extra[0], "output variable symbol for Object")?;
            let pt_sym = out_sym(&extra[1], "output variable symbol for PickedPoint")?;
            let prompt = opt_prompt(extra.get(2))?;
            let prompt_arg = if prompt.is_empty() {
                None
            } else {
                Some(prompt.as_str())
            };
            match br.ent_sel(prompt_arg).map_err(LispError::Cad)? {
                Some((h, pt)) => {
                    mark_vla_alive(h);
                    Env::setq(env_rc, obj_sym, Value::VlaObject(h));
                    Env::setq(env_rc, pt_sym, pt_safearray(pt));
                    Ok(Value::Nil)
                }
                None => Err(LispError::Cad("GetEntity: no object selected".into())),
            }
        }
        "POLARPOINT" => {
            if extra.len() != 3 {
                return Err(LispError::WrongArgCount {
                    expected: "3 (point angle distance)",
                    actual: extra.len(),
                });
            }
            let pt = val_to_point(&extra[0])?;
            let ang = val_to_f64(&extra[1])?;
            let dist = val_to_f64(&extra[2])?;
            if !ang.is_finite() || !dist.is_finite() {
                return Err(LispError::Cad("PolarPoint requires finite angle and distance".into()));
            }
            Ok(pt_safearray([
                pt[0] + dist * ang.cos(),
                pt[1] + dist * ang.sin(),
                pt[2],
            ]))
        }
        "ANGLEFROMXAXIS" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (start-point end-point)",
                    actual: extra.len(),
                });
            }
            let p1 = val_to_point(&extra[0])?;
            let p2 = val_to_point(&extra[1])?;
            Ok(Value::Real((p2[1] - p1[1]).atan2(p2[0] - p1[0]).rem_euclid(TAU)))
        }
        "DISTANCE" => {
            if extra.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (point1 point2)",
                    actual: extra.len(),
                });
            }
            let p1 = val_to_point(&extra[0])?;
            let p2 = val_to_point(&extra[1])?;
            let dx = p2[0] - p1[0];
            let dy = p2[1] - p1[1];
            let dz = p2[2] - p1[2];
            Ok(Value::Real((dx * dx + dy * dy + dz * dz).sqrt()))
        }
        _ => Err(LispError::Cad(format!(
            "ActiveX method '{}' is not supported on IAcadUtility",
            method_upper
        ))),
    }
}
