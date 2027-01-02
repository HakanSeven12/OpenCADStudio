//! Express Tools (`acet-*`) string, list, geometry, and file utility functions.

use crate::ast::Value;
use crate::env::Env;
use crate::error::LispError;

fn expect_str<'a>(val: &'a Value) -> Result<&'a str, LispError> {
    match val {
        Value::Str(s) => Ok(s.as_str()),
        other => Err(LispError::TypeError {
            expected: "string",
            actual: other.to_string(),
        }),
    }
}

fn expect_f64(val: &Value) -> Result<f64, LispError> {
    match val {
        Value::Int(i) => Ok(*i as f64),
        Value::Real(r) if r.is_finite() => Ok(*r),
        Value::Real(r) => Err(LispError::Eval(format!("Expected finite number, got {r}"))),
        other => Err(LispError::TypeError {
            expected: "number",
            actual: other.to_string(),
        }),
    }
}

fn expect_pt(val: &Value) -> Result<(Vec<f64>, bool), LispError> {
    let items = val.to_vec().ok_or_else(|| LispError::TypeError {
        expected: "point list",
        actual: val.to_string(),
    })?;
    if items.len() < 2 || items.len() > 3 {
        return Err(LispError::TypeError {
            expected: "2D or 3D point list",
            actual: val.to_string(),
        });
    }
    let mut coords = Vec::with_capacity(3);
    for item in &items {
        coords.push(expect_f64(item)?);
    }
    let is_3d = coords.len() == 3;
    if !is_3d {
        coords.push(0.0);
    }
    Ok((coords, is_3d))
}

fn pt_value(v: [f64; 3], is_3d: bool) -> Value {
    if is_3d {
        Value::from_slice(&[Value::Real(v[0]), Value::Real(v[1]), Value::Real(v[2])])
    } else {
        Value::from_slice(&[Value::Real(v[0]), Value::Real(v[1])])
    }
}

fn values_equal_fuzz(a: &Value, b: &Value, fuzz: f64) -> bool {
    match (a, b) {
        (Value::Real(x), Value::Real(y)) => (x - y).abs() <= fuzz,
        (Value::Int(x), Value::Real(y)) | (Value::Real(y), Value::Int(x)) => {
            (*x as f64 - y).abs() <= fuzz
        }
        (Value::Cons(ca), Value::Cons(cb)) => {
            values_equal_fuzz(&ca.car, &cb.car, fuzz) && values_equal_fuzz(&ca.cdr, &cb.cdr, fuzz)
        }
        _ => a == b,
    }
}

fn expect_list_vec(val: &Value) -> Result<Vec<Value>, LispError> {
    match val {
        Value::Nil => Ok(Vec::new()),
        Value::Cons(_) => val.to_vec().ok_or_else(|| LispError::TypeError {
            expected: "proper list",
            actual: val.to_string(),
        }),
        other => Err(LispError::TypeError {
            expected: "list",
            actual: other.to_string(),
        }),
    }
}

pub fn register(env: &mut Env) {
    // -----------------------------------------------------------------------
    // String utilities
    // -----------------------------------------------------------------------

    // (acet-str-replace find replace str [ignore-case [reg-exp [count]]])
    env.def_subr("ACET-STR-REPLACE", |args, _| {
        if args.len() < 3 || args.len() > 6 {
            return Err(LispError::WrongArgCount {
                expected: "3 to 6 (find replace str [ignore-case [reg-exp [count]]])",
                actual: args.len(),
            });
        }
        let find = expect_str(&args[0])?;
        let repl = expect_str(&args[1])?;
        let text = expect_str(&args[2])?;
        let ignore_case = args.get(3).is_some_and(|v| !v.is_nil());
        let use_regex = args.get(4).is_some_and(|v| !v.is_nil());
        // A count of 0 is the same as none: all of them.
        let max_count: Option<usize> = match args.get(5) {
            None | Some(Value::Nil | Value::Int(0)) => None,
            Some(Value::Int(n)) if *n > 0 => Some(*n as usize),
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "non-negative integer or nil",
                    actual: other.to_string(),
                })
            }
        };
        if use_regex {
            let out = crate::builtins::acet_regex::replace_regex(
                find,
                repl,
                text,
                ignore_case,
                max_count,
            )?;
            return Ok(Value::Str(out));
        }
        if find.is_empty() {
            return Ok(Value::Str(text.to_string()));
        }
        if !ignore_case {
            let result = match max_count {
                Some(n) => text.replacen(find, repl, n),
                None => text.replace(find, repl),
            };
            return Ok(Value::Str(result));
        }
        // Case-insensitive literal replacement preserving original casing of unmatched text.
        let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
        let find_lower: Vec<char> = find.chars().map(lower).collect();
        let text_chars: Vec<char> = text.chars().collect();
        let lower_chars: Vec<char> = text_chars.iter().copied().map(lower).collect();
        let flen = find_lower.len();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        let mut replaced = 0usize;
        while i < text_chars.len() {
            let can_replace = max_count.map_or(true, |lim| replaced < lim);
            if can_replace
                && i + flen <= lower_chars.len()
                && lower_chars[i..i + flen] == find_lower[..]
            {
                out.push_str(repl);
                i += flen;
                replaced += 1;
            } else {
                out.push(text_chars[i]);
                i += 1;
            }
        }
        Ok(Value::Str(out))
    });

    // (acet-str-to-list delim str)
    env.def_subr("ACET-STR-TO-LIST", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (delim str)",
                actual: args.len(),
            });
        }
        let delim = expect_str(&args[0])?;
        let text = expect_str(&args[1])?;
        if text.is_empty() {
            return Ok(Value::Nil);
        }
        let parts: Vec<Value> = if delim.is_empty() {
            text.chars().map(|c| Value::Str(c.to_string())).collect()
        } else {
            text.split(delim).map(|s| Value::Str(s.to_string())).collect()
        };
        Ok(Value::from_slice(&parts))
    });

    // (acet-str-lr-trim chars str)
    env.def_subr("ACET-STR-LR-TRIM", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (chars str)",
                actual: args.len(),
            });
        }
        let chars: Vec<char> = expect_str(&args[0])?.chars().collect();
        let text = expect_str(&args[1])?;
        Ok(Value::Str(text.trim_matches(chars.as_slice()).to_string()))
    });

    // (acet-str-space-trim str)
    env.def_subr("ACET-STR-SPACE-TRIM", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (str)",
                actual: args.len(),
            });
        }
        Ok(Value::Str(expect_str(&args[0])?.trim().to_string()))
    });

    // -----------------------------------------------------------------------
    // List & association-list utilities
    // -----------------------------------------------------------------------

    // (acet-list-remove-duplicates lst [fuzz])
    env.def_subr("ACET-LIST-REMOVE-DUPLICATES", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (list [fuzz])",
                actual: args.len(),
            });
        }
        let items = expect_list_vec(&args[0])?;
        let fuzz = match args.get(1) {
            None | Some(Value::Nil) => 0.0,
            Some(v) => expect_f64(v)?.abs(),
        };
        let mut out: Vec<Value> = Vec::with_capacity(items.len());
        for item in items {
            if !out.iter().any(|e| values_equal_fuzz(e, &item, fuzz)) {
                out.push(item);
            }
        }
        Ok(Value::from_slice(&out))
    });

    // (acet-list-remove-nth n lst)
    env.def_subr("ACET-LIST-REMOVE-NTH", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (index list)",
                actual: args.len(),
            });
        }
        let idx = match &args[0] {
            Value::Int(n) => *n,
            other => {
                return Err(LispError::TypeError {
                    expected: "integer",
                    actual: other.to_string(),
                })
            }
        };
        let mut items = expect_list_vec(&args[1])?;
        if idx >= 0 && (idx as usize) < items.len() {
            items.remove(idx as usize);
        }
        Ok(Value::from_slice(&items))
    });

    // (acet-list-put-nth val lst n)
    env.def_subr("ACET-LIST-PUT-NTH", |args, _| {
        if args.len() != 3 {
            return Err(LispError::WrongArgCount {
                expected: "3 (value list index)",
                actual: args.len(),
            });
        }
        let mut items = expect_list_vec(&args[1])?;
        let idx = match &args[2] {
            Value::Int(n) => *n,
            other => {
                return Err(LispError::TypeError {
                    expected: "integer",
                    actual: other.to_string(),
                })
            }
        };
        if idx >= 0 && (idx as usize) < items.len() {
            items[idx as usize] = args[0].clone();
        }
        Ok(Value::from_slice(&items))
    });

    // (acet-list-m-assoc key alist)
    env.def_subr("ACET-LIST-M-ASSOC", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (key alist)",
                actual: args.len(),
            });
        }
        let key = &args[0];
        let items = expect_list_vec(&args[1])?;
        let matches: Vec<Value> = items
            .into_iter()
            .filter(|item| matches!(item, Value::Cons(c) if &c.car == key))
            .collect();
        Ok(Value::from_slice(&matches))
    });

    // (acet-list-assoc-put new-pair alist)
    env.def_subr("ACET-LIST-ASSOC-PUT", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (new-pair alist)",
                actual: args.len(),
            });
        }
        let key = match &args[0] {
            Value::Cons(c) => &c.car,
            other => {
                return Err(LispError::TypeError {
                    expected: "cons pair",
                    actual: other.to_string(),
                })
            }
        };
        let mut items = expect_list_vec(&args[1])?;
        let mut replaced = false;
        for item in &mut items {
            if matches!(item, Value::Cons(c) if &c.car == key) {
                *item = args[0].clone();
                replaced = true;
                break;
            }
        }
        if !replaced {
            items.push(args[0].clone());
        }
        Ok(Value::from_slice(&items))
    });

    // (acet-list-assoc-remove key alist)
    env.def_subr("ACET-LIST-ASSOC-REMOVE", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (key alist)",
                actual: args.len(),
            });
        }
        let key = &args[0];
        let items = expect_list_vec(&args[1])?;
        let kept: Vec<Value> = items
            .into_iter()
            .filter(|item| !matches!(item, Value::Cons(c) if &c.car == key))
            .collect();
        Ok(Value::from_slice(&kept))
    });

    // -----------------------------------------------------------------------
    // Geometry utilities
    // -----------------------------------------------------------------------

    // (acet-geom-midpoint p1 p2), under both of its names
    for name in ["ACET-GEOM-MIDPOINT", "ACET-GEOM-MID-POINT"] {
        env.def_subr(name, |args, _| {
            if args.len() != 2 {
                return Err(LispError::WrongArgCount {
                    expected: "2 (pt1 pt2)",
                    actual: args.len(),
                });
            }
            let (p1, d1) = expect_pt(&args[0])?;
            let (p2, d2) = expect_pt(&args[1])?;
            Ok(pt_value(
                [(p1[0] + p2[0]) * 0.5, (p1[1] + p2[1]) * 0.5, (p1[2] + p2[2]) * 0.5],
                d1 && d2,
            ))
        });
    }

    // (acet-geom-vector-add v1 v2)
    env.def_subr("ACET-GEOM-VECTOR-ADD", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (v1 v2)", actual: args.len() });
        }
        let (v1, d1) = expect_pt(&args[0])?;
        let (v2, d2) = expect_pt(&args[1])?;
        Ok(pt_value([v1[0] + v2[0], v1[1] + v2[1], v1[2] + v2[2]], d1 || d2))
    });

    // (acet-geom-vector-scale v scale)
    env.def_subr("ACET-GEOM-VECTOR-SCALE", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (v scale)", actual: args.len() });
        }
        let (v, _) = expect_pt(&args[0])?;
        let s = expect_f64(&args[1])?;
        Ok(pt_value([v[0] * s, v[1] * s, v[2] * s], true))
    });

    // (acet-geom-delta-vector p1 p2) -> p2 - p1
    env.def_subr("ACET-GEOM-DELTA-VECTOR", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (p1 p2)", actual: args.len() });
        }
        let (p1, _) = expect_pt(&args[0])?;
        let (p2, _) = expect_pt(&args[1])?;
        Ok(pt_value([p2[0] - p1[0], p2[1] - p1[1], p2[2] - p1[2]], true))
    });

    // (acet-geom-unit-vector p1 p2)
    env.def_subr("ACET-GEOM-UNIT-VECTOR", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (p1 p2)", actual: args.len() });
        }
        let (p1, d1) = expect_pt(&args[0])?;
        let (p2, d2) = expect_pt(&args[1])?;
        let dx = p2[0] - p1[0];
        let dy = p2[1] - p1[1];
        let dz = p2[2] - p1[2];
        let len = (dx * dx + dy * dy + dz * dz).sqrt();
        if len <= 1e-12 {
            return Err(LispError::Eval("acet-geom-unit-vector: points must be distinct".into()));
        }
        Ok(pt_value([dx / len, dy / len, dz / len], d1 || d2))
    });

    // (acet-geom-cross-product v1 v2)
    env.def_subr("ACET-GEOM-CROSS-PRODUCT", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (v1 v2)", actual: args.len() });
        }
        let (a, _) = expect_pt(&args[0])?;
        let (b, _) = expect_pt(&args[1])?;
        Ok(pt_value(
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ],
            true,
        ))
    });

    // (acet-geom-list-extents pt-list) -> (min-pt max-pt)
    env.def_subr("ACET-GEOM-LIST-EXTENTS", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (pt-list)",
                actual: args.len(),
            });
        }
        let pts = expect_list_vec(&args[0])?;
        if pts.is_empty() {
            return Ok(Value::Nil);
        }
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        let mut all_3d = true;
        for pv in &pts {
            let (p, d) = expect_pt(pv)?;
            all_3d &= d;
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        Ok(Value::from_slice(&[pt_value(min, all_3d), pt_value(max, all_3d)]))
    });

    // (acet-geom-point-inside pt pt-list distance)
    // Scripts give the third argument as a length beyond the outline as well as
    // a small tolerance. Only what a tolerance can be widens the outline.
    env.def_subr("ACET-GEOM-POINT-INSIDE", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (pt pt-list [fuzz])",
                actual: args.len(),
            });
        }
        let (pt, _) = expect_pt(&args[0])?;
        let poly_vals = expect_list_vec(&args[1])?;
        let fuzz = match args.get(2) {
            None | Some(Value::Nil) => 1e-6,
            Some(v) => expect_f64(v)?.abs().min(1e-6),
        };
        if poly_vals.len() < 3 {
            return Ok(Value::Nil);
        }
        let mut poly = Vec::with_capacity(poly_vals.len());
        for pv in &poly_vals {
            let (p, _) = expect_pt(pv)?;
            poly.push([p[0], p[1]]);
        }
        let (px, py) = (pt[0], pt[1]);
        let n = poly.len();
        // Check boundary proximity first.
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let len_sq = dx * dx + dy * dy;
            let dist = if len_sq <= 1e-18 {
                (px - a[0]).hypot(py - a[1])
            } else {
                let t = (((px - a[0]) * dx + (py - a[1]) * dy) / len_sq).clamp(0.0, 1.0);
                (px - (a[0] + t * dx)).hypot(py - (a[1] + t * dy))
            };
            if dist <= fuzz {
                return Ok(Value::T);
            }
        }
        // Standard ray-casting test.
        let mut inside = false;
        let mut j = n - 1;
        for i in 0..n {
            let (xi, yi) = (poly[i][0], poly[i][1]);
            let (xj, yj) = (poly[j][0], poly[j][1]);
            if ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi) {
                inside = !inside;
            }
            j = i;
        }
        Ok(if inside { Value::T } else { Value::Nil })
    });

    // -----------------------------------------------------------------------
    // File utilities (cross-platform)
    // -----------------------------------------------------------------------

    // (acet-file-cwd)
    env.def_subr("ACET-FILE-CWD", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        match std::env::current_dir() {
            Ok(p) => Ok(Value::Str(p.to_string_lossy().into_owned())),
            Err(_) => Ok(Value::Nil),
        }
    });

    // (acet-file-remove path [ignore-read-only])
    env.def_subr("ACET-FILE-REMOVE", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (path [ignore-read-only])",
                actual: args.len(),
            });
        }
        let path = expect_str(&args[0])?;
        let force = args.get(1).is_some_and(|v| !v.is_nil());
        Ok(if remove_file(path, force).is_ok() { Value::T } else { Value::Nil })
    });

    // (acet-file-backup path): a copy beside the file, for acet-file-backup-delete
    env.def_subr("ACET-FILE-BACKUP", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (path)", actual: args.len() });
        }
        let backup = format!("{}_bak", expect_str(&args[0])?);
        if std::fs::copy(expect_str(&args[0])?, &backup).is_ok() {
            BACKUPS.lock().unwrap_or_else(|e| e.into_inner()).push(backup);
        }
        Ok(Value::Nil)
    });

    // (acet-file-backup-delete): removes the copies acet-file-backup made
    env.def_subr("ACET-FILE-BACKUP-DELETE", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        for backup in BACKUPS.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
            let _ = remove_file(&backup, true);
        }
        Ok(Value::Nil)
    });
}

/// The copies `acet-file-backup` made in this session.
static BACKUPS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// A read-only file stays, unless `force`. Unix would remove it either way.
fn remove_file(path: &str, force: bool) -> std::io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    if permissions.readonly() {
        if !force {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        if cfg!(windows) {
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            std::fs::set_permissions(path, permissions)?;
        }
    }
    std::fs::remove_file(path)
}
