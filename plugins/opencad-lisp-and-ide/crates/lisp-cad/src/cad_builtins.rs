use crate::curve::cross3 as cross_vec3;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use lisp_core::{Env, LispError, Symbol, Value};

use crate::bridge::{CadBridge, DxfValue};
use crate::dxf::{dxf_to_lisp, lisp_to_dxf};

fn parse_point(val: &Value) -> Option<[f64; 3]> {
    if matches!(val, Value::Variant(_) | Value::SafeArray(_)) {
        return parse_point(&crate::variants::com_plain(val));
    }
    let coords = val.to_vec()?;
    if (coords.len() == 2 || coords.len() == 3)
        && coords.iter().all(|c| matches!(c, Value::Int(_) | Value::Real(_)))
    {
        let x = match coords.first()? {
            Value::Real(r) => *r,
            Value::Int(n) => *n as f64,
            _ => return None,
        };
        let y = match coords.get(1)? {
            Value::Real(r) => *r,
            Value::Int(n) => *n as f64,
            _ => return None,
        };
        let z = match coords.get(2) {
            Some(Value::Real(r)) => *r,
            Some(Value::Int(n)) => *n as f64,
            None => 0.0,
            _ => return None,
        };
        Some([x, y, z])
    } else {
        None
    }
}

fn parse_point_list(val: &Value) -> Option<Vec<[f64; 3]>> {
    let items = val.to_vec()?;
    if items.is_empty() {
        return None;
    }
    let mut pts = Vec::with_capacity(items.len());
    for item in &items {
        pts.push(parse_point(item)?);
    }
    Some(pts)
}

fn format_command_real(r: f64) -> String {
    if !r.is_finite() {
        return r.to_string();
    }
    let s4 = format!("{:.4}", r);
    if s4.parse::<f64>().ok() == Some(r) {
        s4
    } else {
        r.to_string()
    }
}

/// The prompt of an input function: its own, else the line the routine printed
/// for it, `(princ "\nHeight: ") (getdist pt)`.
fn asked(prompt: &str) -> String {
    let printed = lisp_core::take_unfinished_line();
    if prompt.is_empty() { printed } else { prompt.to_string() }
}

fn format_command_tokens(args: &[Value], b: &Arc<Mutex<dyn CadBridge>>) -> Vec<String> {
    // A command prints lines of its own after whatever was left unfinished.
    lisp_core::take_unfinished_line();
    let mut tokens = Vec::new();
    for arg in args {
        match arg {
            Value::Str(s) => {
                if s.trim().is_empty() {
                    tokens.push("ENTER".to_string());
                } else {
                    tokens.push(s.clone());
                }
            }
            Value::Int(n) => tokens.push(n.to_string()),
            Value::Real(r) => tokens.push(format_command_real(*r)),
            Value::Sym(s) => tokens.push(s.to_string()),
            Value::Cons(_) => {
                if let Some(items) = arg.to_vec() {
                    if let Some(Value::Ename(h)) = items.first() {
                        tokens.push(format!("0x{:X}", h));
                    } else {
                        // Coordinates list '(x y [z])
                        let formatted: Vec<String> = items
                            .iter()
                            .map(|c| match c {
                                Value::Real(r) => format_command_real(*r),
                                Value::Int(n) => format_command_real(*n as f64),
                                other => other.to_string(),
                            })
                            .collect();
                        tokens.push(formatted.join(","));
                    }
                } else {
                    tokens.push(arg.to_string());
                }
            }
            Value::Ename(h) => tokens.push(format!("0x{:X}", h)),
            Value::PickSet(ss_id) => {
                let len = {
                    let br = b.lock().unwrap_or_else(|e| e.into_inner());
                    br.ss_length(*ss_id)
                };
                let br = b.lock().unwrap_or_else(|e| e.into_inner());
                for idx in 0..len {
                    if let Some(ename) = br.ss_name(*ss_id, idx) {
                        tokens.push(format!("0x{:X}", ename));
                    }
                }
            }
            Value::Nil => tokens.push(String::new()),
            other => tokens.push(other.to_string()),
        }
    }
    tokens
}

/// The xdata one entity can carry, in bytes.
const XDATA_ROOM: i64 = 16383;

/// The bytes one application's xdata groups take, as the reference counts
/// them: 2 for the application, then 2 for each group code and its value
/// (a string 2 + 2 per character, a binary chunk 1 + its bytes). An
/// application with no groups takes nothing. `None` when a group does not
/// carry the value its code needs.
fn xdata_app_size(groups: &[(i16, DxfValue)]) -> Option<usize> {
    if groups.is_empty() {
        return Some(0);
    }
    let mut size = 2;
    for (code, value) in groups {
        let payload = match (code, value) {
            (1000, DxfValue::Str(s)) => 2 + 2 * s.encode_utf16().count(),
            (1003, DxfValue::Str(_)) => 2,
            (1002, DxfValue::Str(s)) if s == "{" || s == "}" => 1,
            (1004, DxfValue::Str(s)) if s.len() % 2 == 0 && s.chars().all(|c| c.is_ascii_hexdigit()) => 1 + s.len() / 2,
            (1005, DxfValue::Str(_) | DxfValue::Handle(_)) => 8,
            (1010..=1013, DxfValue::Point(_)) => 24,
            (1040..=1042, DxfValue::Real(_) | DxfValue::Int(_)) => 8,
            (1070, DxfValue::Int(_)) => 2,
            (1071, DxfValue::Int(_)) => 4,
            _ => return None,
        };
        size += 2 + payload;
    }
    Some(size)
}

pub fn register_cad_builtins(env: &mut Env, bridge: Arc<Mutex<dyn CadBridge>>) {
    // Set auto-command registration/unregistration hooks for global `c:NAME` bindings.
    let b_cmd = bridge.clone();
    env.command_hook = Some(Arc::new(move |cmd_name: &str| {
        let mut br = b_cmd.lock().unwrap_or_else(|e| e.into_inner());
        let _ = br.register_command(cmd_name, "OpenCAD LISP Registered Command");
    }));
    let b_uncmd = bridge.clone();
    env.unregister_command_hook = Some(Arc::new(move |cmd_name: &str| {
        let mut br = b_uncmd.lock().unwrap_or_else(|e| e.into_inner());
        let _ = br.unregister_command(cmd_name);
    }));

    fn try_invoke_lisp_c_command(
        tokens: &[String],
        env: &mut std::rc::Rc<std::cell::RefCell<lisp_core::env::Env>>,
    ) -> Result<bool, LispError> {
        const MAX_COMMAND_C_DEPTH: usize = 64;
        std::thread_local! {
            static COMMAND_C_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        }
        struct CommandDepthGuard(usize);
        impl Drop for CommandDepthGuard {
            fn drop(&mut self) {
                COMMAND_C_DEPTH.with(|c| c.set(self.0));
            }
        }

        if tokens.len() != 1 {
            return Ok(false);
        }
        let raw = tokens[0].trim();
        // Leading `.` (including `_.` / `._`) explicitly requests the built-in native command
        // and must not be intercepted by a LISP `c:` override.
        let without_underscore = raw.trim_start_matches('_');
        if raw.starts_with('.') || without_underscore.starts_with('.') {
            return Ok(false);
        }
        let norm = without_underscore.to_ascii_uppercase();
        if norm.is_empty() {
            return Ok(false);
        }
        let c_sym = Symbol::new(&format!("C:{norm}"));
        let maybe_fn = env.borrow().get(&c_sym);
        if let Some(func) = maybe_fn {
            if lisp_core::eval::is_callable_value(&func) {
                let prev_depth = COMMAND_C_DEPTH.with(|c| c.get());
                if prev_depth >= MAX_COMMAND_C_DEPTH {
                    return Err(LispError::StackOverflow);
                }
                COMMAND_C_DEPTH.with(|c| c.set(prev_depth + 1));
                let _guard = CommandDepthGuard(prev_depth);
                lisp_core::apply(&func, &[], env)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    let b = bridge.clone();
    env.def_subr("COMMAND", move |args, env| {
        let tokens = format_command_tokens(args, &b);
        if try_invoke_lisp_c_command(&tokens, env)? {
            return Ok(Value::Nil);
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.execute_command_args(&tokens).map_err(LispError::Cad)?;
        Ok(Value::Nil)
    });

    let b = bridge.clone();
    env.def_subr("COMMAND-S", move |args, env| {
        let tokens = format_command_tokens(args, &b);
        if tokens.iter().any(|t| t == "\\") {
            return Err(LispError::Eval(
                "command-s: PAUSE is not allowed in synchronous command-s".to_string(),
            ));
        }
        if try_invoke_lisp_c_command(&tokens, env)? {
            return Ok(Value::Nil);
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.execute_command_args(&tokens).map_err(LispError::Cad)?;
        Ok(Value::Nil)
    });

    let b = bridge.clone();
    env.def_subr("VL-CMDF", move |args, env| {
        let tokens = format_command_tokens(args, &b);
        if try_invoke_lisp_c_command(&tokens, env)? {
            return Ok(Value::T);
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.execute_command_args(&tokens).map_err(LispError::Cad)?;
        Ok(Value::T)
    });

    let b = bridge.clone();
    env.def_subr("INITDIA", move |args, _| {
        if args.len() > 1 {
            return Err(LispError::WrongArgCount { expected: "0 or 1 ([dialogflag])", actual: args.len() });
        }
        let use_dialog = match args.first() {
            None => true,
            Some(Value::Int(n)) => *n != 0,
            Some(Value::Nil) => false,
            Some(other) => return Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.init_dia(use_dialog);
        Ok(Value::Nil)
    });

    // ── 2. Entity Database Functions ──────────────────────────────────────────

    let b = bridge.clone();
    env.def_subr("ENTGET", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2", actual: args.len() });
        }
        let ename = match &args[0] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "ename", actual: other.to_string() }),
        };

        let app_list: Option<Vec<String>> = if args.len() == 2 {
            match &args[1] {
                Value::Cons(_) | Value::Nil => {
                    let items = args[1].to_vec().ok_or_else(|| LispError::TypeError {
                        expected: "list of application name strings",
                        actual: args[1].to_string(),
                    })?;
                    let mut list = Vec::with_capacity(items.len());
                    for it in items {
                        match it {
                            Value::Str(s) => list.push(s),
                            other => {
                                return Err(LispError::TypeError {
                                    expected: "string",
                                    actual: other.to_string(),
                                });
                            }
                        }
                    }
                    Some(list)
                }
                Value::Str(s) => Some(vec![s.clone()]),
                other => {
                    return Err(LispError::TypeError {
                        expected: "list of application name strings",
                        actual: other.to_string(),
                    });
                }
            }
        } else {
            None
        };

        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let records = br.ent_get(ename, app_list.as_deref()).map_err(LispError::Cad)?;
        Ok(dxf_to_lisp(&records))
    });

    // `(xdroom ename)`: the xdata room left on an entity, 16383 bytes in all.
    let b = bridge.clone();
    env.def_subr("XDROOM", move |args, _| {
        let [Value::Ename(h)] = args else {
            return match args {
                [other] => Err(LispError::TypeError { expected: "ename", actual: other.to_string() }),
                _ => Err(LispError::WrongArgCount { expected: "1", actual: args.len() }),
            };
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let Ok(records) = br.ent_get(*h, Some(&["*".to_string()])) else {
            return Ok(Value::Nil);
        };
        let used = records
            .iter()
            .find_map(|(c, v)| match (c, v) {
                (-3, DxfValue::XData(apps)) => Some(apps.iter().map(|(_, g)| xdata_app_size(g).unwrap_or(0)).sum()),
                _ => None,
            })
            .unwrap_or(0);
        Ok(Value::Int(XDATA_ROOM - used as i64))
    });

    // `(xdsize '(-3 ("APP" groups...) ...))`, the -3 may be left out: the bytes
    // the xdata takes. An application that is not registered gives nil.
    let b = bridge.clone();
    env.def_subr("XDSIZE", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let bad = || LispError::Eval(format!("bad xdata list: {}", args[0]));
        let list = match &args[0] {
            Value::Cons(c) if matches!(c.car, Value::Int(-3)) => c.cdr.clone(),
            other => other.clone(),
        };
        let apps = list.to_vec().filter(|a| !a.is_empty()).ok_or_else(bad)?;
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let mut total = 0usize;
        for app in apps {
            let items = app.to_vec().ok_or_else(bad)?;
            let Some(Value::Str(name)) = items.first() else { return Err(bad()) };
            if br.tbl_search("APPID", name).is_none() {
                return Ok(Value::Nil);
            }
            let groups = lisp_to_dxf(&Value::from_slice(&items[1..])).map_err(|_| bad())?;
            total += xdata_app_size(&groups).ok_or_else(bad)?;
        }
        Ok(Value::Int(total as i64))
    });

    let b = bridge.clone();
    env.def_subr("ENTMOD", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let records = lisp_to_dxf(&args[0])?;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.ent_mod(&records) {
            Err(e) if e == crate::bridge::ENTMOD_REFUSED => Ok(Value::Nil),
            Err(e) => Err(LispError::Cad(e)),
            Ok(()) => Ok(args[0].clone()),
        }
    });

    let b = bridge.clone();
    env.def_subr("ENTMAKE", move |args, _| {
        if args.len() > 1 {
            return Err(LispError::WrongArgCount { expected: "0 or 1 ([elist])", actual: args.len() });
        }
        if args.is_empty() || args[0].is_nil() {
            let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
            br.cancel_ent_make();
            return Ok(Value::Nil);
        }
        let records = lisp_to_dxf(&args[0])?;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        // As in the reference, a list that makes no entity gives nil, not an error.
        if br.ent_make(&records).is_err() {
            return Ok(Value::Nil);
        }
        if let Some(name) = br.take_made_block_name() {
            return Ok(Value::Str(name));
        }
        Ok(args[0].clone())
    });

    let b = bridge.clone();
    env.def_subr("ENTMAKEX", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let records = lisp_to_dxf(&args[0])?;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(match br.ent_make(&records) {
            Ok(handle) => Value::Ename(handle),
            Err(_) => Value::Nil,
        })
    });

    let b = bridge.clone();
    env.def_subr("ENTDEL", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let ename = match &args[0] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "ename", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.ent_del(ename).map_err(LispError::Cad)?;
        Ok(args[0].clone())
    });

    let b = bridge.clone();
    env.def_subr("ENTNEXT", move |args, _| {
        if args.len() > 1 {
            return Err(LispError::WrongArgCount { expected: "0 or 1", actual: args.len() });
        }
        let handle = if args.len() == 1 {
            match &args[0] {
                Value::Ename(h) => Some(*h),
                Value::Nil => None,
                other => return Err(LispError::TypeError { expected: "ename or nil", actual: other.to_string() }),
            }
        } else {
            None
        };

        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.ent_next(handle) {
            Some(h) => Ok(Value::Ename(h)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("ENTLAST", move |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.ent_last() {
            Some(h) => Ok(Value::Ename(h)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("ENTUPD", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let ename = match &args[0] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "ename", actual: other.to_string() }),
        };
        // Verify entity exists
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let _ = br.ent_get(ename, None).map_err(LispError::Cad)?;
        Ok(args[0].clone())
    });

    let b = bridge.clone();
    env.def_subr("HANDENT", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (hex handle string)", actual: args.len() });
        }
        let handle_str = match &args[0] {
            Value::Str(s) => s.trim(),
            other => return Err(LispError::TypeError { expected: "string handle", actual: other.to_string() }),
        };
        match u64::from_str_radix(handle_str, 16) {
            Ok(h) => {
                let br = b.lock().unwrap_or_else(|e| e.into_inner());
                if br.ent_get(h, None).is_ok() {
                    Ok(Value::Ename(h))
                } else {
                    Ok(Value::Nil)
                }
            }
            Err(_) => Ok(Value::Nil),
        }
    });

    fn extract_optional_prompt(args: &[Value]) -> Result<Option<&str>, LispError> {
        if args.len() > 1 {
            return Err(LispError::WrongArgCount {
                expected: "0 or 1 ([prompt])",
                actual: args.len(),
            });
        }
        if args.len() == 1 {
            match &args[0] {
                Value::Str(s) => Ok(Some(s.as_str())),
                Value::Nil => Ok(None),
                other => Err(LispError::TypeError {
                    expected: "string prompt or nil",
                    actual: other.to_string(),
                }),
            }
        } else {
            Ok(None)
        }
    }

    fn run_ent_sel(
        bridge: &Arc<Mutex<dyn CadBridge>>,
        prompt: Option<&str>,
    ) -> Result<Value, LispError> {
        let mut br = bridge.lock().unwrap_or_else(|e| e.into_inner());
        match br.ent_sel_ex(prompt).map_err(LispError::Cad)? {
            crate::bridge::GetInput::Value((h, pt)) => {
                let pt_val =
                    Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])]);
                Ok(Value::from_slice(&[Value::Ename(h), pt_val]))
            }
            crate::bridge::GetInput::Keyword(kw) => Ok(Value::Str(kw)),
            crate::bridge::GetInput::None => Ok(Value::Nil),
        }
    }

    let b = bridge.clone();
    env.def_subr("ENTSEL", move |args, _| {
        let prompt = extract_optional_prompt(args)?;
        run_ent_sel(&b, prompt)
    });

    fn format_nentsel_result(res: crate::bridge::NentSelResult, matrix_4x4: bool) -> Value {
        let pt_val = Value::from_slice(&[
            Value::Real(res.pick_pt[0]),
            Value::Real(res.pick_pt[1]),
            Value::Real(res.pick_pt[2]),
        ]);
        if res.containers.is_empty() {
            return Value::from_slice(&[Value::Ename(res.handle), pt_val]);
        }
        let Some(m) = res.matrix else {
            return Value::from_slice(&[Value::Ename(res.handle), pt_val]);
        };
        let mat_val = if matrix_4x4 {
            // nentselp: 4x4 homogeneous matrix (row-major)
            let rows: Vec<Value> = m
                .iter()
                .map(|row| Value::from_slice(&row.map(Value::Real)))
                .collect();
            Value::from_slice(&rows)
        } else {
            // nentsel: 4x3 transposed matrix ((x-axis) (y-axis) (z-axis) (translation))
            let rows = [
                Value::from_slice(&[Value::Real(m[0][0]), Value::Real(m[1][0]), Value::Real(m[2][0])]),
                Value::from_slice(&[Value::Real(m[0][1]), Value::Real(m[1][1]), Value::Real(m[2][1])]),
                Value::from_slice(&[Value::Real(m[0][2]), Value::Real(m[1][2]), Value::Real(m[2][2])]),
                Value::from_slice(&[Value::Real(m[0][3]), Value::Real(m[1][3]), Value::Real(m[2][3])]),
            ];
            Value::from_slice(&rows)
        };
        let containers_val = Value::from_slice(
            &res.containers.iter().map(|h| Value::Ename(*h)).collect::<Vec<_>>(),
        );
        Value::from_slice(&[Value::Ename(res.handle), pt_val, mat_val, containers_val])
    }

    let b = bridge.clone();
    env.def_subr("NENTSEL", move |args, _| {
        let prompt = extract_optional_prompt(args)?;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.nent_sel(prompt, None).map_err(LispError::Cad)? {
            Some(res) => Ok(format_nentsel_result(res, false)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("NENTSELP", move |args, _| {
        if args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "0 to 2 ([prompt] [pt])",
                actual: args.len(),
            });
        }
        let (prompt, pick_pt) = match args.len() {
            0 => (None, None),
            1 => match &args[0] {
                Value::Str(s) => (Some(s.as_str()), None),
                Value::Nil => (None, None),
                other if parse_point(other).is_some() => (None, parse_point(other)),
                other => {
                    return Err(LispError::TypeError {
                        expected: "string prompt or point list",
                        actual: other.to_string(),
                    })
                }
            },
            2 => {
                let pt = if matches!(args[1], Value::Nil) {
                    None
                } else if let Some(p) = parse_point(&args[1]) {
                    Some(p)
                } else {
                    return Err(LispError::TypeError {
                        expected: "point coordinate list '(x y [z]) or nil",
                        actual: args[1].to_string(),
                    });
                };
                let prompt = match &args[0] {
                    Value::Str(s) => Some(s.as_str()),
                    Value::Nil => None,
                    other => {
                        return Err(LispError::TypeError {
                            expected: "string prompt or nil",
                            actual: other.to_string(),
                        })
                    }
                };
                (prompt, pt)
            }
            _ => unreachable!(),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.nent_sel(prompt, pick_pt).map_err(LispError::Cad)? {
            Some(res) => Ok(format_nentsel_result(res, true)),
            None => Ok(Value::Nil),
        }
    });

    /// The nine symbol tables `tblsearch` and `tblnext` read.
    fn is_symbol_table(name: &str) -> bool {
        ["LAYER", "LTYPE", "VIEW", "STYLE", "BLOCK", "UCS", "APPID", "DIMSTYLE", "VPORT"]
            .iter()
            .any(|t| t.eq_ignore_ascii_case(name))
    }
    /// The reference's error for a table name it does not know, with the arguments.
    fn bad_table_args(table: &Value, second: Option<&Value>) -> LispError {
        let show = |v: &Value| match v {
            Value::Str(s) => format!("{s:?}"),
            other => other.to_string(),
        };
        let second = second.map_or_else(|| "nil".to_string(), show);
        LispError::Eval(format!("invalid table function argument(s): {} {second}", show(table)))
    }

    let b = bridge.clone();
    env.def_subr("TBLSEARCH", move |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "2 or 3 (table-name symbol [set-next])", actual: args.len() });
        }
        let tbl_name = match &args[0] {
            Value::Str(s) => s.as_str(),
            Value::Sym(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "table name string", actual: other.to_string() }),
        };
        let sym_name = match &args[1] {
            Value::Str(s) => s.as_str(),
            Value::Sym(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "symbol name string", actual: other.to_string() }),
        };
        if !is_symbol_table(tbl_name) {
            return Err(bad_table_args(&args[0], args.get(1)));
        }
        let set_next = args.get(2).is_some_and(|v| !v.is_nil());
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.tbl_search_setnext(tbl_name, sym_name, set_next) {
            Some(records) => Ok(crate::dxf::dxf_to_lisp(&records)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("TBLNEXT", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (table-name [rewind])", actual: args.len() });
        }
        let tbl_name = match &args[0] {
            Value::Str(s) => s.as_str(),
            Value::Sym(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "table name string", actual: other.to_string() }),
        };
        if !is_symbol_table(tbl_name) {
            return Err(bad_table_args(&args[0], args.get(1)));
        }
        let rewind = args.len() == 2 && args[1] != Value::Nil;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.tbl_next(tbl_name, rewind) {
            Some(records) => Ok(crate::dxf::dxf_to_lisp(&records)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("REGAPP", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let app_name = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        if app_name.is_empty()
            || app_name.chars().count() > 255
            || app_name.starts_with(' ')
            || app_name.ends_with(' ')
            || app_name.chars().any(|c| {
                c.is_control()
                    || matches!(c, '<' | '>' | '/' | '\\' | '"' | ':' | ';' | '?' | '*' | '|' | ',' | '=' | '`')
            })
        {
            return Ok(Value::Nil);
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let newly_registered = br.reg_app(app_name).map_err(LispError::Cad)?;
        if newly_registered {
            Ok(Value::Str(app_name.to_string()))
        } else {
            Ok(Value::Nil)
        }
    });

    // (ocs-vplayer-color layers color [layout [except]]): per-viewport layer
    // colour on every layer matching `layers` (comma-separated patterns, `*`
    // `?` `#`) in every floating viewport of `layout` (nil = all paper-space
    // layouts), minus the viewport enames in `except`. `color` is an index or
    // (r g b). One undo step; returns T.
    let b = bridge.clone();
    env.def_subr("OCS-VPLAYER-COLOR", move |args, _| {
        if !(2..=4).contains(&args.len()) {
            return Err(LispError::WrongArgCount { expected: "2-4", actual: args.len() });
        }
        let layers = match &args[0] {
            Value::Str(s) => s.clone(),
            other => return Err(LispError::TypeError { expected: "layer pattern string", actual: other.to_string() }),
        };
        let byte = |v: &Value| match v {
            Value::Int(n) if (0..=255).contains(n) => Some(*n as u8),
            _ => None,
        };
        let color = match &args[1] {
            Value::Int(n) if (1..=255).contains(n) => crate::bridge::VpColor::Index(*n as u8),
            list @ Value::Cons(_) => match list.to_vec().as_deref() {
                Some([r, g, b]) => match (byte(r), byte(g), byte(b)) {
                    (Some(r), Some(g), Some(b)) => crate::bridge::VpColor::Rgb([r, g, b]),
                    _ => return Err(LispError::TypeError { expected: "(r g b) with 0-255", actual: list.to_string() }),
                },
                _ => return Err(LispError::TypeError { expected: "(r g b)", actual: list.to_string() }),
            },
            other => return Err(LispError::TypeError { expected: "colour index 1-255 or (r g b)", actual: other.to_string() }),
        };
        let layout = match args.get(2) {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) => Some(s.clone()),
            Some(other) => return Err(LispError::TypeError { expected: "layout name or nil", actual: other.to_string() }),
        };
        let mut except = Vec::new();
        match args.get(3) {
            None | Some(Value::Nil) => {}
            Some(Value::Ename(h)) => except.push(*h),
            Some(list @ Value::Cons(_)) => {
                for item in list.to_vec().unwrap_or_default() {
                    match item {
                        Value::Ename(h) => except.push(h),
                        other => return Err(LispError::TypeError { expected: "viewport ename", actual: other.to_string() }),
                    }
                }
            }
            Some(other) => return Err(LispError::TypeError { expected: "list of viewport enames", actual: other.to_string() }),
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.vp_layer_color(&layers, color, layout.as_deref(), &except).map_err(LispError::Cad)?;
        Ok(Value::T)
    });

    // ── 3. Selection Sets: (ssget ...) ────────────────────────────────────────

    enum SsgetPointMode {
        None,
        OneOrTwoPoints,
        TwoPointsOrList,
        PointList,
    }

    fn ssget_point_mode(mode: &str) -> SsgetPointMode {
        let trimmed = mode.trim().trim_start_matches('_').to_ascii_uppercase();
        let base = trimmed.split(':').next().unwrap_or("");
        match base {
            "" => SsgetPointMode::OneOrTwoPoints,
            "W" | "C" | "B" | "BOX" => SsgetPointMode::TwoPointsOrList,
            "WP" | "CP" | "F" => SsgetPointMode::PointList,
            _ => SsgetPointMode::None,
        }
    }

    let b = bridge.clone();
    env.def_subr("SSGET", move |args, _| {
        let mut mode_str = String::new();
        let mut points: Option<Vec<[f64; 3]>> = None;
        let mut filter = None;

        let mut arg_idx = 0;
        if arg_idx < args.len() {
            match &args[arg_idx] {
                Value::Str(s) => {
                    mode_str = s.clone();
                    arg_idx += 1;
                }
                Value::Nil => {
                    arg_idx += 1;
                }
                _ => {}
            }
        }

        // Check for point or points list according to the mode so DXF filters like
        // '((10 5.0 5.0)) are not misclassified as spatial selection points.
        if arg_idx < args.len() {
            if args[arg_idx] == Value::Nil {
                arg_idx += 1;
            } else {
                match ssget_point_mode(&mode_str) {
                    SsgetPointMode::None => {}
                    SsgetPointMode::OneOrTwoPoints => {
                        if let Some(pt1) = parse_point(&args[arg_idx]) {
                            arg_idx += 1;
                            if arg_idx < args.len() {
                                if let Some(pt2) = parse_point(&args[arg_idx]) {
                                    arg_idx += 1;
                                    points = Some(vec![pt1, pt2]);
                                } else {
                                    if args[arg_idx] == Value::Nil {
                                        arg_idx += 1;
                                    }
                                    points = Some(vec![pt1]);
                                }
                            } else {
                                points = Some(vec![pt1]);
                            }
                        }
                    }
                    SsgetPointMode::TwoPointsOrList => {
                        if let Some(pt1) = parse_point(&args[arg_idx]) {
                            arg_idx += 1;
                            if arg_idx < args.len() {
                                if let Some(pt2) = parse_point(&args[arg_idx]) {
                                    arg_idx += 1;
                                    points = Some(vec![pt1, pt2]);
                                } else {
                                    if args[arg_idx] == Value::Nil {
                                        arg_idx += 1;
                                    }
                                    points = Some(vec![pt1]);
                                }
                            } else {
                                points = Some(vec![pt1]);
                            }
                        } else if let Some(pt_list) = parse_point_list(&args[arg_idx]) {
                            if pt_list.len() == 2 {
                                arg_idx += 1;
                                points = Some(pt_list);
                            }
                        }
                    }
                    SsgetPointMode::PointList => {
                        if let Some(pt_list) = parse_point_list(&args[arg_idx]) {
                            if pt_list.len() >= 2 {
                                arg_idx += 1;
                                points = Some(pt_list);
                            }
                        }
                    }
                }
            }
        }

        // Check for DXF filter list
        if arg_idx < args.len() {
            if args[arg_idx] != Value::Nil {
                filter = Some(lisp_to_dxf(&args[arg_idx])?);
            }
        }

        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let ss_handle = br.ss_get(&mode_str, points.as_deref(), filter.as_deref()).map_err(LispError::Cad)?;
        match ss_handle {
            Some(handle) => Ok(Value::PickSet(handle)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("SSLENGTH", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let ss = match &args[0] {
            Value::PickSet(h) => *h,
            other => return Err(LispError::TypeError { expected: "pickset", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Value::Int(br.ss_length(ss) as i64))
    });

    let b = bridge.clone();
    env.def_subr("SSNAME", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2", actual: args.len() });
        }
        let ss = match &args[0] {
            Value::PickSet(h) => *h,
            other => return Err(LispError::TypeError { expected: "pickset", actual: other.to_string() }),
        };
        // As in the reference, a real index is cut to its whole part, and a
        // negative one names no entity; non-finite floats are rejected.
        let idx = match &args[1] {
            Value::Int(n) => {
                if *n < 0 {
                    return Ok(Value::Nil);
                }
                usize::try_from(*n).ok()
            }
            Value::Real(r) => {
                if !r.is_finite() {
                    return Err(LispError::Eval(format!("bad argument value: non-finite index {r}")));
                }
                let t = r.trunc();
                if t < 0.0 {
                    return Ok(Value::Nil);
                }
                if t >= usize::MAX as f64 {
                    None
                } else {
                    Some(t as usize)
                }
            }
            other => return Err(LispError::TypeError { expected: "number index", actual: other.to_string() }),
        };
        let Some(idx) = idx else {
            return Ok(Value::Nil);
        };

        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.ss_name(ss, idx) {
            Some(ename) => Ok(Value::Ename(ename)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("SSADD", move |args, _| {
        if args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "0, 1, or 2", actual: args.len() });
        }
        let ename = if let Some(first) = args.first() {
            match first {
                Value::Ename(h) => Some(*h),
                Value::Int(n) => Some(*n as u64),
                other => return Err(LispError::TypeError { expected: "ename", actual: other.to_string() }),
            }
        } else {
            None
        };

        let ss_handle = if let Some(second) = args.get(1) {
            match second {
                Value::PickSet(h) => Some(*h),
                other => return Err(LispError::TypeError { expected: "pickset", actual: other.to_string() }),
            }
        } else {
            None
        };

        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(en) = ename {
            let res_ss = br.ss_add(en, ss_handle).map_err(LispError::Cad)?;
            Ok(Value::PickSet(res_ss))
        } else {
            let res_ss = br.ss_add(0, None).map_err(LispError::Cad)?;
            Ok(Value::PickSet(res_ss))
        }
    });

    let b = bridge.clone();
    env.def_subr("SSDEL", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2", actual: args.len() });
        }
        let ename = match &args[0] {
            Value::Ename(h) => *h,
            Value::Int(n) => *n as u64,
            other => return Err(LispError::TypeError { expected: "ename", actual: other.to_string() }),
        };
        let ss = match &args[1] {
            Value::PickSet(h) => *h,
            other => return Err(LispError::TypeError { expected: "pickset", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        // An entity that is not in the set gives nil.
        if !br.ss_memb(ename, ss) {
            return Ok(Value::Nil);
        }
        br.ss_del(ename, ss).map_err(LispError::Cad)?;
        Ok(args[1].clone())
    });

    let b = bridge.clone();
    env.def_subr("SSMEMB", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2", actual: args.len() });
        }
        let ename = match &args[0] {
            Value::Ename(h) => *h,
            Value::Int(n) => *n as u64,
            other => return Err(LispError::TypeError { expected: "ename", actual: other.to_string() }),
        };
        let ss = match &args[1] {
            Value::PickSet(h) => *h,
            other => return Err(LispError::TypeError { expected: "pickset", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        // A member gives back its entity name.
        if br.ss_memb(ename, ss) { Ok(args[0].clone()) } else { Ok(Value::Nil) }
    });

    let b = bridge.clone();
    env.def_subr("SSSETFIRST", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (gripset [pickset])",
                actual: args.len(),
            });
        }
        let gripset = args[0].clone();
        if !matches!(&gripset, Value::PickSet(_) | Value::Nil) {
            return Err(LispError::TypeError {
                expected: "pickset or nil",
                actual: gripset.to_string(),
            });
        }
        let pickset = args.get(1).cloned().unwrap_or(Value::Nil);
        if !matches!(&pickset, Value::PickSet(_) | Value::Nil) {
            return Err(LispError::TypeError {
                expected: "pickset or nil",
                actual: pickset.to_string(),
            });
        }
        let active_ss = match (&pickset, &gripset) {
            (Value::PickSet(h), _) => Some(*h),
            (_, Value::PickSet(h)) => Some(*h),
            _ => None,
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let mut handles = Vec::new();
        if let Some(ss_id) = active_ss {
            let len = br.ss_length(ss_id);
            for i in 0..len {
                if let Some(h) = br.ss_name(ss_id, i) {
                    handles.push(h);
                }
            }
        }
        br.ss_set_first(&handles).map_err(LispError::Cad)?;
        Ok(Value::from_slice(&[gripset, pickset]))
    });

    let b = bridge.clone();
    env.def_subr("SSGETFIRST", move |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "0",
                actual: args.len(),
            });
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let ss_val = match br.ss_get_first().map_err(LispError::Cad)? {
            Some(id) => Value::PickSet(id),
            None => Value::Nil,
        };
        Ok(Value::from_slice(&[Value::Nil, ss_val]))
    });

    let b = bridge.clone();
    env.def_subr("SSNAMEX", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (ss [index])",
                actual: args.len(),
            });
        }
        let ss = match &args[0] {
            Value::PickSet(h) => *h,
            other => {
                return Err(LispError::TypeError {
                    expected: "pickset",
                    actual: other.to_string(),
                })
            }
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(idx_val) = args.get(1) {
            let idx = match idx_val {
                Value::Int(n) if *n >= 0 => *n as usize,
                Value::Int(_) => return Ok(Value::Nil),
                other => {
                    return Err(LispError::TypeError {
                        expected: "integer index",
                        actual: other.to_string(),
                    })
                }
            };
            if let Some(h) = br.ss_name(ss, idx) {
                Ok(Value::from_slice(&[Value::Int(0), Value::Ename(h), Value::Int(0)]))
            } else {
                Ok(Value::Nil)
            }
        } else {
            let len = br.ss_length(ss);
            let mut entries = Vec::with_capacity(len);
            for i in 0..len {
                if let Some(h) = br.ss_name(ss, i) {
                    entries.push(Value::from_slice(&[Value::Int(0), Value::Ename(h), Value::Int(0)]));
                }
            }
            Ok(Value::from_slice(&entries))
        }
    });

    // ── 4. Interactive User Input ─────────────────────────────────────────────

    let b = bridge.clone();
    env.def_subr("GETPOINT", move |args, _| {
        let (base_pt, prompt) = parse_optional_pt_prompt(args)?;
        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_point_ex(base_pt, prompt).map_err(LispError::Cad)? {
            crate::bridge::GetInput::Value(pt) => Ok(Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])])),
            crate::bridge::GetInput::Keyword(kw) => Ok(Value::Str(kw)),
            crate::bridge::GetInput::None => Ok(Value::Nil),
        }
    });

    fn parse_pt_list(v: &Value) -> Result<[f64; 3], LispError> {
        let Some(coords) = v.to_vec() else {
            return Err(LispError::TypeError { expected: "2D or 3D point list", actual: v.to_string() });
        };
        if coords.len() != 2 && coords.len() != 3 {
            return Err(LispError::TypeError { expected: "2D or 3D point list", actual: v.to_string() });
        }
        let num = |item: &Value| match item {
            Value::Real(r) => Ok(*r),
            Value::Int(n) => Ok(*n as f64),
            other => Err(LispError::TypeError { expected: "number in point list", actual: other.to_string() }),
        };
        let x = num(&coords[0])?;
        let y = num(&coords[1])?;
        let z = if coords.len() == 3 { num(&coords[2])? } else { 0.0 };
        Ok([x, y, z])
    }

    fn parse_optional_pt_prompt<'a>(args: &'a [Value]) -> Result<(Option<[f64; 3]>, &'a str), LispError> {
        if args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "0 to 2 ([pt] [msg])", actual: args.len() });
        }
        let mut base_pt = None;
        let mut prompt = "";
        for arg in args {
            match arg {
                Value::Str(p) => prompt = p.as_str(),
                Value::Cons(_) => base_pt = Some(parse_pt_list(arg)?),
                Value::Nil => {}
                other => {
                    return Err(LispError::TypeError {
                        expected: "point list or prompt string",
                        actual: other.to_string(),
                    });
                }
            }
        }
        Ok((base_pt, prompt))
    }

    let b = bridge.clone();
    env.def_subr("GETCORNER", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (base-pt [prompt])", actual: args.len() });
        }
        let base_pt = parse_pt_list(&args[0])?;
        let prompt = match args.get(1) {
            None | Some(Value::Nil) => "",
            Some(Value::Str(s)) => s.as_str(),
            Some(other) => return Err(LispError::TypeError { expected: "string prompt", actual: other.to_string() }),
        };

        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_corner_ex(base_pt, prompt).map_err(LispError::Cad)? {
            crate::bridge::GetInput::Value(pt) => Ok(Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])])),
            crate::bridge::GetInput::Keyword(kw) => Ok(Value::Str(kw)),
            crate::bridge::GetInput::None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("GETANGLE", move |args, _| {
        let (base_pt, prompt) = parse_optional_pt_prompt(args)?;
        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_angle_ex(base_pt, prompt, false).map_err(LispError::Cad)? {
            crate::bridge::GetInput::Value(ang) => Ok(Value::Real(ang)),
            crate::bridge::GetInput::Keyword(kw) => Ok(Value::Str(kw)),
            crate::bridge::GetInput::None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("GETORIENT", move |args, _| {
        let (base_pt, prompt) = parse_optional_pt_prompt(args)?;
        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_angle_ex(base_pt, prompt, true).map_err(LispError::Cad)? {
            crate::bridge::GetInput::Value(ang) => Ok(Value::Real(ang)),
            crate::bridge::GetInput::Keyword(kw) => Ok(Value::Str(kw)),
            crate::bridge::GetInput::None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("GETDIST", move |args, _| {
        let (base_pt, prompt) = parse_optional_pt_prompt(args)?;
        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_dist_ex(base_pt, prompt).map_err(LispError::Cad)? {
            crate::bridge::GetInput::Value(d) => Ok(Value::Real(d)),
            crate::bridge::GetInput::Keyword(kw) => Ok(Value::Str(kw)),
            crate::bridge::GetInput::None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("GETSTRING", move |args, _| {
        if args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "0 to 2 ([cr] [msg])", actual: args.len() });
        }
        let mut has_spaces = false;
        let mut prompt = "";

        for (i, arg) in args.iter().enumerate() {
            match arg {
                Value::Str(p) => prompt = p.as_str(),
                Value::Int(n) => has_spaces = *n != 0,
                Value::T => has_spaces = true,
                Value::Nil => {}
                // Before a prompt, anything but nil allows spaces.
                _ if i == 0 && args.len() == 2 => has_spaces = true,
                other => {
                    return Err(LispError::TypeError {
                        expected: "string prompt or boolean flag",
                        actual: other.to_string(),
                    });
                }
            }
        }

        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_string(has_spaces, prompt).map_err(LispError::Cad)? {
            Some(s) => Ok(Value::Str(s)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("GETINT", move |args, _| {
        let prompt = extract_optional_prompt(args)?.unwrap_or("");
        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_int_ex(prompt).map_err(LispError::Cad)? {
            crate::bridge::GetInput::Value(n) => Ok(Value::Int(n)),
            crate::bridge::GetInput::Keyword(kw) => Ok(Value::Str(kw)),
            crate::bridge::GetInput::None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("GETREAL", move |args, _| {
        let prompt = extract_optional_prompt(args)?.unwrap_or("");
        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_real_ex(prompt).map_err(LispError::Cad)? {
            crate::bridge::GetInput::Value(r) => Ok(Value::Real(r)),
            crate::bridge::GetInput::Keyword(kw) => Ok(Value::Str(kw)),
            crate::bridge::GetInput::None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("GETKWORD", move |args, _| {
        let prompt = extract_optional_prompt(args)?.unwrap_or("");
        let prompt = &asked(prompt);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_kword(prompt).map_err(LispError::Cad)? {
            Some(k) => Ok(Value::Str(k)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("INITGET", move |args, _| {
        if args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "0 to 2 ([bits] [string])", actual: args.len() });
        }
        let mut bits = 0i32;
        let mut keywords = "";

        for arg in args {
            match arg {
                Value::Int(n) => bits = *n as i32,
                Value::Str(s) => keywords = s.as_str(),
                Value::Nil => {}
                other => {
                    return Err(LispError::TypeError {
                        expected: "integer bits or keyword string",
                        actual: other.to_string(),
                    });
                }
            }
        }

        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.init_get(bits, keywords);
        Ok(Value::Nil)
    });

    // ── 5. System Variables ───────────────────────────────────────────────────

    /// Variables whose value is a 2D point: `getvar` gives them as (x y).
    fn is_2d_var(name: &str) -> bool {
        ["SCREENSIZE", "LIMMIN", "LIMMAX", "SNAPUNIT", "GRIDUNIT", "SNAPBASE"]
            .iter()
            .any(|v| v.eq_ignore_ascii_case(name))
    }

    let b = bridge.clone();
    env.def_subr("GETVAR", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let name = match &args[0] {
            Value::Str(s) => s.as_str(),
            Value::Sym(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "string or symbol variable name", actual: other.to_string() }),
        };

        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_var(name) {
            Ok(DxfValue::Str(s)) => Ok(Value::Str(s)),
            Ok(DxfValue::Int(n)) => Ok(Value::Int(n)),
            Ok(DxfValue::Real(r)) => Ok(Value::Real(r)),
            Ok(DxfValue::Point(pt)) if is_2d_var(name) => Ok(Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1])])),
            Ok(DxfValue::Point(pt)) => Ok(Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])])),
            Ok(DxfValue::Handle(h)) => Ok(Value::Str(format!("{:X}", h))),
            Ok(DxfValue::XData(_)) => Ok(Value::Nil),
            Err(_) => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("SETVAR", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2", actual: args.len() });
        }
        let name = match &args[0] {
            Value::Str(s) => s.as_str(),
            Value::Sym(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "string or symbol variable name", actual: other.to_string() }),
        };
        let rejected = || LispError::Eval(format!("{}: \"{}\" {}", crate::bridge::SETVAR_REJECTED, name, args[1]));
        // No variable takes nil, T or a symbol; these variables hold 2D points.
        if matches!(args[1], Value::Nil | Value::T | Value::Sym(_)) {
            return Err(rejected());
        }
        let upper = name.to_ascii_uppercase();
        if matches!(upper.as_str(), "LIMMIN" | "LIMMAX" | "SNAPBASE" | "SNAPUNIT" | "GRIDUNIT")
            && args[1].to_vec().is_some_and(|c| c.len() != 2)
        {
            return Err(rejected());
        }

        let dxf_val = match &args[1] {
            Value::Str(s) => DxfValue::Str(s.clone()),
            Value::Int(n) => DxfValue::Int(*n),
            Value::Real(r) => DxfValue::Real(*r),
            Value::Nil => DxfValue::Int(0),
            Value::T => DxfValue::Int(1),
            Value::Cons(_) => {
                if let Some(coords) = args[1].to_vec() {
                    if coords.len() >= 2 && coords.len() <= 3 && coords.iter().all(|c| matches!(c, Value::Int(_) | Value::Real(_))) {
                        let x = match &coords[0] { Value::Real(r) => *r, Value::Int(n) => *n as f64, _ => 0.0 };
                        let y = match &coords[1] { Value::Real(r) => *r, Value::Int(n) => *n as f64, _ => 0.0 };
                        let z = match coords.get(2) { Some(Value::Real(r)) => *r, Some(Value::Int(n)) => *n as f64, _ => 0.0 };
                        DxfValue::Point([x, y, z])
                    } else {
                        DxfValue::Str(args[1].to_string())
                    }
                } else {
                    DxfValue::Str(args[1].to_string())
                }
            }
            other => DxfValue::Str(other.to_string()),
        };

        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.set_var(name, dxf_val)
            .map_err(|e| if e == crate::bridge::SETVAR_REJECTED { rejected() } else { LispError::Cad(e) })?;
        Ok(args[1].clone())
    });

    // ── 6. Dialogs & UI ───────────────────────────────────────────────────────

    let b = bridge.clone();
    env.def_subr("ALERT", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let msg = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                });
            }
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.alert(msg);
        Ok(Value::Nil)
    });

    // ── 7. Object Model Emulation: (vlax-*) ────────────────────────────────────

    let b = bridge.clone();
    env.def_subr("VLAX-ENAME->VLA-OBJECT", move |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        match &args[0] {
            Value::Ename(h) => {
                crate::activex::mark_vla_alive(*h);
                Ok(Value::VlaObject(*h))
            }
            other => Err(LispError::TypeError { expected: "ename", actual: other.to_string() }),
        }
    });

    env.def_subr("VLAX-VLA-OBJECT->ENAME", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::VlaObject(h) => {
                if crate::activex::is_synthetic_vla_handle(*h) {
                    return Err(LispError::Cad(
                        "ActiveX object does not represent a drawing entity".to_string(),
                    ));
                }
                Ok(Value::Ename(*h))
            }
            other => Err(LispError::TypeError { expected: "vla-object", actual: other.to_string() }),
        }
    });

    env.def_subr("VLAX-3D-POINT", |args, _| {
        if args.is_empty() || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 3 (pt-list or x y [z])",
                actual: args.len(),
            });
        }
        let pt = if args.len() == 1 {
            parse_point(&args[0]).ok_or_else(|| LispError::TypeError {
                expected: "2D or 3D point list",
                actual: args[0].to_string(),
            })?
        } else {
            let x = match &args[0] {
                Value::Real(r) => *r,
                Value::Int(n) => *n as f64,
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            };
            let y = match &args[1] {
                Value::Real(r) => *r,
                Value::Int(n) => *n as f64,
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            };
            let z = match args.get(2) {
                Some(Value::Real(r)) => *r,
                Some(Value::Int(n)) => *n as f64,
                None => 0.0,
                Some(other) => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            };
            [x, y, z]
        };
        Ok(crate::variants::array_variant(pt.map(Value::Real).to_vec()))
    });

    env.def_subr("VLAX-2D-POINT", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (pt-list or x y)",
                actual: args.len(),
            });
        }
        let (x, y) = if args.len() == 1 {
            let pt = parse_point(&args[0]).ok_or_else(|| LispError::TypeError {
                expected: "2D or 3D point list",
                actual: args[0].to_string(),
            })?;
            (pt[0], pt[1])
        } else {
            let x = match &args[0] {
                Value::Real(r) => *r,
                Value::Int(n) => *n as f64,
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            };
            let y = match &args[1] {
                Value::Real(r) => *r,
                Value::Int(n) => *n as f64,
                other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
            };
            (x, y)
        };
        Ok(crate::variants::array_variant(vec![Value::Real(x), Value::Real(y)]))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-COLLECTION-ITEMS", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "vla-object collection", actual: other.to_string() }),
        };
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let items = crate::activex::vlax_collection_items(&mut *br, handle)?;
        Ok(Value::from_slice(&items))
    });

    let b = bridge.clone();
    env.def_subr("LAYOUTLIST", move |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        let names = b.lock().unwrap_or_else(|e| e.into_inner()).layout_names();
        Ok(Value::from_slice(&names.into_iter().map(Value::Str).collect::<Vec<_>>()))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-MAP-COLLECTION", move |args, env_rc| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (collection function)", actual: args.len() });
        }
        let Value::VlaObject(handle) = &args[0] else {
            return Err(LispError::TypeError { expected: "vla-object collection", actual: args[0].to_string() });
        };
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        // the function may call the host itself: release the bridge first
        let items = crate::activex::vlax_collection_items(&mut *b.lock().unwrap_or_else(|e| e.into_inner()), *handle)?;
        for item in items {
            lisp_core::apply(&args[1], &[item], env_rc)?;
        }
        Ok(args[0].clone())
    });

    let b = bridge.clone();
    env.def_subr("VLAX-GET-PROPERTY", move |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let handle = match &args[0] {
            Value::VlaObject(h) => *h,
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "vla-object", actual: other.to_string() }),
        };
        let prop_name = match &args[1] {
            Value::Sym(s) => s.as_str().to_ascii_uppercase(),
            Value::Str(s) => s.to_ascii_uppercase(),
            other => return Err(LispError::TypeError { expected: "property symbol or string", actual: other.to_string() }),
        };

        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        crate::activex::vlax_get_property(&mut *br, handle, &prop_name)
    });

    let b = bridge.clone();
    env.def_subr("VLAX-PUT-PROPERTY", move |args, _| {
        if args.len() != 3 { return Err(LispError::WrongArgCount { expected: "3", actual: args.len() }); }
        let handle = match &args[0] {
            Value::VlaObject(h) => *h,
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "vla-object", actual: other.to_string() }),
        };
        let prop_name = match &args[1] {
            Value::Sym(s) => s.as_str().to_ascii_uppercase(),
            Value::Str(s) => s.to_ascii_uppercase(),
            other => return Err(LispError::TypeError { expected: "property symbol", actual: other.to_string() }),
        };

        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        crate::activex::vlax_put_property(&mut *br, handle, &prop_name, &args[2])
    });

    let b = bridge.clone();
    env.def_subr("VLAX-INVOKE-METHOD", move |args, env_rc| {
        if args.len() < 2 { return Err(LispError::WrongArgCount { expected: "at least 2", actual: args.len() }); }
        let handle = match &args[0] {
            Value::VlaObject(h) => *h,
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "vla-object", actual: other.to_string() }),
        };
        let method_name = match &args[1] {
            Value::Sym(s) => s.as_str().to_ascii_uppercase(),
            Value::Str(s) => s.to_ascii_uppercase(),
            other => return Err(LispError::TypeError { expected: "method symbol", actual: other.to_string() }),
        };

        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        crate::activex::vlax_invoke_method(&mut *br, handle, &method_name, &args[2..], env_rc)
    });

    // ── 8. LData Persistent Storage: (vlax-ldata-*) ───────────────────────────

    fn ldata_dict_name(arg: &Value) -> Result<String, LispError> {
        match arg {
            Value::Str(s) => Ok(s.clone()),
            Value::Sym(s) => Ok(s.as_str().to_string()),
            Value::VlaObject(h) | Value::Ename(h) => Ok(format!("__VLAX_LDATA_OBJ_{h:X}")),
            other => Err(LispError::TypeError {
                expected: "dict string/symbol or vla-object/ename",
                actual: other.to_string(),
            }),
        }
    }

    let b = bridge.clone();
    env.def_subr("VLAX-LDATA-PUT", move |args, _| {
        if !(3..=4).contains(&args.len()) {
            return Err(LispError::WrongArgCount { expected: "3 or 4 (dict key val [private])", actual: args.len() });
        }
        let dict = ldata_dict_name(&args[0])?;
        let key = match &args[1] {
            Value::Str(s) => s.as_str(),
            Value::Sym(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "key string/symbol", actual: other.to_string() }),
        };
        let val_repr = lisp_core::ast::exact_repr(&args[2]);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.ldata_put(&dict, key, &val_repr).map_err(LispError::Cad)?;
        Ok(args[2].clone())
    });

    let b = bridge.clone();
    env.def_subr("VLAX-LDATA-GET", move |args, _| {
        if !(2..=4).contains(&args.len()) {
            return Err(LispError::WrongArgCount { expected: "2 to 4 (dict key [default [private]])", actual: args.len() });
        }
        let dict = ldata_dict_name(&args[0])?;
        let key = match &args[1] {
            Value::Str(s) => s.as_str(),
            Value::Sym(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "key string/symbol", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.ldata_get(&dict, key) {
            Some(s) => Ok(lisp_core::parse_one(&s).unwrap_or(Value::Str(s))),
            // A missing key gives the default, when there is one.
            None => Ok(args.get(2).cloned().unwrap_or(Value::Nil)),
        }
    });

    let b = bridge.clone();
    env.def_subr("VLAX-LDATA-DELETE", move |args, _| {
        if !(2..=3).contains(&args.len()) {
            return Err(LispError::WrongArgCount { expected: "2 or 3 (dict key [private])", actual: args.len() });
        }
        let dict = ldata_dict_name(&args[0])?;
        let key = match &args[1] {
            Value::Str(s) => s.as_str(),
            Value::Sym(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "key string/symbol", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        // Nothing to delete gives nil.
        if br.ldata_get(&dict, key).is_none() {
            return Ok(Value::Nil);
        }
        br.ldata_delete(&dict, key).map_err(LispError::Cad)?;
        Ok(Value::T)
    });

    let b = bridge.clone();
    env.def_subr("VLAX-LDATA-LIST", move |args, _| {
        if !(1..=2).contains(&args.len()) {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (dict [private])", actual: args.len() });
        }
        let dict = ldata_dict_name(&args[0])?;
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let items = br.ldata_list(&dict);
        let mut list_pairs = Vec::new();
        for (k, v) in items {
            let val_node = lisp_core::parse_one(&v).unwrap_or(Value::Str(v));
            list_pairs.push(Value::cons(Value::Str(k), val_node));
        }
        Ok(Value::from_slice(&list_pairs))
    });

    // Convert COM Variant / SafeArray / :VLAX-TRUE / :VLAX-FALSE values to plain
    // LISP lists and -1 / 0 booleans (used by `vlax-get` and `vlax-invoke`).
    fn com_to_lisp(val: &Value) -> Value {
        let plain = crate::variants::com_plain(val);
        match plain {
            Value::Sym(ref s) if s.as_str() == ":VLAX-TRUE" => Value::Int(-1),
            Value::Sym(ref s) if s.as_str() == ":VLAX-FALSE" => Value::Int(0),
            Value::Cons(ref c) => {
                Value::cons(com_to_lisp(&c.car), com_to_lisp(&c.cdr))
            }
            other => other,
        }
    }

    // VLAX aliases. `vlax-get` and `vlax-invoke` unwrap COM Variant / SafeArray
    // values to plain LISP lists and booleans to -1 / 0.
    env.def_subr("VLAX-GET", move |args, env_rc| {
        let func_opt = env_rc.borrow().get(&lisp_core::Symbol::new("VLAX-GET-PROPERTY"));
        let Some(f) = func_opt else {
            return Ok(Value::Nil);
        };
        let res = lisp_core::apply(&f, args, env_rc)?;
        Ok(com_to_lisp(&res))
    });

    env.def_subr("VLAX-PUT", move |args, env_rc| {
        let func_opt = env_rc.borrow().get(&lisp_core::Symbol::new("VLAX-PUT-PROPERTY"));
        if let Some(f) = func_opt {
            lisp_core::apply(&f, args, env_rc)
        } else {
            Ok(Value::Nil)
        }
    });

    env.def_subr("VLAX-INVOKE", move |args, env_rc| {
        let func_opt = env_rc.borrow().get(&lisp_core::Symbol::new("VLAX-INVOKE-METHOD"));
        let Some(f) = func_opt else {
            return Ok(Value::Nil);
        };
        let res = lisp_core::apply(&f, args, env_rc)?;
        // Unwrap any COM Variant / SafeArray written to output-symbol arguments
        // (e.g. `(vlax-invoke obj 'GetBoundingBox 'pmin 'pmax)`).
        for arg in args.iter().skip(2) {
            if let Value::Sym(sym) = arg {
                let bound = env_rc.borrow().get(sym);
                if let Some(v) = bound {
                    if matches!(v, Value::Variant(_) | Value::SafeArray(_)) {
                        lisp_core::Env::setq(env_rc, sym.clone(), com_to_lisp(&v));
                    }
                }
            }
        }
        Ok(com_to_lisp(&res))
    });

    // Object Model Reflection & Type introspection
    let b = bridge.clone();
    env.def_subr("VLAX-METHOD-APPLICABLE-P", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (vla-object method-sym)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::VlaObject(h) | Value::Ename(h) => *h,
            _ => return Ok(Value::Nil),
        };
        let method = match &args[1] {
            Value::Sym(s) => s.as_str().to_ascii_uppercase(),
            Value::Str(s) => s.to_ascii_uppercase(),
            _ => return Ok(Value::Nil),
        };
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(if crate::activex::vlax_method_applicable_p(&*br, handle, &method) {
            Value::T
        } else {
            Value::Nil
        })
    });

    let b = bridge.clone();
    env.def_subr("VLAX-PROPERTY-AVAILABLE-P", move |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "2 or 3 (vla-object prop-sym [act])", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::VlaObject(h) | Value::Ename(h) => *h,
            _ => return Ok(Value::Nil),
        };
        let prop = match &args[1] {
            Value::Sym(s) => s.as_str().to_ascii_uppercase(),
            Value::Str(s) => s.to_ascii_uppercase(),
            _ => return Ok(Value::Nil),
        };
        let check_writable = args.get(2).is_some_and(|v| v.is_truthy());
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(if crate::activex::vlax_property_available_p(&*br, handle, &prop, check_writable) {
            Value::T
        } else {
            Value::Nil
        })
    });

    let b = bridge.clone();
    env.def_subr("VLAX-DUMP-OBJECT", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (vla-object [methods-flag])",
                actual: args.len(),
            });
        }
        let handle = match &args[0] {
            Value::VlaObject(h) => *h,
            other => {
                return Err(LispError::TypeError {
                    expected: "vla-object",
                    actual: other.to_string(),
                })
            }
        };
        let include_methods = args.get(1).is_some_and(|v| v.is_truthy());
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let dump = crate::activex::vlax_dump_object(&mut *br, handle, include_methods)?;
        lisp_core::write_output(&dump);
        Ok(Value::T)
    });

    let b = bridge.clone();
    env.def_subr("VLAX-TYPEINFO-AVAILABLE-P", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (vla-object)", actual: args.len() });
        }
        let Value::VlaObject(h) = args[0] else {
            return Ok(Value::Nil);
        };
        if crate::reactors::is_reactor(h) {
            return Ok(Value::Nil);
        }
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        if crate::activex::is_vla_released(h) {
            return Ok(Value::Nil);
        }
        if crate::activex::is_synthetic_vla_handle(h) {
            return Ok(Value::T);
        }
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(if br.ent_get(h, None).is_ok() { Value::T } else { Value::Nil })
    });

    for name in [
        "VLAX-PRODUCT-KEY",
        "VLAX-MACHINE-PRODUCT-KEY",
        "VLAX-USER-PRODUCT-KEY",
    ] {
        env.def_subr(name, |args, _| {
            if !args.is_empty() {
                return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
            }
            Ok(Value::Str("Software\\OpenCADStudio\\OpenCADStudio".to_string()))
        });
    }

    env.def_subr("VLAX-IMPORT-TYPE-LIBRARY", |_args, _| {
        Err(LispError::Eval(
            "vlax-import-type-library is not supported in OpenCAD Studio: Windows COM type libraries are unavailable".to_string(),
        ))
    });

    fn split_prop_axis(prop_upper: &str) -> (&str, Option<usize>) {
        if let Some(base) = prop_upper.strip_suffix("/X") {
            (base, Some(0))
        } else if let Some(base) = prop_upper.strip_suffix("/Y") {
            (base, Some(1))
        } else if let Some(base) = prop_upper.strip_suffix("/Z") {
            (base, Some(2))
        } else {
            (prop_upper, None)
        }
    }

    fn activex_to_opm_value(val: Value) -> Value {
        let plain = crate::variants::com_plain(&val);
        match &plain {
            Value::Sym(s) if s.as_str().eq_ignore_ascii_case(":VLAX-TRUE") => Value::Int(1),
            Value::Sym(s) if s.as_str().eq_ignore_ascii_case(":VLAX-FALSE") => Value::Int(0),
            _ => plain,
        }
    }

    /// Guard that allows `Ename`-based property functions to inspect a live entity even if a
    /// separate `vlax-ename->vla-object` wrapper for the same handle was released, without
    /// changing `(vlax-object-released-p vobj)` afterwards.
    struct EnameAliveGuard {
        handle: u64,
        restore_released: bool,
    }
    impl EnameAliveGuard {
        fn enter(val: &Value) -> Result<Self, LispError> {
            match val {
                Value::Ename(h) => {
                    let was_released = crate::activex::is_vla_released(*h);
                    if was_released {
                        crate::activex::mark_vla_alive(*h);
                    }
                    Ok(Self {
                        handle: *h,
                        restore_released: was_released,
                    })
                }
                Value::VlaObject(h) => {
                    if crate::reactors::is_reactor(*h) {
                        return Err(LispError::TypeError {
                            expected: "entity name",
                            actual: val.to_string(),
                        });
                    }
                    if crate::activex::is_vla_released(*h) {
                        return Err(LispError::Cad("ActiveX object has been released".to_string()));
                    }
                    Ok(Self {
                        handle: *h,
                        restore_released: false,
                    })
                }
                other => Err(LispError::TypeError {
                    expected: "entity name",
                    actual: other.to_string(),
                }),
            }
        }
    }
    impl Drop for EnameAliveGuard {
        fn drop(&mut self) {
            if self.restore_released {
                crate::activex::mark_vla_released(self.handle);
            }
        }
    }

    /// Read or write a vertex sub-property (`Position`, `Position/X|Y|Z`, `Bulge`, `StartWidth`, `EndWidth`)
    /// on an `LWPOLYLINE` for 4-arg `getpropertyvalue` and 5-arg `setpropertyvalue`.
    fn get_lwpoly_vertex_prop(
        br: &dyn CadBridge,
        handle: u64,
        collection_upper: &str,
        idx: usize,
        subprop_upper: &str,
    ) -> Result<Value, LispError> {
        if collection_upper != "VERTICES" {
            return Err(LispError::Cad(format!(
                "Unknown property collection '{collection_upper}'"
            )));
        }
        let recs = br.ent_get(handle, None).map_err(LispError::Cad)?;
        let etype = recs
            .iter()
            .find_map(|(c, v)| if *c == 0 { if let DxfValue::Str(s) = v { Some(s.as_str()) } else { None } } else { None })
            .unwrap_or("");
        if !etype.eq_ignore_ascii_case("LWPOLYLINE") {
            return Err(LispError::Cad(format!(
                "Collection 'Vertices' is not supported on '{etype}'"
            )));
        }
        let elev = recs
            .iter()
            .find_map(|(c, v)| if *c == 38 { match v { DxfValue::Real(r) => Some(*r), DxfValue::Int(n) => Some(*n as f64), _ => None } } else { None })
            .unwrap_or(0.0);
        // Partition vertices at each group 10
        let mut v_idx: Option<usize> = None;
        let mut found_pt: Option<[f64; 3]> = None;
        let mut sw = 0.0;
        let mut ew = 0.0;
        let mut bulge = 0.0;
        for (c, v) in &recs {
            if *c == 10 {
                if v_idx == Some(idx) {
                    break;
                }
                v_idx = Some(v_idx.map_or(0, |k| k + 1));
                if v_idx == Some(idx) {
                    if let DxfValue::Point(p) = v {
                        found_pt = Some([p[0], p[1], elev]);
                    }
                }
            } else if v_idx == Some(idx) {
                match (*c, v) {
                    (40, DxfValue::Real(r)) => sw = *r,
                    (40, DxfValue::Int(n)) => sw = *n as f64,
                    (41, DxfValue::Real(r)) => ew = *r,
                    (41, DxfValue::Int(n)) => ew = *n as f64,
                    (42, DxfValue::Real(r)) => bulge = *r,
                    (42, DxfValue::Int(n)) => bulge = *n as f64,
                    _ => {}
                }
            }
        }
        let pt = found_pt.ok_or_else(|| {
            LispError::Cad(format!("Vertex index {idx} out of range"))
        })?;
        let (base_sub, axis) = split_prop_axis(subprop_upper);
        match (base_sub, axis) {
            ("POSITION", None) => Ok(Value::from_slice(&[
                Value::Real(pt[0]),
                Value::Real(pt[1]),
                Value::Real(pt[2]),
            ])),
            ("POSITION", Some(ax)) if ax < 3 => Ok(Value::Real(pt[ax])),
            ("BULGE", None) => Ok(Value::Real(bulge)),
            ("STARTWIDTH", None) => Ok(Value::Real(sw)),
            ("ENDWIDTH", None) => Ok(Value::Real(ew)),
            _ => Err(LispError::Cad(format!(
                "Unknown vertex property '{subprop_upper}'"
            ))),
        }
    }

    fn set_lwpoly_vertex_prop(
        br: &mut dyn CadBridge,
        handle: u64,
        collection_upper: &str,
        idx: usize,
        subprop_upper: &str,
        val: &Value,
    ) -> Result<(), LispError> {
        if collection_upper != "VERTICES" {
            return Err(LispError::Cad(format!(
                "Unknown property collection '{collection_upper}'"
            )));
        }
        let mut recs = br.ent_get(handle, None).map_err(LispError::Cad)?;
        let etype = recs
            .iter()
            .find_map(|(c, v)| if *c == 0 { if let DxfValue::Str(s) = v { Some(s.as_str()) } else { None } } else { None })
            .unwrap_or("");
        if !etype.eq_ignore_ascii_case("LWPOLYLINE") {
            return Err(LispError::Cad(format!(
                "Collection 'Vertices' is not supported on '{etype}'"
            )));
        }
        // Locate the slice [start..end) of `recs` belonging to vertex `idx`
        let mut v_starts: Vec<usize> = Vec::new();
        for (pos, (c, _)) in recs.iter().enumerate() {
            if *c == 10 {
                v_starts.push(pos);
            }
        }
        let &v_start = v_starts.get(idx).ok_or_else(|| {
            LispError::Cad(format!("Vertex index {idx} out of range"))
        })?;
        let v_end = v_starts
            .get(idx + 1)
            .copied()
            .unwrap_or_else(|| {
                recs[v_start + 1..]
                    .iter()
                    .position(|(c, _)| !matches!(*c, 40 | 41 | 42 | 91))
                    .map_or(recs.len(), |rel| v_start + 1 + rel)
            });

        let to_num = |v: &Value| -> Result<f64, LispError> {
            match v {
                Value::Real(r) => Ok(*r),
                Value::Int(n) => Ok(*n as f64),
                other => Err(LispError::TypeError {
                    expected: "number",
                    actual: other.to_string(),
                }),
            }
        };
        let (base_sub, axis) = split_prop_axis(subprop_upper);
        match (base_sub, axis) {
            ("POSITION", None) => {
                let pt = parse_point(val).ok_or_else(|| LispError::TypeError {
                    expected: "2D or 3D point list",
                    actual: val.to_string(),
                })?;
                if let DxfValue::Point(cur) = &mut recs[v_start].1 {
                    cur[0] = pt[0];
                    cur[1] = pt[1];
                }
            }
            ("POSITION", Some(ax)) if ax < 2 => {
                let num = to_num(val)?;
                if let DxfValue::Point(cur) = &mut recs[v_start].1 {
                    cur[ax] = num;
                }
            }
            ("POSITION", Some(2)) => {
                let num = to_num(val)?;
                if let Some((_, slot)) = recs.iter_mut().find(|(c, _)| *c == 38) {
                    *slot = DxfValue::Real(num);
                } else {
                    recs.push((38, DxfValue::Real(num)));
                }
            }
            ("BULGE" | "STARTWIDTH" | "ENDWIDTH", None) => {
                let target_code: i16 = match base_sub {
                    "STARTWIDTH" => 40,
                    "ENDWIDTH" => 41,
                    _ => 42,
                };
                let num = to_num(val)?;
                if let Some((_, slot)) = recs[v_start + 1..v_end]
                    .iter_mut()
                    .find(|(c, _)| *c == target_code)
                {
                    *slot = DxfValue::Real(num);
                } else {
                    recs.insert(v_end, (target_code, DxfValue::Real(num)));
                }
            }
            _ => {
                return Err(LispError::Cad(format!(
                    "Unknown vertex property '{subprop_upper}'"
                )))
            }
        }
        if !recs.iter().any(|(c, _)| *c == -1) {
            recs.insert(0, (-1, DxfValue::Handle(handle)));
        }
        br.ent_mod(&recs).map_err(LispError::Cad)
    }

    let b = bridge.clone();
    env.def_subr("GETPROPERTYVALUE", move |args, _| {
        if args.len() < 2 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "2 to 4 (ename propname [idx [subprop]])",
                actual: args.len(),
            });
        }
        let prop_upper = match &args[1] {
            Value::Str(s) => s.to_ascii_uppercase(),
            Value::Sym(s) => s.as_str().to_ascii_uppercase(),
            other => {
                return Err(LispError::TypeError {
                    expected: "property name string",
                    actual: other.to_string(),
                })
            }
        };
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let guard = EnameAliveGuard::enter(&args[0])?;
        let handle = guard.handle;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        if args.len() == 4 {
            let idx = match &args[2] {
                Value::Int(n) if *n >= 0 => *n as usize,
                other => {
                    return Err(LispError::TypeError {
                        expected: "non-negative integer index",
                        actual: other.to_string(),
                    })
                }
            };
            let subprop = match &args[3] {
                Value::Str(s) => s.to_ascii_uppercase(),
                Value::Sym(s) => s.as_str().to_ascii_uppercase(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "sub-property name string",
                        actual: other.to_string(),
                    })
                }
            };
            return get_lwpoly_vertex_prop(&*br, handle, &prop_upper, idx, &subprop);
        }
        let (base_prop, axis) = split_prop_axis(&prop_upper);
        let raw = crate::activex::vlax_get_property(&mut *br, handle, base_prop)?;
        let mut val = activex_to_opm_value(raw);
        if let Some(ax) = axis {
            let items = val.to_vec().ok_or_else(|| {
                LispError::Cad(format!("Property '{base_prop}' is not a point/vector"))
            })?;
            return items.get(ax).cloned().ok_or_else(|| {
                LispError::Cad(format!("Component index {ax} out of range for '{base_prop}'"))
            });
        }
        if let Some(idx_val) = args.get(2) {
            let idx = match idx_val {
                Value::Int(n) if *n >= 0 => *n as usize,
                other => {
                    return Err(LispError::TypeError {
                        expected: "non-negative integer index",
                        actual: other.to_string(),
                    })
                }
            };
            let items = val.to_vec().ok_or_else(|| {
                LispError::Cad(format!("Property '{base_prop}' is not an indexed list"))
            })?;
            val = items.get(idx).cloned().ok_or_else(|| {
                LispError::Cad(format!("Property index {idx} out of range for '{base_prop}'"))
            })?;
        }
        Ok(val)
    });

    let b = bridge.clone();
    env.def_subr("SETPROPERTYVALUE", move |args, _| {
        if args.len() < 3 || args.len() > 5 {
            return Err(LispError::WrongArgCount {
                expected: "3 to 5 (ename propname value [idx] | ename coll idx subprop value)",
                actual: args.len(),
            });
        }
        let prop_upper = match &args[1] {
            Value::Str(s) => s.to_ascii_uppercase(),
            Value::Sym(s) => s.as_str().to_ascii_uppercase(),
            other => {
                return Err(LispError::TypeError {
                    expected: "property name string",
                    actual: other.to_string(),
                })
            }
        };
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let guard = EnameAliveGuard::enter(&args[0])?;
        let handle = guard.handle;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        if args.len() == 5 {
            let idx = match &args[2] {
                Value::Int(n) if *n >= 0 => *n as usize,
                other => {
                    return Err(LispError::TypeError {
                        expected: "non-negative integer index",
                        actual: other.to_string(),
                    })
                }
            };
            let subprop = match &args[3] {
                Value::Str(s) => s.to_ascii_uppercase(),
                Value::Sym(s) => s.as_str().to_ascii_uppercase(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "sub-property name string",
                        actual: other.to_string(),
                    })
                }
            };
            set_lwpoly_vertex_prop(&mut *br, handle, &prop_upper, idx, &subprop, &args[4])?;
            return Ok(Value::Nil);
        }
        let (base_prop, axis) = split_prop_axis(&prop_upper);
        if let Some(ax) = axis {
            let cur_raw = crate::activex::vlax_get_property(&mut *br, handle, base_prop)?;
            let mut items = activex_to_opm_value(cur_raw).to_vec().ok_or_else(|| {
                LispError::Cad(format!("Property '{base_prop}' is not a point/vector"))
            })?;
            if ax >= items.len() {
                return Err(LispError::Cad(format!(
                    "Component index {ax} out of range for '{base_prop}'"
                )));
            }
            let num = match &args[2] {
                Value::Real(r) => *r,
                Value::Int(n) => *n as f64,
                other => {
                    return Err(LispError::TypeError {
                        expected: "number",
                        actual: other.to_string(),
                    })
                }
            };
            items[ax] = Value::Real(num);
            crate::activex::vlax_put_property(
                &mut *br,
                handle,
                base_prop,
                &Value::from_slice(&items),
            )?;
        } else if let Some(idx_val) = args.get(3) {
            let idx = match idx_val {
                Value::Int(n) if *n >= 0 => *n as usize,
                other => {
                    return Err(LispError::TypeError {
                        expected: "non-negative integer index",
                        actual: other.to_string(),
                    })
                }
            };
            let cur_raw = crate::activex::vlax_get_property(&mut *br, handle, base_prop)?;
            let mut items = activex_to_opm_value(cur_raw).to_vec().ok_or_else(|| {
                LispError::Cad(format!("Property '{base_prop}' is not an indexed list"))
            })?;
            if idx >= items.len() {
                return Err(LispError::Cad(format!(
                    "Property index {idx} out of range for '{base_prop}'"
                )));
            }
            items[idx] = args[2].clone();
            crate::activex::vlax_put_property(
                &mut *br,
                handle,
                base_prop,
                &Value::from_slice(&items),
            )?;
        } else {
            crate::activex::vlax_put_property(&mut *br, handle, base_prop, &args[2])?;
        }
        Ok(Value::Nil)
    });

    let b = bridge.clone();
    env.def_subr("ISPROPERTYREADONLY", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (ename propname)",
                actual: args.len(),
            });
        }
        let prop_upper = match &args[1] {
            Value::Str(s) => s.to_ascii_uppercase(),
            Value::Sym(s) => s.as_str().to_ascii_uppercase(),
            other => {
                return Err(LispError::TypeError {
                    expected: "property name string",
                    actual: other.to_string(),
                })
            }
        };
        let (base_prop, axis) = split_prop_axis(&prop_upper);
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let guard = EnameAliveGuard::enter(&args[0])?;
        let handle = guard.handle;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        if !crate::activex::vlax_property_available_p(&*br, handle, base_prop, false) {
            return Err(LispError::Cad(format!("Unknown property '{prop_upper}'")));
        }
        if let Some(ax) = axis {
            let cur_raw = crate::activex::vlax_get_property(&mut *br, handle, base_prop)?;
            let items = activex_to_opm_value(cur_raw).to_vec().ok_or_else(|| {
                LispError::Cad(format!("Property '{base_prop}' is not a point/vector"))
            })?;
            if ax >= items.len() {
                return Err(LispError::Cad(format!(
                    "Component index {ax} out of range for '{base_prop}'"
                )));
            }
        }
        let writable = crate::activex::vlax_property_available_p(&*br, handle, base_prop, true);
        Ok(if writable { Value::Nil } else { Value::T })
    });

    let b = bridge.clone();
    env.def_subr("DUMPALLPROPERTIES", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (ename [context])",
                actual: args.len(),
            });
        }
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let guard = EnameAliveGuard::enter(&args[0])?;
        let handle = guard.handle;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let dump = crate::activex::vlax_dump_object(&mut *br, handle, false)?;
        lisp_core::write_output(&dump);
        Ok(Value::Nil)
    });

    let b = bridge.clone();
    env.def_subr("VPORTS", move |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let tilemode = match br.get_var("TILEMODE") {
            Ok(DxfValue::Int(n)) => n,
            _ => 1,
        };
        let cvport = match br.get_var("CVPORT") {
            Ok(DxfValue::Int(n)) if n > 0 => n,
            _ => if tilemode == 0 { 1 } else { 2 },
        };
        let mut entries: Vec<(i64, [f64; 2], [f64; 2])> = Vec::new();
        if tilemode == 0 {
            let active_tab = match br.get_var("CTAB") {
                Ok(DxfValue::Str(s)) if !s.trim().is_empty() => s,
                _ => "Model".to_string(),
            };
            let mut cur = br.ent_next(None);
            let mut visited = 0usize;
            while let Some(h) = cur {
                visited += 1;
                if visited > 100_000 {
                    break;
                }
                if let Ok(recs) = br.ent_get(h, None) {
                    let is_vp = recs.iter().any(|(c, v)| {
                        *c == 0 && matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case("VIEWPORT"))
                    });
                    if is_vp {
                        // DXF group 68 <= 0 indicates an off/inactive viewport.
                        let status = recs
                            .iter()
                            .find_map(|(c, v)| if *c == 68 { if let DxfValue::Int(n) = v { Some(*n) } else { None } } else { None })
                            .unwrap_or(1);
                        let tab = recs
                            .iter()
                            .find_map(|(c, v)| if *c == 410 { if let DxfValue::Str(s) = v { Some(s.as_str()) } else { None } } else { None })
                            .unwrap_or("Model");
                        if status > 0 && tab.eq_ignore_ascii_case(&active_tab) {
                            let id = recs.iter().find_map(|(c, v)| if *c == 69 { if let DxfValue::Int(n) = v { Some(*n) } else { None } } else { None }).unwrap_or(1);
                            let ctr = recs.iter().find_map(|(c, v)| if *c == 10 { if let DxfValue::Point(p) = v { Some(*p) } else { None } } else { None }).unwrap_or([0.0; 3]);
                            let w = recs.iter().find_map(|(c, v)| if *c == 40 { match v { DxfValue::Real(r) => Some(*r), DxfValue::Int(n) => Some(*n as f64), _ => None } } else { None }).unwrap_or(1.0);
                            let hgt = recs.iter().find_map(|(c, v)| if *c == 41 { match v { DxfValue::Real(r) => Some(*r), DxfValue::Int(n) => Some(*n as f64), _ => None } } else { None }).unwrap_or(1.0);
                            entries.push((
                                id,
                                [ctr[0] - w * 0.5, ctr[1] - hgt * 0.5],
                                [ctr[0] + w * 0.5, ctr[1] + hgt * 0.5],
                            ));
                        }
                    }
                }
                cur = br.ent_next(Some(h));
            }
        } else if let Some(vps) = br.active_vports() {
            // Model-space viewport IDs start at 2 (1 is reserved for paper space), matching CVPORT.
            for (idx, (ll, ur)) in vps.into_iter().take(64).enumerate() {
                entries.push((2 + idx as i64, ll, ur));
            }
        }
        if entries.is_empty() {
            entries.push((cvport, [0.0, 0.0], [1.0, 1.0]));
        } else if let Some(pos) = entries.iter().position(|(id, _, _)| *id == cvport) {
            if pos > 0 {
                let active = entries.remove(pos);
                entries.insert(0, active);
            }
        }
        let lisp_entries: Vec<Value> = entries
            .into_iter()
            .map(|(id, ll, ur)| {
                Value::from_slice(&[
                    Value::Int(id),
                    Value::from_slice(&[Value::Real(ll[0]), Value::Real(ll[1])]),
                    Value::from_slice(&[Value::Real(ur[0]), Value::Real(ur[1])]),
                ])
            })
            .collect();
        Ok(Value::from_slice(&lisp_entries))
    });

    let b = bridge.clone();
    env.def_subr("SETVIEW", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (view-descriptor [vport-id])",
                actual: args.len(),
            });
        }
        if let Some(vp_arg) = args.get(1) {
            if !matches!(vp_arg, Value::Int(_) | Value::Nil) {
                return Err(LispError::TypeError {
                    expected: "integer viewport id",
                    actual: vp_arg.to_string(),
                });
            }
        }
        if args[0].is_nil() {
            return Ok(Value::Nil);
        }
        let records = crate::dxf::lisp_to_dxf(&args[0])?;
        let mut p10: Option<[f64; 3]> = None;
        let mut p11: Option<[f64; 3]> = None;
        let mut p12: Option<[f64; 3]> = None;
        let mut height: Option<f64> = None;
        for (code, val) in &records {
            match (*code, val) {
                (40, DxfValue::Real(h)) if *h > 0.0 => height = Some(*h),
                (40, DxfValue::Int(h)) if *h > 0 => height = Some(*h as f64),
                (10, DxfValue::Point(pt)) => p10 = Some(*pt),
                (11, DxfValue::Point(pt)) => p11 = Some(*pt),
                (12, DxfValue::Point(pt)) => p12 = Some(*pt),
                _ => {}
            }
        }
        // Reject non-VIEW alists that contain zero view definition groups.
        if p10.is_none() && p11.is_none() && p12.is_none() && height.is_none() {
            return Ok(Value::Nil);
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let tilemode = match br.get_var("TILEMODE") {
            Ok(DxfValue::Int(n)) => n,
            _ => 1,
        };
        if tilemode == 0 {
            let cvport = match br.get_var("CVPORT") {
                Ok(DxfValue::Int(n)) if n > 0 => n,
                _ => 1,
            };
            let target_vp = match args.get(1) {
                Some(Value::Int(n)) if *n > 0 => *n,
                _ => cvport,
            };
            // Standard CAD refuses setview on viewport 1 (the Paper Space sheet itself).
            if target_vp == 1 {
                return Ok(Value::Nil);
            }
        }
        // In DXF VIEW records, group 10 is the DCS center offset and group 12 is the WCS target;
        // for plan views the effective WCS view center is target + center offset.
        let center = match (p10, p12) {
            (Some(c), Some(t)) => Some([t[0] + c[0], t[1] + c[1], t[2]]),
            (Some(c), None) => Some(c),
            (None, Some(t)) => Some(t),
            (None, None) => None,
        };
        if let Some(ctr) = center {
            let zoom_cmd = match height {
                Some(h) => format!("ZOOM CENTER {} {} {} {}", ctr[0], ctr[1], ctr[2], h),
                None => format!("ZOOM CENTER {} {} {} 1X", ctr[0], ctr[1], ctr[2]),
            };
            let _ = br.execute_command(&zoom_cmd);
        }
        Ok(args[0].clone())
    });

    env.def_subr("TABLET", |args, _| {
        if args.len() != 1 && args.len() != 5 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 5 (code [row1 row2 row3 direction])",
                actual: args.len(),
            });
        }
        if !matches!(&args[0], Value::Int(_)) {
            return Err(LispError::TypeError {
                expected: "integer code",
                actual: args[0].to_string(),
            });
        }
        Err(LispError::Eval(
            "tablet is not supported in OpenCAD Studio: digitizer tablets are not available".into(),
        ))
    });

    env.def_subr("GETCNAME", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (cname)", actual: args.len() });
        }
        let name = match &args[0] {
            Value::Str(s) => s.trim(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return Ok(Value::Nil);
        }
        if let Some(rest) = name.strip_prefix('_') {
            if rest.is_empty() {
                Ok(Value::Nil)
            } else {
                Ok(Value::Str(rest.to_ascii_uppercase()))
            }
        } else {
            Ok(Value::Str(format!("_{}", name.to_ascii_uppercase())))
        }
    });

    env.def_subr("MENUGROUP", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (groupname)", actual: args.len() });
        }
        let name = match &args[0] {
            Value::Str(s) => s.trim(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        if name.eq_ignore_ascii_case("OPENCAD") || name.eq_ignore_ascii_case("ACAD") {
            Ok(Value::Str(name.to_string()))
        } else {
            Ok(Value::Nil)
        }
    });

    crate::variants::register(env);

    // Standard ActiveX boolean & variant-type constants
    env.set_local(lisp_core::Symbol::new(":VLAX-TRUE"), Value::Sym(lisp_core::Symbol::new(":VLAX-TRUE")));
    env.set_local(lisp_core::Symbol::new(":VLAX-FALSE"), Value::Sym(lisp_core::Symbol::new(":VLAX-FALSE")));
    env.set_local(lisp_core::Symbol::new(":VLAX-NULL"), Value::Sym(lisp_core::Symbol::new(":VLAX-NULL")));
    env.set_local(lisp_core::Symbol::new("VLAX-TRUE"), Value::Sym(lisp_core::Symbol::new(":VLAX-TRUE")));
    env.set_local(lisp_core::Symbol::new("VLAX-FALSE"), Value::Sym(lisp_core::Symbol::new(":VLAX-FALSE")));
    env.set_local(lisp_core::Symbol::new("VLAX-VBEMPTY"), Value::Int(0));
    env.set_local(lisp_core::Symbol::new("VLAX-VBNULL"), Value::Int(1));
    env.set_local(lisp_core::Symbol::new("VLAX-VBINTEGER"), Value::Int(2));
    env.set_local(lisp_core::Symbol::new("VLAX-VBLONG"), Value::Int(3));
    env.set_local(lisp_core::Symbol::new("VLAX-VBSINGLE"), Value::Int(4));
    env.set_local(lisp_core::Symbol::new("VLAX-VBDOUBLE"), Value::Int(5));
    env.set_local(lisp_core::Symbol::new("VLAX-VBSTRING"), Value::Int(8));
    env.set_local(lisp_core::Symbol::new("VLAX-VBOBJECT"), Value::Int(9));
    env.set_local(lisp_core::Symbol::new("VLAX-VBBOOLEAN"), Value::Int(11));
    env.set_local(lisp_core::Symbol::new("VLAX-VBVARIANT"), Value::Int(12));
    env.set_local(lisp_core::Symbol::new("VLAX-VBDATAOBJECT"), Value::Int(13));
    env.set_local(lisp_core::Symbol::new("VLAX-VBARRAY"), Value::Int(8192));
    for (first, names) in [
        (
            0,
            &[
                "ACALIGNMENTLEFT", "ACALIGNMENTCENTER", "ACALIGNMENTRIGHT", "ACALIGNMENTALIGNED",
                "ACALIGNMENTMIDDLE", "ACALIGNMENTFIT", "ACALIGNMENTTOPLEFT", "ACALIGNMENTTOPCENTER",
                "ACALIGNMENTTOPRIGHT", "ACALIGNMENTMIDDLELEFT", "ACALIGNMENTMIDDLECENTER",
                "ACALIGNMENTMIDDLERIGHT", "ACALIGNMENTBOTTOMLEFT", "ACALIGNMENTBOTTOMCENTER",
                "ACALIGNMENTBOTTOMRIGHT",
            ][..],
        ),
        (
            1,
            &[
                "ACATTACHMENTPOINTTOPLEFT", "ACATTACHMENTPOINTTOPCENTER", "ACATTACHMENTPOINTTOPRIGHT",
                "ACATTACHMENTPOINTMIDDLELEFT", "ACATTACHMENTPOINTMIDDLECENTER",
                "ACATTACHMENTPOINTMIDDLERIGHT", "ACATTACHMENTPOINTBOTTOMLEFT",
                "ACATTACHMENTPOINTBOTTOMCENTER", "ACATTACHMENTPOINTBOTTOMRIGHT",
            ][..],
        ),
        (
            0,
            &["ACNONECONTENT", "ACBLOCKCONTENT", "ACMTEXTCONTENT", "ACTOLERANCECONTENT"][..],
        ),
        (
            0,
            &[
                "ACHATCHPATTERNTYPEUSERDEFINED",
                "ACHATCHPATTERNTYPEPREDEFINED",
                "ACHATCHPATTERNTYPECUSTOMDEFINED",
            ][..],
        ),
        (
            0,
            &[
                "ACHATCHSTYLENORMAL",
                "ACHATCHSTYLEOUTER",
                "ACHATCHSTYLEIGNORE",
            ][..],
        ),
        (0, &["ACHATCHOBJECT", "ACGRADIENTOBJECT"][..]),
    ] {
        for (n, name) in (first..).zip(names) {
            env.set_local(lisp_core::Symbol::new(name), Value::Int(n));
        }
    }
    // More ActiveX enum values, as the reference defines them.
    for (name, n) in [
            ("ACBYBLOCK", 0), ("ACRED", 1), ("ACYELLOW", 2), ("ACGREEN", 3), ("ACCYAN", 4),
            ("ACBLUE", 5), ("ACMAGENTA", 6), ("ACWHITE", 7), ("ACBYLAYER", 256), ("ACTRUE", 1),
            ("ACFALSE", 0), ("ACMODELSPACE", 1), ("ACPAPERSPACE", 0), ("ACACTIVEVIEWPORT", 0),
            ("ACALLVIEWPORTS", 1), ("ACEXTENDNONE", 0), ("ACEXTENDTHISENTITY", 1),
            ("ACEXTENDOTHERENTITY", 2), ("ACEXTENDBOTH", 3), ("ACSELECTIONSETWINDOW", 0),
            ("ACSELECTIONSETCROSSING", 1), ("ACSELECTIONSETFENCE", 2),
            ("ACSELECTIONSETPREVIOUS", 3), ("ACSELECTIONSETLAST", 4), ("ACSELECTIONSETALL", 5),
            ("ACSELECTIONSETWINDOWPOLYGON", 6), ("ACSELECTIONSETCROSSINGPOLYGON", 7),
            ("ACLNWTBYLAYER", -1), ("ACLNWTBYBLOCK", -2), ("ACLNWTBYLWDEFAULT", -3),
            ("ACLNWT000", 0), ("ACLNWT005", 5), ("ACLNWT009", 9), ("ACLNWT013", 13),
            ("ACLNWT015", 15), ("ACLNWT018", 18), ("ACLNWT020", 20), ("ACLNWT025", 25),
            ("ACLNWT030", 30), ("ACLNWT035", 35), ("ACLNWT040", 40), ("ACLNWT050", 50),
            ("ACLNWT053", 53), ("ACLNWT060", 60), ("ACLNWT070", 70), ("ACLNWT080", 80),
            ("ACLNWT090", 90), ("ACLNWT100", 100), ("ACLNWT106", 106), ("ACLNWT120", 120),
            ("ACLNWT140", 140), ("ACLNWT158", 158), ("ACLNWT200", 200), ("ACLNWT211", 211),
            ("ACATTRIBUTEMODENORMAL", 0), ("ACATTRIBUTEMODEINVISIBLE", 1),
            ("ACATTRIBUTEMODECONSTANT", 2), ("ACATTRIBUTEMODEVERIFY", 4),
            ("ACATTRIBUTEMODEPRESET", 8), ("ACATTRIBUTEMODELOCKPOSITION", 16),
            ("ACATTRIBUTEMODEMULTIPLELINE", 32), ("ACHORIZONTALALIGNMENTLEFT", 0),
            ("ACHORIZONTALALIGNMENTCENTER", 1), ("ACHORIZONTALALIGNMENTRIGHT", 2),
            ("ACHORIZONTALALIGNMENTALIGNED", 3), ("ACHORIZONTALALIGNMENTMIDDLE", 4),
            ("ACHORIZONTALALIGNMENTFIT", 5), ("ACVERTICALALIGNMENTBASELINE", 0),
            ("ACVERTICALALIGNMENTBOTTOM", 1), ("ACVERTICALALIGNMENTMIDDLE", 2),
            ("ACVERTICALALIGNMENTTOP", 3), ("ACTOPTOBOTTOM", 3), ("ACBOTTOMTOTOP", 4),
            ("ACLEFTTORIGHT", 1), ("ACRIGHTTOLEFT", 2), ("ACBYSTYLE", 5), ("ACCENTERNONE", 2),
            ("ACCENTERMARK", 0), ("ACCENTERLINE", 1), ("ACARROWDEFAULT", 0),
            ("ACARROWCLOSEDBLANK", 1), ("ACARROWCLOSED", 2), ("ACARROWDOT", 3),
            ("ACARROWARCHTICK", 4), ("ACARROWOBLIQUE", 5), ("ACARROWOPEN", 6), ("ACARROWORIGIN", 7),
            ("ACARROWORIGIN2", 8), ("ACARROWOPEN90", 9), ("ACARROWOPEN30", 10),
            ("ACARROWDOTSMALL", 11), ("ACARROWDOTBLANK", 12), ("ACARROWSMALL", 13),
            ("ACARROWBOXBLANK", 14), ("ACARROWBOXFILLED", 15), ("ACARROWDATUMBLANK", 16),
            ("ACARROWDATUMFILLED", 17), ("ACARROWINTEGRAL", 18), ("ACARROWNONE", 19),
            ("ACARROWUSERDEFINED", 20), ("ACDIMLSCIENTIFIC", 1), ("ACDIMLDECIMAL", 2),
            ("ACDIMLENGINEERING", 3), ("ACDIMLARCHITECTURAL", 4), ("ACDIMLFRACTIONAL", 5),
            ("ACDIMLWINDOWSDESKTOP", 6), ("ACDEGREES", 0), ("ACDEGREEMINUTESECONDS", 1),
            ("ACGRADS", 2), ("ACRADIANS", 3), ("ACSIMPLEMESH", 0), ("ACQUADSURFACEMESH", 5),
            ("ACCUBICSURFACEMESH", 6), ("ACBEZIERSURFACEMESH", 8), ("ACSIMPLEPOLY", 0),
            ("ACFITCURVEPOLY", 1), ("ACQUADSPLINEPOLY", 2), ("ACCUBICSPLINEPOLY", 3),
            ("ACNATIVE", 64), ("ACTABLETOPTOBOTTOM", 0), ("ACTABLEBOTTOMTOTOP", 1),
            ("ACTITLEROW", 2), ("ACHEADERROW", 4), ("ACDATAROW", 1), ("ACTABLESELECTWINDOW", 1),
            ("ACTABLESELECTCROSSING", 2), ("ACMIDDLECENTER", 5), ("ACTOPLEFT", 1),
            ("ACBOTTOMRIGHT", 9), ("ACMIDDLELEFT", 4), ("ACTOPCENTER", 2), ("ACTOPRIGHT", 3),
            ("ACMIDDLERIGHT", 6), ("ACBOTTOMLEFT", 7), ("ACBOTTOMCENTER", 8), ("ACPREFERENCECLASSIC", 0),
            ("ACPREFERENCECUSTOM", 1), ("ACNORM", 1), ("ACDISPLAY", 0), ("ACEXTENTS", 1),
            ("ACLIMITS", 2), ("ACVIEW", 3), ("ACWINDOW", 4), ("ACLAYOUT", 5), ("ACON", 1),
            ("ACOFF", 0), ("ACTRUECOLOR", 0), ("ACCOLORMETHODBYLAYER", 192),
            ("ACCOLORMETHODBYBLOCK", 193), ("ACCOLORMETHODBYRGB", 194), ("ACCOLORMETHODBYACI", 195),
            ("ACCOLORMETHODFOREGROUND", 197), ("ACPOLYLINELIGHT", 24), ("ACOPQMONOCHROME", 0),
            ("ACKEYBOARDRUNNINGOBJSNAP", 0), ("ACZOOMSCALEDABSOLUTE", 0),
            ("ACZOOMSCALEDRELATIVE", 1), ("ACZOOMSCALEDRELATIVEPSPACE", 2),
    ] {
        env.set_local(lisp_core::Symbol::new(name), Value::Int(n));
    }

    // Explicitly bind standard VLA-* / VLA-GET-* / VLA-PUT-* subrs so `(type vla-mirror)`,
    // `(boundp 'vla-copy)`, and `(vl-catch-all-apply 'vla-move ...)` all resolve as SUBRs.
    for (prop, get_name, put_name) in [
        ("MODELSPACE", "VLA-GET-MODELSPACE", "VLA-PUT-MODELSPACE"),
        ("PAPERSPACE", "VLA-GET-PAPERSPACE", "VLA-PUT-PAPERSPACE"),
        ("LAYERS", "VLA-GET-LAYERS", "VLA-PUT-LAYERS"),
        ("BLOCKS", "VLA-GET-BLOCKS", "VLA-PUT-BLOCKS"),
        ("LAYOUTS", "VLA-GET-LAYOUTS", "VLA-PUT-LAYOUTS"),
        ("LINETYPES", "VLA-GET-LINETYPES", "VLA-PUT-LINETYPES"),
        ("PLOTTABLE", "VLA-GET-PLOTTABLE", "VLA-PUT-PLOTTABLE"),
        ("DESCRIPTION", "VLA-GET-DESCRIPTION", "VLA-PUT-DESCRIPTION"),
        ("LINEWEIGHT", "VLA-GET-LINEWEIGHT", "VLA-PUT-LINEWEIGHT"),
        ("TABORDER", "VLA-GET-TABORDER", "VLA-PUT-TABORDER"),
        ("BLOCK", "VLA-GET-BLOCK", "VLA-PUT-BLOCK"),
        ("GROUPS", "VLA-GET-GROUPS", "VLA-PUT-GROUPS"),
        ("MODELTYPE", "VLA-GET-MODELTYPE", "VLA-PUT-MODELTYPE"),
        ("PLOTROTATION", "VLA-GET-PLOTROTATION", "VLA-PUT-PLOTROTATION"),
        ("PLOTTYPE", "VLA-GET-PLOTTYPE", "VLA-PUT-PLOTTYPE"),
        ("CENTERPLOT", "VLA-GET-CENTERPLOT", "VLA-PUT-CENTERPLOT"),
        ("CONFIGNAME", "VLA-GET-CONFIGNAME", "VLA-PUT-CONFIGNAME"),
        ("CANONICALMEDIANAME", "VLA-GET-CANONICALMEDIANAME", "VLA-PUT-CANONICALMEDIANAME"),
        ("PLOTORIGIN", "VLA-GET-PLOTORIGIN", "VLA-PUT-PLOTORIGIN"),
        ("STYLESHEET", "VLA-GET-STYLESHEET", "VLA-PUT-STYLESHEET"),
        ("PAPERUNITS", "VLA-GET-PAPERUNITS", "VLA-PUT-PAPERUNITS"),
        ("UTILITY", "VLA-GET-UTILITY", "VLA-PUT-UTILITY"),
        ("APPLICATION", "VLA-GET-APPLICATION", "VLA-PUT-APPLICATION"),
        ("DOCUMENT", "VLA-GET-DOCUMENT", "VLA-PUT-DOCUMENT"),
        ("ACTIVELAYER", "VLA-GET-ACTIVELAYER", "VLA-PUT-ACTIVELAYER"),
        ("ACTIVESPACE", "VLA-GET-ACTIVESPACE", "VLA-PUT-ACTIVESPACE"),
        ("MSPACE", "VLA-GET-MSPACE", "VLA-PUT-MSPACE"),
        ("TEXTSTYLES", "VLA-GET-TEXTSTYLES", "VLA-PUT-TEXTSTYLES"),
        ("NAME", "VLA-GET-NAME", "VLA-PUT-NAME"),
        ("FULLNAME", "VLA-GET-FULLNAME", "VLA-PUT-FULLNAME"),
        ("VERSION", "VLA-GET-VERSION", "VLA-PUT-VERSION"),
        ("COUNT", "VLA-GET-COUNT", "VLA-PUT-COUNT"),
        ("OBJECTNAME", "VLA-GET-OBJECTNAME", "VLA-PUT-OBJECTNAME"),
        ("ENTITYNAME", "VLA-GET-ENTITYNAME", "VLA-PUT-ENTITYNAME"),
        ("HANDLE", "VLA-GET-HANDLE", "VLA-PUT-HANDLE"),
        ("LAYER", "VLA-GET-LAYER", "VLA-PUT-LAYER"),
        ("COLOR", "VLA-GET-COLOR", "VLA-PUT-COLOR"),
        ("TRUECOLOR", "VLA-GET-TRUECOLOR", "VLA-PUT-TRUECOLOR"),
        ("RED", "VLA-GET-RED", "VLA-PUT-RED"),
        ("GREEN", "VLA-GET-GREEN", "VLA-PUT-GREEN"),
        ("BLUE", "VLA-GET-BLUE", "VLA-PUT-BLUE"),
        ("COLORINDEX", "VLA-GET-COLORINDEX", "VLA-PUT-COLORINDEX"),
        ("COLORMETHOD", "VLA-GET-COLORMETHOD", "VLA-PUT-COLORMETHOD"),
        ("ENTITYCOLOR", "VLA-GET-ENTITYCOLOR", "VLA-PUT-ENTITYCOLOR"),
        ("COLORNAME", "VLA-GET-COLORNAME", "VLA-PUT-COLORNAME"),
        ("BOOKNAME", "VLA-GET-BOOKNAME", "VLA-PUT-BOOKNAME"),
        ("LINETYPE", "VLA-GET-LINETYPE", "VLA-PUT-LINETYPE"),
        ("TEXTSTRING", "VLA-GET-TEXTSTRING", "VLA-PUT-TEXTSTRING"),
        ("CONTENTTYPE", "VLA-GET-CONTENTTYPE", "VLA-PUT-CONTENTTYPE"),
        ("CONTENTBLOCKNAME", "VLA-GET-CONTENTBLOCKNAME", "VLA-PUT-CONTENTBLOCKNAME"),
        ("OBJECTID", "VLA-GET-OBJECTID", "VLA-PUT-OBJECTID"),
        ("OBJECTID32", "VLA-GET-OBJECTID32", "VLA-PUT-OBJECTID32"),
        ("HEIGHT", "VLA-GET-HEIGHT", "VLA-PUT-HEIGHT"),
        ("ROTATION", "VLA-GET-ROTATION", "VLA-PUT-ROTATION"),
        ("STYLENAME", "VLA-GET-STYLENAME", "VLA-PUT-STYLENAME"),
        ("TEXTOVERRIDE", "VLA-GET-TEXTOVERRIDE", "VLA-PUT-TEXTOVERRIDE"),
        ("TEXTROTATION", "VLA-GET-TEXTROTATION", "VLA-PUT-TEXTROTATION"),
        ("MEASUREMENT", "VLA-GET-MEASUREMENT", "VLA-PUT-MEASUREMENT"),
        ("EXTLINE1POINT", "VLA-GET-EXTLINE1POINT", "VLA-PUT-EXTLINE1POINT"),
        ("EXTLINE2POINT", "VLA-GET-EXTLINE2POINT", "VLA-PUT-EXTLINE2POINT"),
        ("INSERTIONPOINT", "VLA-GET-INSERTIONPOINT", "VLA-PUT-INSERTIONPOINT"),
        ("TEXTALIGNMENTPOINT", "VLA-GET-TEXTALIGNMENTPOINT", "VLA-PUT-TEXTALIGNMENTPOINT"),
        ("ALIGNMENT", "VLA-GET-ALIGNMENT", "VLA-PUT-ALIGNMENT"),
        ("ATTACHMENTPOINT", "VLA-GET-ATTACHMENTPOINT", "VLA-PUT-ATTACHMENTPOINT"),
        ("BACKGROUNDFILL", "VLA-GET-BACKGROUNDFILL", "VLA-PUT-BACKGROUNDFILL"),
        ("WIDTH", "VLA-GET-WIDTH", "VLA-PUT-WIDTH"),
        ("OBLIQUEANGLE", "VLA-GET-OBLIQUEANGLE", "VLA-PUT-OBLIQUEANGLE"),
        ("FONTFILE", "VLA-GET-FONTFILE", "VLA-PUT-FONTFILE"),
        ("BIGFONTFILE", "VLA-GET-BIGFONTFILE", "VLA-PUT-BIGFONTFILE"),
        ("STARTPOINT", "VLA-GET-STARTPOINT", "VLA-PUT-STARTPOINT"),
        ("ENDPOINT", "VLA-GET-ENDPOINT", "VLA-PUT-ENDPOINT"),
        ("CENTER", "VLA-GET-CENTER", "VLA-PUT-CENTER"),
        ("RADIUS", "VLA-GET-RADIUS", "VLA-PUT-RADIUS"),
        ("DIAMETER", "VLA-GET-DIAMETER", "VLA-PUT-DIAMETER"),
        ("CIRCUMFERENCE", "VLA-GET-CIRCUMFERENCE", "VLA-PUT-CIRCUMFERENCE"),
        ("STARTANGLE", "VLA-GET-STARTANGLE", "VLA-PUT-STARTANGLE"),
        ("ENDANGLE", "VLA-GET-ENDANGLE", "VLA-PUT-ENDANGLE"),
        ("TOTALANGLE", "VLA-GET-TOTALANGLE", "VLA-PUT-TOTALANGLE"),
        ("ARCLENGTH", "VLA-GET-ARCLENGTH", "VLA-PUT-ARCLENGTH"),
        ("LENGTH", "VLA-GET-LENGTH", "VLA-PUT-LENGTH"),
        ("AREA", "VLA-GET-AREA", "VLA-PUT-AREA"),
        ("CLOSED", "VLA-GET-CLOSED", "VLA-PUT-CLOSED"),
        ("ELEVATION", "VLA-GET-ELEVATION", "VLA-PUT-ELEVATION"),
        ("COORDINATES", "VLA-GET-COORDINATES", "VLA-PUT-COORDINATES"),
        ("XSCALEFACTOR", "VLA-GET-XSCALEFACTOR", "VLA-PUT-XSCALEFACTOR"),
        ("YSCALEFACTOR", "VLA-GET-YSCALEFACTOR", "VLA-PUT-YSCALEFACTOR"),
        ("ZSCALEFACTOR", "VLA-GET-ZSCALEFACTOR", "VLA-PUT-ZSCALEFACTOR"),
        ("FREEZE", "VLA-GET-FREEZE", "VLA-PUT-FREEZE"),
        ("LOCK", "VLA-GET-LOCK", "VLA-PUT-LOCK"),
        ("LAYERON", "VLA-GET-LAYERON", "VLA-PUT-LAYERON"),
        ("SUMMARYINFO", "VLA-GET-SUMMARYINFO", "VLA-PUT-SUMMARYINFO"),
        ("TITLE", "VLA-GET-TITLE", "VLA-PUT-TITLE"),
        ("SUBJECT", "VLA-GET-SUBJECT", "VLA-PUT-SUBJECT"),
        ("AUTHOR", "VLA-GET-AUTHOR", "VLA-PUT-AUTHOR"),
        ("KEYWORDS", "VLA-GET-KEYWORDS", "VLA-PUT-KEYWORDS"),
        ("COMMENTS", "VLA-GET-COMMENTS", "VLA-PUT-COMMENTS"),
        ("LASTSAVEDBY", "VLA-GET-LASTSAVEDBY", "VLA-PUT-LASTSAVEDBY"),
        ("REVISIONNUMBER", "VLA-GET-REVISIONNUMBER", "VLA-PUT-REVISIONNUMBER"),
        ("HYPERLINKBASE", "VLA-GET-HYPERLINKBASE", "VLA-PUT-HYPERLINKBASE"),
    ] {
        let b_get = bridge.clone();
        env.def_subr(get_name, move |args, _| {
            if args.len() != 1 {
                return Err(LispError::WrongArgCount {
                    expected: "1 (vla-object)",
                    actual: args.len(),
                });
            }
            let handle = match &args[0] {
                Value::VlaObject(h) | Value::Ename(h) => *h,
                other => {
                    return Err(LispError::TypeError {
                        expected: "vla-object",
                        actual: other.to_string(),
                    })
                }
            };
            let _scope = crate::activex::ScopeGuard::for_bridge(&b_get);
            let mut br = b_get.lock().unwrap_or_else(|e| e.into_inner());
            crate::activex::vlax_get_property(&mut *br, handle, prop)
        });

        let b_put = bridge.clone();
        env.def_subr(put_name, move |args, _| {
            if args.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (vla-object new-value)",
                    actual: args.len(),
                });
            }
            let handle = match &args[0] {
                Value::VlaObject(h) | Value::Ename(h) => *h,
                other => {
                    return Err(LispError::TypeError {
                        expected: "vla-object",
                        actual: other.to_string(),
                    })
                }
            };
            let _scope = crate::activex::ScopeGuard::for_bridge(&b_put);
            let mut br = b_put.lock().unwrap_or_else(|e| e.into_inner());
            crate::activex::vlax_put_property(&mut *br, handle, prop, &args[1])
        });
    }

    for (method, fn_name) in [
        ("DELETE", "VLA-DELETE"),
        ("ERASE", "VLA-ERASE"),
        ("COPY", "VLA-COPY"),
        ("EXPLODE", "VLA-EXPLODE"),
        ("MOVE", "VLA-MOVE"),
        ("ROTATE", "VLA-ROTATE"),
        ("SCALEENTITY", "VLA-SCALEENTITY"),
        ("MIRROR", "VLA-MIRROR"),
        ("TRANSFORMBY", "VLA-TRANSFORMBY"),
        ("GETBOUNDINGBOX", "VLA-GETBOUNDINGBOX"),
        ("GETPAPERSIZE", "VLA-GETPAPERSIZE"),
        ("GETPAPERMARGINS", "VLA-GETPAPERMARGINS"),
        ("UPDATE", "VLA-UPDATE"),
        ("HIGHLIGHT", "VLA-HIGHLIGHT"),
        ("REGEN", "VLA-REGEN"),
        ("ITEM", "VLA-ITEM"),
        ("ADD", "VLA-ADD"),
        ("GETBLOCKATTRIBUTEVALUE", "VLA-GETBLOCKATTRIBUTEVALUE"),
        ("GETBLOCKATTRIBUTEVALUE32", "VLA-GETBLOCKATTRIBUTEVALUE32"),
        ("SETBLOCKATTRIBUTEVALUE", "VLA-SETBLOCKATTRIBUTEVALUE"),
        ("SETBLOCKATTRIBUTEVALUE32", "VLA-SETBLOCKATTRIBUTEVALUE32"),
        ("COPYFROM", "VLA-COPYFROM"),
        ("COPYOBJECTS", "VLA-COPYOBJECTS"),
        ("APPENDITEMS", "VLA-APPENDITEMS"),
        ("SAVEAS", "VLA-SAVEAS"),
        ("ADDLINE", "VLA-ADDLINE"),
        ("ADDCIRCLE", "VLA-ADDCIRCLE"),
        ("ADDARC", "VLA-ADDARC"),
        ("ADDTEXT", "VLA-ADDTEXT"),
        ("ADDMTEXT", "VLA-ADDMTEXT"),
        ("ADDPOINT", "VLA-ADDPOINT"),
        ("ADDDIMALIGNED", "VLA-ADDDIMALIGNED"),
        ("ADDDIMARC", "VLA-ADDDIMARC"),
        ("ADDDIMROTATED", "VLA-ADDDIMROTATED"),
        ("ADDLIGHTWEIGHTPOLYLINE", "VLA-ADDLIGHTWEIGHTPOLYLINE"),
        ("INSERTBLOCK", "VLA-INSERTBLOCK"),
        ("NUMCUSTOMINFO", "VLA-NUMCUSTOMINFO"),
        ("GETCUSTOMBYKEY", "VLA-GETCUSTOMBYKEY"),
        ("GETCUSTOMBYINDEX", "VLA-GETCUSTOMBYINDEX"),
        ("SETCUSTOMBYKEY", "VLA-SETCUSTOMBYKEY"),
        ("SETCUSTOMBYINDEX", "VLA-SETCUSTOMBYINDEX"),
        ("ADDCUSTOMINFO", "VLA-ADDCUSTOMINFO"),
        ("REMOVECUSTOMBYKEY", "VLA-REMOVECUSTOMBYKEY"),
        ("GETINTERFACEOBJECT", "VLA-GETINTERFACEOBJECT"),
        ("SETRGB", "VLA-SETRGB"),
        ("SETNAMES", "VLA-SETNAMES"),
        ("SETCOLORBOOKCOLOR", "VLA-SETCOLORBOOKCOLOR"),
        ("GETXDATA", "VLA-GETXDATA"),
        ("SETXDATA", "VLA-SETXDATA"),
    ] {
        let b_meth = bridge.clone();
        env.def_subr(fn_name, move |args, env_rc| {
            if args.is_empty() {
                return Err(LispError::WrongArgCount {
                    expected: "at least 1 (vla-object [args...])",
                    actual: 0,
                });
            }
            let handle = match &args[0] {
                Value::VlaObject(h) | Value::Ename(h) => *h,
                other => {
                    return Err(LispError::TypeError {
                        expected: "vla-object",
                        actual: other.to_string(),
                    })
                }
            };
            let _scope = crate::activex::ScopeGuard::for_bridge(&b_meth);
            let mut br = b_meth.lock().unwrap_or_else(|e| e.into_inner());
            crate::activex::vlax_invoke_method(&mut *br, handle, method, &args[1..], env_rc)
        });
    }

    // ── 9. Curve Functions: (vlax-curve-*) ─────────────────────────────────────

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETSTARTPOINT", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (curve-obj)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if matches!(info.geometry, crate::curve::CurveGeometry::XLine { .. }) {
            return Ok(Value::Nil);
        }
        let pt = crate::curve::curve_start_point(&info);
        Ok(Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])]))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETENDPOINT", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (curve-obj)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if matches!(
            info.geometry,
            crate::curve::CurveGeometry::Ray { .. } | crate::curve::CurveGeometry::XLine { .. }
        ) {
            return Ok(Value::Nil);
        }
        let pt = crate::curve::curve_end_point(&info);
        Ok(Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])]))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETSTARTPARAM", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (curve-obj)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if matches!(info.geometry, crate::curve::CurveGeometry::XLine { .. }) {
            return Ok(Value::Nil);
        }
        Ok(Value::Real(crate::curve::curve_start_param(&info)))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETENDPARAM", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (curve-obj)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if matches!(
            info.geometry,
            crate::curve::CurveGeometry::Ray { .. } | crate::curve::CurveGeometry::XLine { .. }
        ) {
            return Ok(Value::Nil);
        }
        Ok(Value::Real(crate::curve::curve_end_param(&info)))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETPOINTATPARAM", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (curve-obj param)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let param = match &args[1] {
            Value::Real(r) => *r,
            Value::Int(n) => *n as f64,
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if !crate::curve::curve_param_in_range(&info, param, true) {
            return Ok(Value::Nil);
        }
        let pt = crate::curve::curve_point_at_param(&info, param);
        Ok(Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])]))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETFIRSTDERIV", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (curve-obj param)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let param = match &args[1] {
            Value::Real(r) => *r,
            Value::Int(n) => *n as f64,
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        let is_line = matches!(info.geometry, crate::curve::CurveGeometry::Line { .. });
        if !is_line && !crate::curve::curve_param_in_range(&info, param, true) {
            return Ok(Value::Nil);
        }
        let deriv = crate::curve::curve_first_deriv(&info, param);
        Ok(Value::from_slice(&[Value::Real(deriv[0]), Value::Real(deriv[1]), Value::Real(deriv[2])]))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETPOINTATDIST", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (curve-obj dist)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let dist = match &args[1] {
            Value::Real(r) => *r,
            Value::Int(n) => *n as f64,
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if !crate::curve::curve_dist_in_range(&info, dist) {
            return Ok(Value::Nil);
        }
        let pt = crate::curve::curve_point_at_dist(&info, dist);
        Ok(Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])]))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETDISTATPARAM", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (curve-obj param)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let param = match &args[1] {
            Value::Real(r) => *r,
            Value::Int(n) => *n as f64,
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if !crate::curve::curve_param_in_range(&info, param, false) {
            return Ok(Value::Nil);
        }
        Ok(Value::Real(crate::curve::curve_dist_at_param(&info, param)))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETPARAMATDIST", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (curve-obj dist)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let dist = match &args[1] {
            Value::Real(r) => *r,
            Value::Int(n) => *n as f64,
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if !crate::curve::curve_dist_in_range(&info, dist) {
            return Ok(Value::Nil);
        }
        Ok(Value::Real(crate::curve::curve_param_at_dist(&info, dist)))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETCLOSESTPOINTTO", move |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "2 or 3 (curve-obj point [extend])", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let pt = parse_point(&args[1]).ok_or_else(|| LispError::TypeError { expected: "point list", actual: args[1].to_string() })?;
        let extend = args.get(2).is_some_and(|v| v.is_truthy());
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        let closest = crate::curve::curve_closest_point_to_ext(&info, pt, extend);
        Ok(Value::from_slice(&[Value::Real(closest[0]), Value::Real(closest[1]), Value::Real(closest[2])]))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETCLOSESTPOINTTOPROJECTION", move |args, _| {
        if args.len() < 3 || args.len() > 4 {
            return Err(LispError::WrongArgCount { expected: "3 or 4 (curve-obj point normal [extend])", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let pt = parse_point(&args[1]).ok_or_else(|| LispError::TypeError { expected: "point list", actual: args[1].to_string() })?;
        let dir = parse_point(&args[2]).ok_or_else(|| LispError::TypeError { expected: "point list", actual: args[2].to_string() })?;
        let extend = args.get(3).is_some_and(|v| v.is_truthy());
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        Ok(match crate::curve::curve_closest_point_to_projection(&info, pt, dir, extend) {
            Some(p) => Value::from_slice(&[Value::Real(p[0]), Value::Real(p[1]), Value::Real(p[2])]),
            None => Value::Nil,
        })
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-ISCLOSED", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (curve-obj)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        Ok(if info.is_closed { Value::T } else { Value::Nil })
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETPARAMATPOINT", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (curve-obj point)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let pt = parse_point(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "point list",
            actual: args[1].to_string(),
        })?;
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        match crate::curve::curve_param_at_point(&info, pt) {
            Some(p) => Ok(Value::Real(p)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETDISTATPOINT", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (curve-obj point)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let pt = parse_point(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "point list",
            actual: args[1].to_string(),
        })?;
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        match crate::curve::curve_dist_at_point(&info, pt) {
            Some(d) => Ok(Value::Real(d)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETAREA", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (curve-obj)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        if matches!(
            info.geometry,
            crate::curve::CurveGeometry::Ray { .. } | crate::curve::CurveGeometry::XLine { .. }
        ) {
            return Ok(Value::Nil);
        }
        Ok(Value::Real(crate::curve::curve_area(&info)))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-GETSECONDDERIV", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (curve-obj param)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let param = match &args[1] {
            Value::Real(r) => *r,
            Value::Int(n) => *n as f64,
            other => return Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        let is_line = matches!(info.geometry, crate::curve::CurveGeometry::Line { .. });
        if !is_line && !crate::curve::curve_param_in_range(&info, param, true) {
            return Ok(Value::Nil);
        }
        let deriv = crate::curve::curve_second_deriv(&info, param);
        Ok(Value::from_slice(&[Value::Real(deriv[0]), Value::Real(deriv[1]), Value::Real(deriv[2])]))
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-ISPLANAR", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (curve-obj)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        Ok(if crate::curve::curve_is_planar(&info) { Value::T } else { Value::Nil })
    });

    let b = bridge.clone();
    env.def_subr("VLAX-CURVE-ISPERIODIC", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (curve-obj)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::Ename(h) | Value::VlaObject(h) => *h,
            other => return Err(LispError::TypeError { expected: "curve ename/vla-object", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let info = curve_info(&*br, handle)?;
        Ok(if crate::curve::curve_is_periodic(&info) { Value::T } else { Value::Nil })
    });

    // ── 10. Root Application and Undo Markers: (vlax-get-acad-object, vla-*) ───

    let b = bridge.clone();
    env.def_subr("VLAX-GET-ACAD-OBJECT", move |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        crate::activex::mark_vla_alive(crate::activex::VLA_APP);
        Ok(Value::VlaObject(crate::activex::VLA_APP))
    });

    let b = bridge.clone();
    env.def_subr("VLA-GET-ACTIVEDOCUMENT", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (acad-obj)", actual: args.len() });
        }
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        crate::activex::mark_vla_alive(crate::activex::VLA_DOC);
        Ok(Value::VlaObject(crate::activex::VLA_DOC))
    });

    let b = bridge.clone();
    env.def_subr("VLA-STARTUNDOMARK", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (doc-obj)", actual: args.len() });
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.start_undo_mark().map_err(LispError::Cad)?;
        Ok(Value::Nil)
    });

    let b = bridge.clone();
    env.def_subr("VLA-ENDUNDOMARK", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (doc-obj)", actual: args.len() });
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.end_undo_mark().map_err(LispError::Cad)?;
        Ok(Value::Nil)
    });

    // ── 11. Coordinate Transforms, Menu/DIESEL & Transient Graphics ────────────

    let b = bridge.clone();
    env.def_subr("TRANS", move |args, _| {
        if args.len() < 3 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "3 or 4 (pt from to [disp])",
                actual: args.len(),
            });
        }
        let pt = parse_point(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "point or displacement vector",
            actual: args[0].to_string(),
        })?;
        let is_disp = args.get(3).is_some_and(|v| match v {
            Value::Nil => false,
            Value::Int(0) => false,
            _ => true,
        });

        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let from_cs = resolve_coord_frame(&args[1], &*br)?;
        let to_cs = resolve_coord_frame(&args[2], &*br)?;
        let world = frame_to_wcs(&from_cs, pt, is_disp);
        let out = wcs_to_frame(&to_cs, world, is_disp);
        Ok(Value::from_slice(&[
            Value::Real(out[0]),
            Value::Real(out[1]),
            Value::Real(out[2]),
        ]))
    });

    let b = bridge.clone();
    env.def_subr("MENUCMD", move |args, env| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (string)",
                actual: args.len(),
            });
        }
        let cmd = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        // `M=` gives a string back; the other menu sections have nothing to load here.
        let text = cmd.trim();
        let Some(expression) = text.strip_prefix("M=").or_else(|| text.strip_prefix("m=")) else {
            return Ok(Value::Str(String::new()));
        };
        Ok(Value::Str(crate::diesel::evaluate(expression, &mut DieselLisp { bridge: &b, env })))
    });

    let b = bridge.clone();
    env.def_subr("REDRAW", move |args, _| {
        if args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "0, 1, or 2 ([ename [mode]])",
                actual: args.len(),
            });
        }
        let ename = match args.first() {
            None | Some(Value::Nil) => None,
            Some(Value::Ename(h)) => Some(*h),
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "ename or nil",
                    actual: other.to_string(),
                })
            }
        };
        let mode = match args.get(1) {
            None | Some(Value::Nil) => None,
            Some(Value::Int(n)) => Some(*n as i32),
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "integer mode",
                    actual: other.to_string(),
                })
            }
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.redraw(ename, mode).map_err(LispError::Cad)?;
        Ok(Value::Nil)
    });

    let b = bridge.clone();
    env.def_subr("GRDRAW", move |args, _| {
        if args.len() < 3 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "3 or 4 (from to color [highlight])",
                actual: args.len(),
            });
        }
        let from = parse_point(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "from point",
            actual: args[0].to_string(),
        })?;
        let to = parse_point(&args[1]).ok_or_else(|| LispError::TypeError {
            expected: "to point",
            actual: args[1].to_string(),
        })?;
        let color = match &args[2] {
            Value::Int(n) => *n as i32,
            Value::Real(r) => *r as i32,
            other => {
                return Err(LispError::TypeError {
                    expected: "integer color",
                    actual: other.to_string(),
                })
            }
        };
        let highlight = match args.get(3) {
            Some(Value::Int(n)) => *n as i32,
            Some(Value::Real(r)) => *r as i32,
            _ => 0,
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.gr_draw(from, to, color, highlight).map_err(LispError::Cad)?;
        Ok(Value::Nil)
    });

    let b = bridge.clone();
    env.def_subr("GRVECS", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (vlist [trans])",
                actual: args.len(),
            });
        }
        let vlist = match &args[0] {
            Value::Nil => return Ok(Value::Nil),
            v => v.to_vec().ok_or_else(|| LispError::TypeError {
                expected: "vector list",
                actual: v.to_string(),
            })?,
        };
        let matrix = if let Some(mat_val) = args.get(1) {
            if mat_val.is_nil() {
                None
            } else {
                Some(parse_4x4_matrix(mat_val)?)
            }
        } else {
            None
        };

        let mut color: i32 = 7;
        let mut idx = 0;
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        while idx < vlist.len() {
            match &vlist[idx] {
                Value::Int(c) => {
                    color = *c as i32;
                    idx += 1;
                }
                Value::Real(c) => {
                    color = *c as i32;
                    idx += 1;
                }
                _ => {
                    if idx + 1 >= vlist.len() {
                        break;
                    }
                    let mut p1 = parse_point(&vlist[idx]).ok_or_else(|| LispError::TypeError {
                        expected: "vector start point",
                        actual: vlist[idx].to_string(),
                    })?;
                    let mut p2 = parse_point(&vlist[idx + 1]).ok_or_else(|| LispError::TypeError {
                        expected: "vector end point",
                        actual: vlist[idx + 1].to_string(),
                    })?;
                    if let Some(m) = &matrix {
                        p1 = apply_4x4_matrix(m, p1);
                        p2 = apply_4x4_matrix(m, p2);
                    }
                    br.gr_draw(p1, p2, color, 0).map_err(LispError::Cad)?;
                    idx += 2;
                }
            }
        }
        Ok(Value::Nil)
    });

    let b = bridge.clone();
    env.def_subr("GRREAD", move |args, _| {
        if args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "0 to 3 ([track [allkeys [curtype]]])",
                actual: args.len(),
            });
        }
        let track = args.first().is_some_and(|v| v.is_truthy());
        let all_keys = match args.get(1) {
            Some(Value::Int(n)) => *n as i32,
            _ => 0,
        };
        let cur_type = match args.get(2) {
            Some(Value::Int(n)) => *n as i32,
            _ => 0,
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.gr_read(track, all_keys, cur_type).map_err(LispError::Cad)? {
            Some(crate::bridge::GrReadEvent::Key(code)) => {
                Ok(Value::from_slice(&[Value::Int(2), Value::Int(code)]))
            }
            Some(crate::bridge::GrReadEvent::PointClick(pt)) => Ok(Value::from_slice(&[
                Value::Int(3),
                Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])]),
            ])),
            Some(crate::bridge::GrReadEvent::CursorMove(pt)) => Ok(Value::from_slice(&[
                Value::Int(5),
                Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])]),
            ])),
            Some(crate::bridge::GrReadEvent::RightClick(pt)) => Ok(Value::from_slice(&[
                Value::Int(11),
                Value::from_slice(&[Value::Real(pt[0]), Value::Real(pt[1]), Value::Real(pt[2])]),
            ])),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("VLAX-ERASED-P", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (vla-object)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::VlaObject(h) | Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "vla-object", actual: other.to_string() }),
        };
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(if crate::activex::is_vla_erased(&*br, handle) { Value::T } else { Value::Nil })
    });

    let b = bridge.clone();
    env.def_subr("VLAX-RELEASE-OBJECT", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (vla-object)", actual: args.len() });
        }
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        match &args[0] {
            Value::VlaObject(h) => {
                crate::activex::mark_vla_released(*h);
                Ok(Value::Nil)
            }
            other => Err(LispError::TypeError { expected: "vla-object", actual: other.to_string() }),
        }
    });

    let b = bridge.clone();
    env.def_subr("VLAX-OBJECT-RELEASED-P", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (vla-object)", actual: args.len() });
        }
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        match &args[0] {
            Value::VlaObject(h) => Ok(if crate::activex::is_vla_released(*h) { Value::T } else { Value::Nil }),
            other => Err(LispError::TypeError { expected: "vla-object", actual: other.to_string() }),
        }
    });

    let b = bridge.clone();
    env.def_subr("VLAX-WRITE-ENABLED-P", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (vla-object)", actual: args.len() });
        }
        let handle = match &args[0] {
            Value::VlaObject(h) | Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "vla-object", actual: other.to_string() }),
        };
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(if crate::activex::is_vla_write_enabled(&*br, handle) { Value::T } else { Value::Nil })
    });

    env.def_subr("VLAX-TMATRIX", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (4x4-list)", actual: args.len() });
        }
        let mat = parse_4x4_matrix(&args[0])?;
        let mut flat = Vec::with_capacity(16);
        for row in &mat {
            for &cell in row {
                flat.push(Value::Real(cell));
            }
        }
        let arr = Value::SafeArray(std::rc::Rc::new(lisp_core::SafeArray {
            vt: 5,
            bounds: vec![(0, 3), (0, 3)],
            items: std::cell::RefCell::new(flat),
        }));
        Ok(Value::Variant(std::rc::Rc::new(lisp_core::Variant {
            vt: 8197,
            value: arr,
        })))
    });

    // ── 12. Textbox, File Dialog, Registry, Express Helpers & Dictionaries ─────

    let b = bridge.clone();
    env.def_subr("TEXTBOX", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (text-elist)", actual: args.len() });
        }
        let records = lisp_to_dxf(&args[0])?;
        if let Some((min, max)) = {
            let br = b.lock().unwrap_or_else(|e| e.into_inner());
            br.text_box(&records)
        } {
            let min_pt = Value::from_slice(&[Value::Real(min[0]), Value::Real(min[1]), Value::Real(min[2])]);
            let max_pt = Value::from_slice(&[Value::Real(max[0]), Value::Real(max[1]), Value::Real(max[2])]);
            return Ok(Value::from_slice(&[min_pt, max_pt]));
        }
        let text = records
            .iter()
            .find(|(c, _)| *c == 1)
            .and_then(|(_, v)| match v {
                DxfValue::Str(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let default_h = {
            let br = b.lock().unwrap_or_else(|e| e.into_inner());
            match br.get_var("TEXTSIZE") {
                Ok(DxfValue::Real(r)) if r > 0.0 => r,
                Ok(DxfValue::Int(n)) if n > 0 => n as f64,
                _ => 2.5,
            }
        };
        let height = records
            .iter()
            .find(|(c, _)| *c == 40)
            .and_then(|(_, v)| match v {
                DxfValue::Real(r) if *r > 0.0 => Some(*r),
                DxfValue::Int(n) if *n > 0 => Some(*n as f64),
                _ => None,
            })
            .unwrap_or(default_h);
        let width_factor = records
            .iter()
            .find(|(c, _)| *c == 41)
            .and_then(|(_, v)| match v {
                DxfValue::Real(r) if *r > 0.0 => Some(*r),
                DxfValue::Int(n) if *n > 0 => Some(*n as f64),
                _ => None,
            })
            .unwrap_or(1.0);
        let char_count = text.chars().count() as f64;
        let width = char_count * height * 0.65 * width_factor;
        let box_height = if text.is_empty() { 0.0 } else { height };
        let min_pt = Value::from_slice(&[Value::Real(0.0), Value::Real(0.0), Value::Real(0.0)]);
        let max_pt = Value::from_slice(&[Value::Real(width), Value::Real(box_height), Value::Real(0.0)]);
        Ok(Value::from_slice(&[min_pt, max_pt]))
    });

    let b = bridge.clone();
    env.def_subr("GETFILED", move |args, _| {
        if args.len() != 4 {
            return Err(LispError::WrongArgCount {
                expected: "4 (title default ext flags)",
                actual: args.len(),
            });
        }
        let title = match &args[0] {
            Value::Str(s) => s.as_str(),
            Value::Nil => "",
            other => return Err(LispError::TypeError { expected: "title string", actual: other.to_string() }),
        };
        let default = match &args[1] {
            Value::Str(s) => s.as_str(),
            Value::Nil => "",
            other => return Err(LispError::TypeError { expected: "default path string", actual: other.to_string() }),
        };
        let ext = match &args[2] {
            Value::Str(s) => s.as_str(),
            Value::Nil => "",
            other => return Err(LispError::TypeError { expected: "extension string", actual: other.to_string() }),
        };
        let flags = match &args[3] {
            Value::Int(n) => *n as i32,
            other => return Err(LispError::TypeError { expected: "integer flags", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.get_filed(title, default, ext, flags).map_err(LispError::Cad)? {
            Some(path) => Ok(Value::Str(path)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("VL-REGISTRY-READ", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (reg-key [val-name])",
                actual: args.len(),
            });
        }
        let key = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "registry key string", actual: other.to_string() }),
        };
        let val_name = match args.get(1) {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) => Some(s.as_str()),
            Some(other) => return Err(LispError::TypeError { expected: "value name string", actual: other.to_string() }),
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.registry_read(key, val_name) {
            Some(DxfValue::Str(s)) => Ok(Value::Str(s)),
            Some(DxfValue::Int(n)) => Ok(Value::Int(n)),
            Some(DxfValue::Real(r)) => Ok(Value::Real(r)),
            _ => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("VL-REGISTRY-WRITE", move |args, _| {
        if args.is_empty() || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 3 (reg-key [val-name [val-data]])",
                actual: args.len(),
            });
        }
        let key = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "registry key string", actual: other.to_string() }),
        };
        let val_name = match args.get(1) {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) => Some(s.as_str()),
            Some(other) => return Err(LispError::TypeError { expected: "value name string", actual: other.to_string() }),
        };
        let val_data = match args.get(2) {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) => Some(DxfValue::Str(s.clone())),
            Some(Value::Int(n)) => Some(DxfValue::Int(*n)),
            Some(Value::Real(r)) => Some(DxfValue::Real(*r)),
            Some(other) => Some(DxfValue::Str(other.to_string())),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.registry_write(key, val_name, val_data).map_err(LispError::Cad)?;
        if let Some(v) = args.get(2) {
            Ok(v.clone())
        } else if args.len() == 2 {
            Ok(Value::Str(String::new()))
        } else {
            Ok(args[0].clone())
        }
    });

    let b = bridge.clone();
    env.def_subr("VL-REGISTRY-DELETE", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (reg-key [val-name])",
                actual: args.len(),
            });
        }
        let key = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "registry key string", actual: other.to_string() }),
        };
        let val_name = match args.get(1) {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) => Some(s.as_str()),
            Some(other) => return Err(LispError::TypeError { expected: "value name string", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(if br.registry_delete(key, val_name) {
            Value::T
        } else {
            Value::Nil
        })
    });

    let b = bridge.clone();
    env.def_subr("VL-REGISTRY-DESCENDENTS", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (reg-key [val-names])",
                actual: args.len(),
            });
        }
        let key = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "registry key string", actual: other.to_string() }),
        };
        let list_values = args.get(1).is_some_and(|v| v.is_truthy());
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.registry_descendents(key, list_values) {
            Some(names) if !names.is_empty() => {
                let items: Vec<Value> = names.into_iter().map(Value::Str).collect();
                Ok(Value::from_slice(&items))
            }
            _ => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("ACET-UI-MESSAGE", move |args, _| {
        if args.is_empty() || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 3 (message [caption [type]])",
                actual: args.len(),
            });
        }
        let msg = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        let caption = match args.get(1) {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) => Some(s.as_str()),
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "caption string",
                    actual: other.to_string(),
                })
            }
        };
        let flags = match args.get(2) {
            None | Some(Value::Nil) => 0,
            Some(Value::Int(n)) => *n as i32,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "integer type flags",
                    actual: other.to_string(),
                })
            }
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let res = br.msg_box(msg, caption, flags).map_err(LispError::Cad)?;
        Ok(Value::Int(res as i64))
    });

    env.def_subr("ACET-SYS-SHIFT-DOWN", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        Ok(Value::Nil)
    });

    // (acet-ui-progress [label-or-pos [max]])
    env.def_subr("ACET-UI-PROGRESS", |args, _| {
        match args.len() {
            0 => Ok(Value::Nil),
            1 => match &args[0] {
                Value::Int(_) | Value::Real(_) | Value::Str(_) => Ok(Value::T),
                Value::Nil => Ok(Value::Nil),
                other => Err(LispError::TypeError {
                    expected: "number or nil",
                    actual: other.to_string(),
                }),
            },
            2 => {
                match &args[0] {
                    Value::Str(_) => {}
                    other => {
                        return Err(LispError::TypeError {
                            expected: "string (label)",
                            actual: other.to_string(),
                        })
                    }
                }
                match &args[1] {
                    Value::Int(_) | Value::Real(_) => Ok(Value::T),
                    other => Err(LispError::TypeError {
                        expected: "number (max)",
                        actual: other.to_string(),
                    }),
                }
            }
            n => Err(LispError::WrongArgCount {
                expected: "0, 1, or 2 ([label-or-pos [max]])",
                actual: n,
            }),
        }
    });

    // (acet-geom-z-axis): the Z direction of the current UCS
    let b = bridge.clone();
    env.def_subr("ACET-GEOM-Z-AXIS", move |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let z = resolve_coord_frame(&Value::Int(1), &*br)?.z_axis;
        Ok(Value::from_slice(&z.map(Value::Real)))
    });

    // (acet-ui-status [msg [caption]]): always nil
    env.def_subr("ACET-UI-STATUS", |args, _| {
        if args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "0 to 2 ([message [caption]])",
                actual: args.len(),
            });
        }
        match args.first() {
            None | Some(Value::Nil) => Ok(Value::Nil),
            Some(Value::Str(s)) => {
                lisp_core::write_output(s);
                Ok(Value::Nil)
            }
            Some(other) => Err(LispError::TypeError {
                expected: "string or nil",
                actual: other.to_string(),
            }),
        }
    });

    // (acet-ss-to-list ss)
    let b = bridge.clone();
    env.def_subr("ACET-SS-TO-LIST", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (selection-set)",
                actual: args.len(),
            });
        }
        let ss_handle = match &args[0] {
            Value::Nil => return Ok(Value::Nil),
            Value::PickSet(h) => *h,
            other => {
                return Err(LispError::TypeError {
                    expected: "selection set",
                    actual: other.to_string(),
                })
            }
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        let len = br.ss_length(ss_handle);
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            if let Some(h) = br.ss_name(ss_handle, i) {
                out.push(Value::Ename(h));
            }
        }
        Ok(Value::from_slice(&out))
    });

    // (acet-list-to-ss ename-list)
    let b = bridge.clone();
    env.def_subr("ACET-LIST-TO-SS", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (ename-list)",
                actual: args.len(),
            });
        }
        let items = match &args[0] {
            Value::Nil => return Ok(Value::Nil),
            Value::Cons(_) => args[0].to_vec().ok_or_else(|| LispError::TypeError {
                expected: "proper list of entity names",
                actual: args[0].to_string(),
            })?,
            other => {
                return Err(LispError::TypeError {
                    expected: "list of entity names",
                    actual: other.to_string(),
                })
            }
        };
        let mut handles = Vec::with_capacity(items.len());
        for item in &items {
            match item {
                Value::Ename(h) => handles.push(*h),
                other => {
                    return Err(LispError::TypeError {
                        expected: "entity name",
                        actual: other.to_string(),
                    })
                }
            }
        }
        if handles.is_empty() {
            return Ok(Value::Nil);
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        let mut ss_handle: Option<u64> = None;
        for h in handles {
            ss_handle = Some(br.ss_add(h, ss_handle).map_err(LispError::Cad)?);
        }
        Ok(ss_handle.map_or(Value::Nil, Value::PickSet))
    });

    let b = bridge.clone();
    env.def_subr("TBLOBJNAME", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (table-name symbol)",
                actual: args.len(),
            });
        }
        let table = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "table name string", actual: other.to_string() }),
        };
        let symbol = match &args[1] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "symbol name string", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.tbl_obj_name(table, symbol) {
            Some(h) => Ok(Value::Ename(h)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("NAMEDOBJDICT", move |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(Value::Ename(br.named_obj_dict()))
    });

    let b = bridge.clone();
    env.def_subr("DICTSEARCH", move |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (dict-ename key [setnext])",
                actual: args.len(),
            });
        }
        let dict_h = match &args[0] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "dictionary ename", actual: other.to_string() }),
        };
        let key = match &args[1] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "key string", actual: other.to_string() }),
        };
        let set_next = args.get(2).is_some_and(|v| v.is_truthy());
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.dict_search(dict_h, key, set_next) {
            Some(records) => Ok(dxf_to_lisp(&records)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("DICTADD", move |args, _| {
        if args.len() != 3 {
            return Err(LispError::WrongArgCount {
                expected: "3 (dict-ename key new-obj-ename)",
                actual: args.len(),
            });
        }
        let dict_h = match &args[0] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "dictionary ename", actual: other.to_string() }),
        };
        let key = match &args[1] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "key string", actual: other.to_string() }),
        };
        let new_obj = match &args[2] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "object ename", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.dict_add(dict_h, key, new_obj).map_err(LispError::Cad)? {
            Some(added) => Ok(Value::Ename(added)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("DICTNEXT", move |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (dict-ename [rewind])",
                actual: args.len(),
            });
        }
        let dict_h = match &args[0] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "dictionary ename", actual: other.to_string() }),
        };
        let rewind = args.get(1).is_some_and(|v| v.is_truthy());
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.dict_next(dict_h, rewind) {
            Some(records) => Ok(dxf_to_lisp(&records)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("DICTREMOVE", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (dict-ename key)",
                actual: args.len(),
            });
        }
        let dict_h = match &args[0] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "dictionary ename", actual: other.to_string() }),
        };
        let key = match &args[1] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "key string", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.dict_remove(dict_h, key) {
            Some(removed_h) => Ok(Value::Ename(removed_h)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("DICTRENAME", move |args, _| {
        if args.len() != 3 {
            return Err(LispError::WrongArgCount {
                expected: "3 (dict-ename old-key new-key)",
                actual: args.len(),
            });
        }
        let dict_h = match &args[0] {
            Value::Ename(h) => *h,
            other => return Err(LispError::TypeError { expected: "dictionary ename", actual: other.to_string() }),
        };
        let old_key = match &args[1] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "old key string", actual: other.to_string() }),
        };
        let new_key = match &args[2] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "new key string", actual: other.to_string() }),
        };
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        match br.dict_rename(dict_h, old_key, new_key) {
            Some(renamed) => Ok(Value::Str(renamed)),
            None => Ok(Value::Nil),
        }
    });

    let b = bridge.clone();
    env.def_subr("VLAX-READ-ENABLED-P", move |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (vla-object)",
                actual: args.len(),
            });
        }
        let handle = match &args[0] {
            Value::VlaObject(h) | Value::Ename(h) => *h,
            other => {
                return Err(LispError::TypeError {
                    expected: "vla-object",
                    actual: other.to_string(),
                })
            }
        };
        let _scope = crate::activex::ScopeGuard::for_bridge(&b);
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        Ok(if crate::activex::is_vla_read_enabled(&*br, handle) {
            Value::T
        } else {
            Value::Nil
        })
    });

    let b = bridge.clone();
    env.def_subr("GRCLEAR", move |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "0",
                actual: args.len(),
            });
        }
        let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
        br.redraw(None, None).map_err(LispError::Cad)?;
        Ok(Value::Nil)
    });

    env.def_subr("GRTEXT", |args, _| {
        if args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "0 to 3 ([box text [highlight]])",
                actual: args.len(),
            });
        }
        if args.is_empty() {
            return Ok(Value::Nil);
        }
        if args.len() < 2 {
            return Err(LispError::WrongArgCount {
                expected: "0, 2, or 3 ([box text [highlight]])",
                actual: args.len(),
            });
        }
        if !matches!(args[0], Value::Int(_)) {
            return Err(LispError::TypeError {
                expected: "integer box",
                actual: args[0].to_string(),
            });
        }
        match &args[1] {
            Value::Str(s) => Ok(Value::Str(s.clone())),
            Value::Nil => Ok(Value::Nil),
            other => Err(LispError::TypeError {
                expected: "text string",
                actual: other.to_string(),
            }),
        }
    });

    let b = bridge.clone();
    env.def_subr("OSNAP", move |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (pt mode-string)",
                actual: args.len(),
            });
        }
        let query_pt = parse_point(&args[0]).ok_or_else(|| LispError::TypeError {
            expected: "2D or 3D point",
            actual: args[0].to_string(),
        })?;
        let mode_str = match &args[1] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "osnap mode string",
                    actual: other.to_string(),
                })
            }
        };
        let br = b.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(fast_res) = br.osnap_fast(query_pt, mode_str) {
            return match fast_res.map_err(LispError::Cad)? {
                Some(pt) => Ok(Value::from_slice(&[
                    Value::Real(pt[0]),
                    Value::Real(pt[1]),
                    Value::Real(pt[2]),
                ])),
                None => Ok(Value::Nil),
            };
        }

        let max_dist_sq: Option<f64> = {
            let aperture = match br.get_var("APERTURE") {
                Ok(DxfValue::Real(r)) if r > 0.0 => r,
                Ok(DxfValue::Int(n)) if n > 0 => n as f64,
                _ => 10.0,
            };
            let viewsize = match br.get_var("VIEWSIZE") {
                Ok(DxfValue::Real(r)) if r > 0.0 => r,
                Ok(DxfValue::Int(n)) if n > 0 => n as f64,
                _ => 0.0,
            };
            let screen_h = match br.get_var("SCREENSIZE") {
                Ok(DxfValue::Point(p)) if p[1] > 0.0 => p[1],
                _ => 0.0,
            };
            if viewsize > 0.0 && screen_h > 0.0 {
                let d = aperture * (viewsize / screen_h);
                Some(d * d)
            } else {
                None
            }
        };

        let mut scanner = match OsnapScanner::new(query_pt, mode_str, max_dist_sq) {
            Ok(s) => s,
            Err(Some(pt)) => {
                return Ok(Value::from_slice(&[
                    Value::Real(pt[0]),
                    Value::Real(pt[1]),
                    Value::Real(pt[2]),
                ]));
            }
            Err(None) => return Ok(Value::Nil),
        };

        let active_tab = match br.get_var("CTAB") {
            Ok(DxfValue::Str(s)) if !s.trim().is_empty() => s,
            _ => "Model".to_string(),
        };
        let mut layer_visible: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
        let mut cur = br.ent_next(None);
        let mut visited = 0usize;
        while let Some(h) = cur {
            visited += 1;
            if visited > 100_000 {
                break;
            }
            if let Ok(recs) = br.ent_get(h, None) {
                let ent_tab = recs
                    .iter()
                    .find(|(c, _)| *c == 410)
                    .and_then(|(_, v)| match v {
                        DxfValue::Str(s) => Some(s.as_str()),
                        _ => None,
                    })
                    .unwrap_or("Model");
                if !ent_tab.eq_ignore_ascii_case(&active_tab) {
                    cur = br.ent_next(Some(h));
                    continue;
                }
                let layer_name = recs
                    .iter()
                    .find(|(c, _)| *c == 8)
                    .and_then(|(_, v)| match v {
                        DxfValue::Str(s) => Some(s.as_str()),
                        _ => None,
                    })
                    .unwrap_or("0");
                let visible = if let Some(&v) = layer_visible.get(layer_name) {
                    v
                } else {
                    let v = match br.tbl_search("LAYER", layer_name) {
                        None => true,
                        Some(lrecs) => {
                            let frozen = lrecs.iter().any(|(c, v)| {
                                *c == 70 && matches!(v, DxfValue::Int(f) if (*f & 1) != 0)
                            });
                            let off = lrecs.iter().any(|(c, v)| {
                                *c == 62 && matches!(v, DxfValue::Int(col) if *col < 0)
                            });
                            !frozen && !off
                        }
                    };
                    layer_visible.insert(layer_name.to_string(), v);
                    v
                };
                if !visible {
                    cur = br.ent_next(Some(h));
                    continue;
                }

                scanner.visit_records(&recs);
            }
            cur = br.ent_next(Some(h));
        }

        match scanner.finish() {
            Some(pt) => Ok(Value::from_slice(&[
                Value::Real(pt[0]),
                Value::Real(pt[1]),
                Value::Real(pt[2]),
            ])),
            None => Ok(Value::Nil),
        }
    });

    crate::reactors::register(env);
    crate::dcl::runtime::register_dcl_runtime(env, bridge.clone());
    crate::color_dialog::register(env, bridge.clone());
    crate::ui_builtins::register_ui_builtins(env, bridge);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OsnapMode {
    End,
    Mid,
    Center,
    Quadrant,
    Node,
    Insert,
    Nearest,
    Perpendicular,
    Intersection,
    ApparentInt,
    Tangent,
    None,
}

struct OsnapArc {
    center: [f64; 3],
    radius: f64,
    /// `Some((start_angle, sweep))` for arcs, `None` for full circles.
    span: Option<(f64, f64)>,
}

/// Reusable single-pass `osnap` evaluator shared between the generic `CadBridge`
/// fallback and host-side fast-path `osnap_fast`.
pub struct OsnapScanner {
    query_pt: [f64; 3],
    modes: Vec<OsnapMode>,
    max_dist_sq: Option<f64>,
    max_dist: Option<f64>,
    want_int: bool,
    best: Option<([f64; 3], f64)>,
    segs: Vec<([f64; 3], [f64; 3])>,
    arcs: Vec<OsnapArc>,
}

impl OsnapScanner {
    /// Returns `Err(Some(query_pt))` for `"NON"` alone, `Err(None)` if no valid modes.
    pub fn new(
        query_pt: [f64; 3],
        mode_str: &str,
        max_dist_sq: Option<f64>,
    ) -> Result<Self, Option<[f64; 3]>> {
        let modes = parse_osnap_modes(mode_str);
        if modes.is_empty() {
            return Err(None);
        }
        if modes.len() == 1 && modes[0] == OsnapMode::None {
            return Err(Some(query_pt));
        }
        let want_int =
            modes.contains(&OsnapMode::Intersection) || modes.contains(&OsnapMode::ApparentInt);
        Ok(Self {
            query_pt,
            modes,
            max_dist_sq,
            max_dist: max_dist_sq.map(f64::sqrt),
            want_int,
            best: None,
            segs: Vec::new(),
            arcs: Vec::new(),
        })
    }

    /// Aperture search radius in world units, if bounded.
    #[inline]
    pub fn max_dist(&self) -> Option<f64> {
        self.max_dist
    }

    /// True when every active snap mode lies on the entity's geometry (so entities whose
    /// tight 2D bounding box does not meet the query aperture can be safely skipped).
    /// Returns `false` for `TAN`, `PER` (unclamped line projection), and `CEN` (arc center
    /// can lie outside the arc's curve bounding box).
    #[inline]
    pub fn can_box_cull(&self) -> bool {
        !self.modes.iter().any(|m| {
            matches!(
                m,
                OsnapMode::Tangent | OsnapMode::Perpendicular | OsnapMode::Center
            )
        })
    }

    #[inline]
    fn consider(&mut self, cand: [f64; 3]) {
        let dx = cand[0] - self.query_pt[0];
        let dy = cand[1] - self.query_pt[1];
        let dz = cand[2] - self.query_pt[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if self.max_dist_sq.is_some_and(|lim| d2 > lim) {
            return;
        }
        if self.best.is_none_or(|(_, best_d2)| d2 < best_d2) {
            self.best = Some((cand, d2));
        }
    }

    pub fn visit_records(&mut self, recs: &[(i16, DxfValue)]) {
        let etype = recs
            .iter()
            .find(|(c, _)| *c == 0)
            .and_then(|(_, v)| match v {
                DxfValue::Str(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let is_curve = matches!(
            etype,
            "LINE" | "ARC" | "CIRCLE" | "LWPOLYLINE" | "POLYLINE" | "ELLIPSE" | "SPLINE" | "RAY" | "XLINE"
        ) || matches!(
            etype.to_ascii_uppercase().as_str(),
            "LINE" | "ARC" | "CIRCLE" | "LWPOLYLINE" | "POLYLINE" | "ELLIPSE" | "SPLINE" | "RAY" | "XLINE"
        );
        let curve_opt = if is_curve {
            Some(crate::curve::extract_curve_info(recs))
        } else {
            None
        };
        for cand in collect_osnap_candidates_with_curve(recs, curve_opt.as_ref(), self.query_pt, &self.modes) {
            self.consider(cand);
        }
        if self.want_int {
            if let Some(info) = &curve_opt {
                collect_osnap_segments_from_curve(
                    info,
                    self.query_pt,
                    self.max_dist,
                    &mut self.segs,
                    &mut self.arcs,
                );
            }
        }
    }

    pub fn finish(mut self) -> Option<[f64; 3]> {
        if self.want_int {
            let seg_cap = self.segs.len().min(2000);
            let arc_cap = self.arcs.len().min(500);
            for i in 0..seg_cap {
                let (a1, a2) = self.segs[i];
                for j in (i + 1)..seg_cap {
                    let (b1, b2) = self.segs[j];
                    if let Some(cand) = segment_intersect_2d(a1, a2, b1, b2) {
                        self.consider(cand);
                    }
                }
                for a_idx in 0..arc_cap {
                    let cands = segment_arc_intersect_2d(a1, a2, &self.arcs[a_idx]);
                    for cand in cands {
                        self.consider(cand);
                    }
                }
            }
            for i in 0..arc_cap {
                for j in (i + 1)..arc_cap {
                    let cands = arc_arc_intersect_2d(&self.arcs[i], &self.arcs[j]);
                    for cand in cands {
                        self.consider(cand);
                    }
                }
            }
        }
        self.best.map(|(pt, _)| pt)
    }
}

fn parse_osnap_modes(mode_str: &str) -> Vec<OsnapMode> {
    let mut out = Vec::new();
    for raw in mode_str.split(',') {
        let tok = raw.trim().trim_start_matches('_').to_ascii_uppercase();
        if tok.is_empty() {
            continue;
        }
        let mode = if tok == "NON" || tok == "NONE" {
            Some(OsnapMode::None)
        } else if tok.starts_with("END") {
            Some(OsnapMode::End)
        } else if tok.starts_with("MID") {
            Some(OsnapMode::Mid)
        } else if tok.starts_with("CEN") {
            Some(OsnapMode::Center)
        } else if tok.starts_with("QUA") {
            Some(OsnapMode::Quadrant)
        } else if tok.starts_with("NOD") {
            Some(OsnapMode::Node)
        } else if tok.starts_with("INS") {
            Some(OsnapMode::Insert)
        } else if tok.starts_with("INT") {
            Some(OsnapMode::Intersection)
        } else if tok.starts_with("APP") {
            Some(OsnapMode::ApparentInt)
        } else if tok.starts_with("TAN") {
            Some(OsnapMode::Tangent)
        } else if tok.starts_with("NEA") {
            Some(OsnapMode::Nearest)
        } else if tok.starts_with("PER") {
            Some(OsnapMode::Perpendicular)
        } else {
            None
        };
        if let Some(m) = mode {
            if !out.contains(&m) {
                out.push(m);
            }
        }
    }
    out
}

/// The curve of an entity for `vlax-curve-*`; an entity that is not a curve
/// is refused as the reference refuses it. For heavy 2D/3D `POLYLINE` entities
/// whose vertices live in following `VERTEX` sub-entities (`entnext` until
/// `SEQEND`), collects those vertices so all `vlax-curve-*` queries work.
pub(crate) fn curve_info(br: &dyn CadBridge, handle: u64) -> Result<crate::curve::CurveInfo, LispError> {
    let mut records = br.ent_get(handle, None).map_err(LispError::Cad)?;
    let is_heavy_poly = records.iter().any(|(c, v)| {
        *c == 0 && matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case("POLYLINE"))
    });
    if is_heavy_poly {
        let mut verts: Vec<(i16, DxfValue)> = Vec::new();
        let mut sub = br.ent_next(Some(handle));
        let mut guard = 0usize;
        while let Some(sh) = sub {
            guard += 1;
            if guard > 100_000 {
                break;
            }
            let Ok(srecs) = br.ent_get(sh, None) else {
                break;
            };
            let stype = srecs
                .iter()
                .find(|(c, _)| *c == 0)
                .and_then(|(_, v)| match v {
                    DxfValue::Str(s) => Some(s.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            if stype.eq_ignore_ascii_case("VERTEX") {
                // Skip polyface mesh face-index records (group 70 bit 128 without bit 64).
                let vflags = srecs
                    .iter()
                    .find(|(c, _)| *c == 70)
                    .and_then(|(_, v)| match v {
                        DxfValue::Int(f) => Some(*f),
                        _ => None,
                    })
                    .unwrap_or(0);
                let is_face_record = (vflags & 128) != 0 && (vflags & 64) == 0;
                if !is_face_record {
                    if let Some((_, DxfValue::Point(pt))) = srecs.iter().find(|(c, _)| *c == 10) {
                        verts.push((10, DxfValue::Point(*pt)));
                        if let Some((_, b)) = srecs.iter().find(|(c, _)| *c == 42) {
                            verts.push((42, b.clone()));
                        }
                    }
                }
            } else {
                break;
            }
            sub = br.ent_next(Some(sh));
        }
        if !verts.is_empty() {
            // Strip the dummy header (10 0 0 0) before appending the real VERTEX chain.
            records.retain(|(c, _)| *c != 10 && *c != 42);
            records.extend(verts);
        }
    }
    let info = crate::curve::extract_curve_info(&records);
    if crate::curve::is_curve_type(&info.entity_type) {
        Ok(info)
    } else {
        Err(LispError::Eval(format!("bad argument value: AcDbCurve {handle}")))
    }
}

fn seg_near_aperture(a: [f64; 3], b: [f64; 3], q: [f64; 3], max_dist: Option<f64>) -> bool {
    let Some(r) = max_dist else {
        return true;
    };
    let min_x = a[0].min(b[0]) - r;
    let max_x = a[0].max(b[0]) + r;
    let min_y = a[1].min(b[1]) - r;
    let max_y = a[1].max(b[1]) + r;
    q[0] >= min_x && q[0] <= max_x && q[1] >= min_y && q[1] <= max_y
}

fn arc_near_aperture(center: [f64; 3], radius: f64, q: [f64; 3], max_dist: Option<f64>) -> bool {
    let Some(r) = max_dist else {
        return true;
    };
    let d = (q[0] - center[0]).hypot(q[1] - center[1]);
    d <= radius + r && d + r >= radius
}

fn collect_osnap_segments_from_curve(
    info: &crate::curve::CurveInfo,
    query: [f64; 3],
    max_dist: Option<f64>,
    out_segs: &mut Vec<([f64; 3], [f64; 3])>,
    out_arcs: &mut Vec<OsnapArc>,
) {
    match &info.geometry {
        crate::curve::CurveGeometry::Line { start, end, .. } => {
            if seg_near_aperture(*start, *end, query, max_dist) {
                out_segs.push((*start, *end));
            }
        }
        crate::curve::CurveGeometry::Circle { center, radius } => {
            if arc_near_aperture(*center, *radius, query, max_dist) {
                out_arcs.push(OsnapArc { center: *center, radius: *radius, span: None });
            }
        }
        crate::curve::CurveGeometry::Arc { center, radius, start_angle, sweep } => {
            if arc_near_aperture(*center, *radius, query, max_dist) {
                out_arcs.push(OsnapArc { center: *center, radius: *radius, span: Some((*start_angle, *sweep)) });
            }
        }
        crate::curve::CurveGeometry::Polyline { segments, .. } => {
            for seg in segments {
                match seg {
                    crate::curve::PolySegment::Line { p1, p2, .. } => {
                        if seg_near_aperture(*p1, *p2, query, max_dist) {
                            out_segs.push((*p1, *p2));
                        }
                    }
                    crate::curve::PolySegment::Arc { center, radius, start_angle, sweep, .. } => {
                        if arc_near_aperture(*center, *radius, query, max_dist) {
                            let (sa, sw) = if *sweep >= 0.0 {
                                (*start_angle, *sweep)
                            } else {
                                (*start_angle + *sweep, -*sweep)
                            };
                            out_arcs.push(OsnapArc { center: *center, radius: *radius, span: Some((sa, sw)) });
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn angle_on_arc(ang: f64, span: Option<(f64, f64)>) -> bool {
    let Some((start, sweep)) = span else {
        return true;
    };
    let rel = (ang - start).rem_euclid(std::f64::consts::TAU);
    rel <= sweep + 1e-6
}

fn segment_arc_intersect_2d(a1: [f64; 3], a2: [f64; 3], arc: &OsnapArc) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    let dx = a2[0] - a1[0];
    let dy = a2[1] - a1[1];
    let fx = a1[0] - arc.center[0];
    let fy = a1[1] - arc.center[1];
    let a = dx * dx + dy * dy;
    if a <= 1e-18 {
        return out;
    }
    let b = 2.0 * (fx * dx + fy * dy);
    let c = fx * fx + fy * fy - arc.radius * arc.radius;
    let disc = b * b - 4.0 * a * c;
    if disc < -1e-9 {
        return out;
    }
    let sqrt_d = disc.max(0.0).sqrt();
    for t in [(-b - sqrt_d) / (2.0 * a), (-b + sqrt_d) / (2.0 * a)] {
        if (-1e-9..=1.0 + 1e-9).contains(&t) {
            let tc = t.clamp(0.0, 1.0);
            let ix = a1[0] + tc * dx;
            let iy = a1[1] + tc * dy;
            let iz = a1[2] + tc * (a2[2] - a1[2]);
            let ang = (iy - arc.center[1]).atan2(ix - arc.center[0]);
            if angle_on_arc(ang, arc.span) {
                out.push([ix, iy, iz]);
            }
        }
    }
    out
}

fn arc_arc_intersect_2d(a: &OsnapArc, b: &OsnapArc) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    let dx = b.center[0] - a.center[0];
    let dy = b.center[1] - a.center[1];
    let d = dx.hypot(dy);
    if d <= 1e-12 || d > a.radius + b.radius + 1e-9 || d < (a.radius - b.radius).abs() - 1e-9 {
        return out;
    }
    let l = (a.radius * a.radius - b.radius * b.radius + d * d) / (2.0 * d);
    let h_sq = (a.radius * a.radius - l * l).max(0.0);
    let h = h_sq.sqrt();
    let ux = dx / d;
    let uy = dy / d;
    let px = a.center[0] + l * ux;
    let py = a.center[1] + l * uy;
    let cands = if h <= 1e-9 {
        vec![[px, py, a.center[2]]]
    } else {
        vec![
            [px - h * uy, py + h * ux, a.center[2]],
            [px + h * uy, py - h * ux, a.center[2]],
        ]
    };
    for p in cands {
        let ang_a = (p[1] - a.center[1]).atan2(p[0] - a.center[0]);
        let ang_b = (p[1] - b.center[1]).atan2(p[0] - b.center[0]);
        if angle_on_arc(ang_a, a.span) && angle_on_arc(ang_b, b.span) {
            out.push(p);
        }
    }
    out
}

fn circle_tangent_points_2d(
    center: [f64; 3],
    radius: f64,
    query: [f64; 3],
    span: Option<(f64, f64)>,
) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    let dx = query[0] - center[0];
    let dy = query[1] - center[1];
    let d = dx.hypot(dy);
    if d <= radius + 1e-9 || radius <= 1e-9 {
        return out;
    }
    let base = dy.atan2(dx);
    let alpha = (radius / d).clamp(-1.0, 1.0).acos();
    for ang in [base + alpha, base - alpha] {
        if angle_on_arc(ang, span) {
            out.push([
                center[0] + radius * ang.cos(),
                center[1] + radius * ang.sin(),
                center[2],
            ]);
        }
    }
    out
}

fn segment_intersect_2d(
    a1: [f64; 3],
    a2: [f64; 3],
    b1: [f64; 3],
    b2: [f64; 3],
) -> Option<[f64; 3]> {
    let r = [a2[0] - a1[0], a2[1] - a1[1]];
    let s = [b2[0] - b1[0], b2[1] - b1[1]];
    let denom = r[0] * s[1] - r[1] * s[0];
    if denom.abs() <= 1e-12 {
        return None;
    }
    let qp = [b1[0] - a1[0], b1[1] - a1[1]];
    let t = (qp[0] * s[1] - qp[1] * s[0]) / denom;
    let u = (qp[0] * r[1] - qp[1] * r[0]) / denom;
    if (-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u) {
        let tc = t.clamp(0.0, 1.0);
        Some([
            a1[0] + tc * r[0],
            a1[1] + tc * r[1],
            a1[2] + tc * (a2[2] - a1[2]),
        ])
    } else {
        None
    }
}

fn collect_osnap_candidates_with_curve(
    recs: &[(i16, DxfValue)],
    curve_opt: Option<&crate::curve::CurveInfo>,
    query: [f64; 3],
    modes: &[OsnapMode],
) -> Vec<[f64; 3]> {
    let etype = recs
        .iter()
        .find(|(c, _)| *c == 0)
        .and_then(|(_, v)| match v {
            DxfValue::Str(s) => Some(s.to_ascii_uppercase()),
            _ => None,
        })
        .unwrap_or_default();

    let mut pts = Vec::new();
    let has = |m: OsnapMode| modes.contains(&m);

    match etype.as_str() {
        "POINT" => {
            if has(OsnapMode::Node) || has(OsnapMode::Nearest) {
                if let Some((_, DxfValue::Point(p))) = recs.iter().find(|(c, _)| *c == 10) {
                    pts.push(*p);
                }
            }
        }
        "TEXT" | "MTEXT" | "INSERT" => {
            if has(OsnapMode::Insert) {
                if let Some((_, DxfValue::Point(p))) = recs.iter().find(|(c, _)| *c == 10) {
                    pts.push(*p);
                }
            }
        }
        "LINE" | "ARC" | "CIRCLE" | "LWPOLYLINE" | "POLYLINE" | "ELLIPSE" | "SPLINE" | "RAY" | "XLINE" => {
            let owned;
            let info = match curve_opt {
                Some(c) => c,
                None => {
                    owned = crate::curve::extract_curve_info(recs);
                    &owned
                }
            };
            match &info.geometry {
                crate::curve::CurveGeometry::Line { start, end, .. } => {
                    if has(OsnapMode::End) {
                        pts.push(*start);
                        pts.push(*end);
                    }
                    if has(OsnapMode::Mid) {
                        pts.push([
                            0.5 * (start[0] + end[0]),
                            0.5 * (start[1] + end[1]),
                            0.5 * (start[2] + end[2]),
                        ]);
                    }
                    if has(OsnapMode::Nearest) {
                        pts.push(crate::curve::curve_closest_point_to(&info, query));
                    }
                    if has(OsnapMode::Perpendicular) {
                        let dx = end[0] - start[0];
                        let dy = end[1] - start[1];
                        let dz = end[2] - start[2];
                        let len2 = dx * dx + dy * dy + dz * dz;
                        if len2 > 1e-12 {
                            let t = ((query[0] - start[0]) * dx
                                + (query[1] - start[1]) * dy
                                + (query[2] - start[2]) * dz)
                                / len2;
                            pts.push([
                                start[0] + t * dx,
                                start[1] + t * dy,
                                start[2] + t * dz,
                            ]);
                        }
                    }
                }
                crate::curve::CurveGeometry::Circle { center, radius } => {
                    if has(OsnapMode::Center) {
                        pts.push(*center);
                    }
                    if has(OsnapMode::Quadrant) {
                        for ang in [
                            0.0,
                            std::f64::consts::FRAC_PI_2,
                            std::f64::consts::PI,
                            3.0 * std::f64::consts::FRAC_PI_2,
                        ] {
                            pts.push([
                                center[0] + radius * ang.cos(),
                                center[1] + radius * ang.sin(),
                                center[2],
                            ]);
                        }
                    }
                    if has(OsnapMode::Tangent) {
                        pts.extend(circle_tangent_points_2d(*center, *radius, query, None));
                    }
                    if has(OsnapMode::Nearest) || has(OsnapMode::Perpendicular) {
                        pts.push(crate::curve::curve_closest_point_to(&info, query));
                    }
                }
                crate::curve::CurveGeometry::Arc {
                    center,
                    radius,
                    start_angle,
                    sweep,
                } => {
                    if has(OsnapMode::End) {
                        pts.push(crate::curve::curve_start_point(&info));
                        pts.push(crate::curve::curve_end_point(&info));
                    }
                    if has(OsnapMode::Mid) {
                        let mid = start_angle + 0.5 * sweep;
                        pts.push([
                            center[0] + radius * mid.cos(),
                            center[1] + radius * mid.sin(),
                            center[2],
                        ]);
                    }
                    if has(OsnapMode::Center) {
                        pts.push(*center);
                    }
                    if has(OsnapMode::Quadrant) {
                        for q in [
                            0.0,
                            std::f64::consts::FRAC_PI_2,
                            std::f64::consts::PI,
                            3.0 * std::f64::consts::FRAC_PI_2,
                        ] {
                            let rel = (q - start_angle).rem_euclid(std::f64::consts::TAU);
                            if rel <= *sweep + 1e-6 {
                                pts.push([
                                    center[0] + radius * q.cos(),
                                    center[1] + radius * q.sin(),
                                    center[2],
                                ]);
                            }
                        }
                    }
                    if has(OsnapMode::Tangent) {
                        pts.extend(circle_tangent_points_2d(
                            *center,
                            *radius,
                            query,
                            Some((*start_angle, *sweep)),
                        ));
                    }
                    if has(OsnapMode::Nearest) || has(OsnapMode::Perpendicular) {
                        pts.push(crate::curve::curve_closest_point_to(&info, query));
                    }
                }
                crate::curve::CurveGeometry::Polyline { segments, .. } => {
                    for seg in segments {
                        match seg {
                            crate::curve::PolySegment::Line { p1, p2, .. } => {
                                if has(OsnapMode::End) {
                                    pts.push(*p1);
                                    pts.push(*p2);
                                }
                                if has(OsnapMode::Mid) {
                                    pts.push([
                                        0.5 * (p1[0] + p2[0]),
                                        0.5 * (p1[1] + p2[1]),
                                        0.5 * (p1[2] + p2[2]),
                                    ]);
                                }
                            }
                            crate::curve::PolySegment::Arc {
                                p1,
                                p2,
                                center,
                                radius,
                                start_angle,
                                sweep,
                                ..
                            } => {
                                if has(OsnapMode::End) {
                                    pts.push(*p1);
                                    pts.push(*p2);
                                }
                                if has(OsnapMode::Mid) {
                                    let mid = start_angle + 0.5 * sweep;
                                    pts.push([
                                        center[0] + radius * mid.cos(),
                                        center[1] + radius * mid.sin(),
                                        center[2],
                                    ]);
                                }
                                if has(OsnapMode::Center) {
                                    pts.push(*center);
                                }
                            }
                        }
                    }
                    if has(OsnapMode::Nearest) || has(OsnapMode::Perpendicular) {
                        pts.push(crate::curve::curve_closest_point_to(&info, query));
                    }
                }
                crate::curve::CurveGeometry::Parametric(c) => {
                    if let crate::param_curve::ParamKind::Ellipse { center, .. } = &c.kind {
                        if has(OsnapMode::Center) {
                            pts.push(*center);
                        }
                        if has(OsnapMode::Quadrant) {
                            for k in 0..4 {
                                let a = (k as f64) * std::f64::consts::FRAC_PI_2;
                                let rel = (a - c.t0).rem_euclid(std::f64::consts::TAU);
                                if c.closed || rel <= (c.t1 - c.t0) + 1e-6 {
                                    pts.push(c.point(c.t0 + rel));
                                }
                            }
                        }
                    }
                    if !c.closed {
                        if has(OsnapMode::End) {
                            pts.push(c.point(c.t0));
                            pts.push(c.point(c.t1));
                        }
                        if has(OsnapMode::Mid) {
                            let half = c.length() * 0.5;
                            pts.push(c.point(c.param_at_dist(half)));
                        }
                    }
                    if has(OsnapMode::Nearest) || has(OsnapMode::Perpendicular) || has(OsnapMode::Tangent) {
                        pts.push(c.closest(query).0);
                    }
                }
                crate::curve::CurveGeometry::Ray { base, .. } => {
                    if has(OsnapMode::End) {
                        pts.push(*base);
                    }
                    if has(OsnapMode::Nearest) || has(OsnapMode::Perpendicular) {
                        pts.push(crate::curve::curve_closest_point_to(&info, query));
                    }
                }
                crate::curve::CurveGeometry::XLine { .. } => {
                    if has(OsnapMode::Nearest) || has(OsnapMode::Perpendicular) {
                        pts.push(crate::curve::curve_closest_point_to(&info, query));
                    }
                }
                crate::curve::CurveGeometry::Empty => {}
            }
        }
        _ => {}
    }

    pts
}

#[derive(Clone, Copy)]
struct CoordFrame {
    origin: [f64; 3],
    x_axis: [f64; 3],
    y_axis: [f64; 3],
    z_axis: [f64; 3],
}

fn normalize_vec3(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len <= 1e-12 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

fn dot_vec3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// DXF Arbitrary Axis Algorithm: derives an orthonormal OCS basis from a 3D extrusion vector.
fn arbitrary_axis_frame(normal: [f64; 3]) -> CoordFrame {
    let az = normalize_vec3(normal);
    let ax = if az[0].abs() < (1.0 / 64.0) && az[1].abs() < (1.0 / 64.0) {
        normalize_vec3(cross_vec3([0.0, 1.0, 0.0], az))
    } else {
        normalize_vec3(cross_vec3([0.0, 0.0, 1.0], az))
    };
    let ay = normalize_vec3(cross_vec3(az, ax));
    CoordFrame {
        origin: [0.0, 0.0, 0.0],
        x_axis: ax,
        y_axis: ay,
        z_axis: az,
    }
}

fn resolve_coord_frame(spec: &Value, br: &dyn CadBridge) -> Result<CoordFrame, LispError> {
    let identity = CoordFrame {
        origin: [0.0, 0.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 1.0, 0.0],
        z_axis: [0.0, 0.0, 1.0],
    };
    match spec {
        Value::Int(0) => Ok(identity),
        Value::Int(2) | Value::Int(3) => {
            let origin = match br.get_var("TARGET") {
                Ok(DxfValue::Point(p)) => p,
                _ => [0.0, 0.0, 0.0],
            };
            let viewdir = match br.get_var("VIEWDIR") {
                Ok(DxfValue::Point(p)) => p,
                _ => [0.0, 0.0, 1.0],
            };
            let twist = match br.get_var("VIEWTWIST") {
                Ok(DxfValue::Real(r)) if r.is_finite() => r,
                Ok(DxfValue::Int(n)) => n as f64,
                _ => 0.0,
            };
            let base = arbitrary_axis_frame(viewdir);
            let (ct, st) = (twist.cos(), twist.sin());
            let x_axis = normalize_vec3([
                ct * base.x_axis[0] + st * base.y_axis[0],
                ct * base.x_axis[1] + st * base.y_axis[1],
                ct * base.x_axis[2] + st * base.y_axis[2],
            ]);
            let y_axis = normalize_vec3([
                -st * base.x_axis[0] + ct * base.y_axis[0],
                -st * base.x_axis[1] + ct * base.y_axis[1],
                -st * base.x_axis[2] + ct * base.y_axis[2],
            ]);
            Ok(CoordFrame {
                origin,
                x_axis,
                y_axis,
                z_axis: base.z_axis,
            })
        }
        Value::Int(1) => {
            let origin = match br.get_var("UCSORG") {
                Ok(DxfValue::Point(p)) => p,
                _ => [0.0, 0.0, 0.0],
            };
            let x_axis = match br.get_var("UCSXDIR") {
                Ok(DxfValue::Point(p)) => normalize_vec3(p),
                _ => [1.0, 0.0, 0.0],
            };
            let y_raw = match br.get_var("UCSYDIR") {
                Ok(DxfValue::Point(p)) => normalize_vec3(p),
                _ => [0.0, 1.0, 0.0],
            };
            let z_axis = normalize_vec3(cross_vec3(x_axis, y_raw));
            let y_axis = normalize_vec3(cross_vec3(z_axis, x_axis));
            Ok(CoordFrame {
                origin,
                x_axis,
                y_axis,
                z_axis,
            })
        }
        Value::Int(other) => Err(LispError::Cad(format!(
            "Unsupported coordinate system code in trans: {}",
            other
        ))),
        Value::Ename(h) => {
            let normal = br
                .ent_get(*h, None)
                .ok()
                .and_then(|recs| {
                    recs.into_iter().find_map(|(c, v)| {
                        if c == 210 {
                            if let DxfValue::Point(n) = v {
                                return Some(n);
                            }
                        }
                        None
                    })
                })
                .unwrap_or([0.0, 0.0, 1.0]);
            Ok(arbitrary_axis_frame(normal))
        }
        Value::Cons(_) => {
            let normal = parse_point(spec).ok_or_else(|| LispError::TypeError {
                expected: "coordinate system integer, ename, or 3D extrusion vector",
                actual: spec.to_string(),
            })?;
            Ok(arbitrary_axis_frame(normal))
        }
        other => Err(LispError::TypeError {
            expected: "coordinate system integer, ename, or 3D extrusion vector",
            actual: other.to_string(),
        }),
    }
}

fn frame_to_wcs(frame: &CoordFrame, pt: [f64; 3], is_disp: bool) -> [f64; 3] {
    let mut out = [
        pt[0] * frame.x_axis[0] + pt[1] * frame.y_axis[0] + pt[2] * frame.z_axis[0],
        pt[0] * frame.x_axis[1] + pt[1] * frame.y_axis[1] + pt[2] * frame.z_axis[1],
        pt[0] * frame.x_axis[2] + pt[1] * frame.y_axis[2] + pt[2] * frame.z_axis[2],
    ];
    if !is_disp {
        out[0] += frame.origin[0];
        out[1] += frame.origin[1];
        out[2] += frame.origin[2];
    }
    out
}

fn wcs_to_frame(frame: &CoordFrame, pt: [f64; 3], is_disp: bool) -> [f64; 3] {
    let rel = if is_disp {
        pt
    } else {
        [
            pt[0] - frame.origin[0],
            pt[1] - frame.origin[1],
            pt[2] - frame.origin[2],
        ]
    };
    [
        dot_vec3(rel, frame.x_axis),
        dot_vec3(rel, frame.y_axis),
        dot_vec3(rel, frame.z_axis),
    ]
}

fn parse_4x4_matrix(val: &Value) -> Result<[[f64; 4]; 4], LispError> {
    let rows = val.to_vec().ok_or_else(|| LispError::TypeError {
        expected: "4x4 transformation matrix",
        actual: val.to_string(),
    })?;
    if rows.len() != 4 {
        return Err(LispError::TypeError {
            expected: "4x4 transformation matrix",
            actual: val.to_string(),
        });
    }
    let mut mat = [[0.0f64; 4]; 4];
    for (r, row_val) in rows.iter().enumerate() {
        let cols = row_val.to_vec().ok_or_else(|| LispError::TypeError {
            expected: "4-element matrix row",
            actual: row_val.to_string(),
        })?;
        if cols.len() != 4 {
            return Err(LispError::TypeError {
                expected: "4-element matrix row",
                actual: row_val.to_string(),
            });
        }
        for (c, cell) in cols.iter().enumerate() {
            mat[r][c] = match cell {
                Value::Real(v) => *v,
                Value::Int(n) => *n as f64,
                other => {
                    return Err(LispError::TypeError {
                        expected: "number in matrix",
                        actual: other.to_string(),
                    })
                }
            };
        }
    }
    Ok(mat)
}

fn apply_4x4_matrix(m: &[[f64; 4]; 4], pt: [f64; 3]) -> [f64; 3] {
    let x = m[0][0] * pt[0] + m[0][1] * pt[1] + m[0][2] * pt[2] + m[0][3];
    let y = m[1][0] * pt[0] + m[1][1] * pt[1] + m[1][2] * pt[2] + m[1][3];
    let z = m[2][0] * pt[0] + m[2][1] * pt[1] + m[2][2] * pt[2] + m[2][3];
    let w = m[3][0] * pt[0] + m[3][1] * pt[1] + m[3][2] * pt[2] + m[3][3];
    if w.abs() > 1e-12 && (w - 1.0).abs() > 1e-12 {
        [x / w, y / w, z / w]
    } else {
        [x, y, z]
    }
}

/// What DIESEL expressions read: the drawing's variables, and numbers as LISP writes them.
struct DieselLisp<'a> {
    bridge: &'a Arc<Mutex<dyn CadBridge>>,
    env: &'a mut Rc<RefCell<Env>>,
}

impl crate::diesel::DieselHost for DieselLisp<'_> {
    fn variable(&mut self, name: &str) -> Option<String> {
        match self.bridge.lock().ok()?.get_var(name).ok()? {
            DxfValue::Str(text) => Some(text),
            DxfValue::Int(n) => Some(n.to_string()),
            DxfValue::Real(n) => Some(n.to_string()),
            DxfValue::Point(p) => Some(p.map(|n| n.to_string()).join(",")),
            _ => None,
        }
    }

    fn number_text(&mut self, function: &str, args: &[f64]) -> Option<String> {
        let mut values = vec![Value::Real(*args.first()?)];
        values.extend(args[1..].iter().map(|n| Value::Int(*n as i64)));
        let function = Value::Sym(Symbol::new(&function.to_ascii_uppercase()));
        match lisp_core::eval::apply(&function, &values, self.env).ok()? {
            Value::Str(text) => Some(text),
            _ => None,
        }
    }
}

#[cfg(test)]
mod osnap_scanner_tests {
    use super::*;

    #[test]
    fn can_box_cull_disables_for_tan_per_and_cen() {
        let q = [0.0, 0.0, 0.0];
        let s_local = OsnapScanner::new(q, "END,MID,INT,NEA,QUA,NOD,INS,APP", Some(25.0)).unwrap();
        assert!(s_local.can_box_cull());

        for mode in ["TAN", "PER", "CEN", "END,PER", "MID,CEN", "INT,TAN"] {
            let s = OsnapScanner::new(q, mode, Some(25.0)).unwrap();
            assert!(!s.can_box_cull(), "expected can_box_cull() == false for mode {mode}");
        }
    }

    #[test]
    fn osnap_scanner_finds_unclamped_per_and_arc_center() {
        // LINE from (0,0) to (10,0), query at (100, 1) with aperture radius 5
        let line = vec![
            (0, DxfValue::Str("LINE".into())),
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (11, DxfValue::Point([10.0, 0.0, 0.0])),
        ];
        let mut per_scan = OsnapScanner::new([100.0, 1.0, 0.0], "PER", Some(25.0)).unwrap();
        assert!(!per_scan.can_box_cull());
        per_scan.visit_records(&line);
        let pt = per_scan.finish().expect("PER snap should hit extended line");
        assert!((pt[0] - 100.0).abs() < 1e-6 && pt[1].abs() < 1e-6);

        // Short ARC centered at (0,0), radius 100, from 85 deg to 95 deg; query near center (1, 0)
        let arc = vec![
            (0, DxfValue::Str("ARC".into())),
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (40, DxfValue::Real(100.0)),
            (50, DxfValue::Real(85.0_f64.to_radians())),
            (51, DxfValue::Real(95.0_f64.to_radians())),
        ];
        let mut cen_scan = OsnapScanner::new([1.0, 0.0, 0.0], "CEN", Some(25.0)).unwrap();
        assert!(!cen_scan.can_box_cull());
        cen_scan.visit_records(&arc);
        let pt = cen_scan.finish().expect("CEN snap should hit arc center");
        assert!(pt[0].abs() < 1e-6 && pt[1].abs() < 1e-6);
    }
}

