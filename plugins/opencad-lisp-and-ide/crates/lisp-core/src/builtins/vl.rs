use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use crate::ast::{Symbol, Value};
use crate::env::Env;
use crate::error::LispError;

thread_local! {
    /// The blackboard, shared by the environments of all drawings.
    static BLACKBOARD: RefCell<HashMap<Symbol, Value>> = RefCell::new(HashMap::new());
}

fn symbol_arg<'a>(args: &'a [Value], count: usize, expected: &'static str) -> Result<&'a Symbol, LispError> {
    if args.len() != count {
        return Err(LispError::WrongArgCount { expected, actual: args.len() });
    }
    match &args[0] {
        Value::Sym(sym) => Ok(sym),
        other => Err(LispError::TypeError { expected: "symbol", actual: other.to_string() }),
    }
}

/// The outermost environment: the drawing's own variables, below any local.
fn document_env(env: &Rc<RefCell<Env>>) -> Rc<RefCell<Env>> {
    let mut root = env.clone();
    loop {
        let parent = root.borrow().parent.clone();
        match parent {
            Some(env) => root = env,
            None => return root,
        }
    }
}

pub fn register(env: &mut Env) {
    // ── Namespaces ────────────────────────────────────────────────────────────

    env.def_subr("VL-BB-SET", |args, _| {
        let sym = symbol_arg(args, 2, "2 (sym value)")?;
        BLACKBOARD.with(|bb| bb.borrow_mut().insert(sym.clone(), args[1].clone()));
        Ok(args[1].clone())
    });

    env.def_subr("VL-BB-REF", |args, _| {
        let sym = symbol_arg(args, 1, "1 (sym)")?;
        Ok(BLACKBOARD.with(|bb| bb.borrow().get(sym).cloned()).unwrap_or(Value::Nil))
    });

    env.def_subr("VL-DOC-SET", |args, env_rc| {
        let sym = symbol_arg(args, 2, "2 (sym value)")?;
        document_env(env_rc).borrow_mut().set_local(sym.clone(), args[1].clone());
        Ok(args[1].clone())
    });

    env.def_subr("VL-DOC-REF", |args, env_rc| {
        let sym = symbol_arg(args, 1, "1 (sym)")?;
        let value = document_env(env_rc).borrow().get(sym);
        Ok(value.unwrap_or(Value::Nil))
    });

    // ── Extended LISP String Utilities ────────────────────────────────────────

    env.def_subr("VL-STRING-SEARCH", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "2 or 3", actual: args.len() });
        }
        let pattern = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "pattern string", actual: other.to_string() }),
        };
        let string = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "target string", actual: other.to_string() }),
        };
        let start_pos = match args.get(2) {
            None | Some(Value::Nil) => 0usize,
            Some(Value::Int(n)) => *n.max(&0) as usize,
            Some(other) => return Err(LispError::TypeError { expected: "integer start position", actual: other.to_string() }),
        };
        let char_count = string.chars().count();
        if start_pos > char_count {
            return Err(LispError::Eval(format!("bad argument value: string position out of range {start_pos}")));
        }
        // The reference finds the empty pattern at the end of the string.
        if pattern.is_empty() {
            return Ok(Value::Int(char_count as i64));
        }

        let start_byte = match string.char_indices().nth(start_pos) {
            Some((b, _)) => b,
            None => {
                return if pattern.is_empty() && start_pos == string.chars().count() {
                    Ok(Value::Int(start_pos as i64))
                } else {
                    Ok(Value::Nil)
                };
            }
        };

        if let Some(rel_byte) = string[start_byte..].find(pattern.as_str()) {
            let char_idx = string[..start_byte + rel_byte].chars().count();
            Ok(Value::Int(char_idx as i64))
        } else {
            Ok(Value::Nil)
        }
    });

    env.def_subr("VL-STRING-POSITION", |args, _| {
        if args.len() < 2 || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "2 to 4 (char-code str [start-pos [from-end-p]])",
                actual: args.len(),
            });
        }
        let target_code = match &args[0] {
            Value::Int(n) => *n,
            other => {
                return Err(LispError::TypeError {
                    expected: "integer character code",
                    actual: other.to_string(),
                })
            }
        };
        let target_ch = u32::try_from(target_code).ok().and_then(char::from_u32);
        let string = match &args[1] {
            Value::Str(s) => s,
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        let chars: Vec<char> = string.chars().collect();
        let from_end = args.get(3).is_some_and(|v| v.is_truthy());
        let Some(ch) = target_ch else {
            return Ok(Value::Nil);
        };
        let start = match args.get(2) {
            None | Some(Value::Nil) => 0usize,
            Some(Value::Int(n)) if *n >= 0 => *n as usize,
            Some(Value::Int(_)) => 0usize,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "integer start position or nil",
                    actual: other.to_string(),
                })
            }
        };
        if start >= chars.len() {
            return Ok(Value::Nil);
        }
        if from_end {
            for idx in (start..chars.len()).rev() {
                if chars[idx] == ch {
                    return Ok(Value::Int(idx as i64));
                }
            }
            Ok(Value::Nil)
        } else {
            for (idx, &c) in chars.iter().enumerate().skip(start) {
                if c == ch {
                    return Ok(Value::Int(idx as i64));
                }
            }
            Ok(Value::Nil)
        }
    });

    env.def_subr("VL-STRING-ELT", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (str pos)",
                actual: args.len(),
            });
        }
        let string = match &args[0] {
            Value::Str(s) => s,
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        let pos = match &args[1] {
            Value::Int(n) if *n >= 0 => *n as usize,
            Value::Int(n) => {
                return Err(LispError::Eval(format!(
                    "vl-string-elt index out of bounds: {n}"
                )))
            }
            other => {
                return Err(LispError::TypeError {
                    expected: "integer index",
                    actual: other.to_string(),
                })
            }
        };
        string
            .chars()
            .nth(pos)
            .map(|c| Value::Int(c as i64))
            .ok_or_else(|| LispError::Eval(format!("vl-string-elt index out of bounds: {pos}")))
    });

    env.def_subr("VL-STRING-MISMATCH", |args, _| {
        if args.len() < 2 || args.len() > 5 {
            return Err(LispError::WrongArgCount {
                expected: "2 to 5 (str1 str2 [pos1 [pos2 [ignore-case-p]]])",
                actual: args.len(),
            });
        }
        let s1 = match &args[0] {
            Value::Str(s) => s,
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        let s2 = match &args[1] {
            Value::Str(s) => s,
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        let pos1 = match args.get(2) {
            None | Some(Value::Nil) => 0usize,
            Some(Value::Int(n)) if *n >= 0 => *n as usize,
            Some(Value::Int(_)) => 0usize,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "integer pos1",
                    actual: other.to_string(),
                })
            }
        };
        let pos2 = match args.get(3) {
            None | Some(Value::Nil) => 0usize,
            Some(Value::Int(n)) if *n >= 0 => *n as usize,
            Some(Value::Int(_)) => 0usize,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "integer pos2",
                    actual: other.to_string(),
                })
            }
        };
        let ignore_case = args.get(4).is_some_and(|v| v.is_truthy());
        let mut count = 0i64;
        for (c1, c2) in s1.chars().skip(pos1).zip(s2.chars().skip(pos2)) {
            let eq = if ignore_case {
                c1.to_ascii_lowercase() == c2.to_ascii_lowercase()
            } else {
                c1 == c2
            };
            if eq {
                count += 1;
            } else {
                break;
            }
        }
        Ok(Value::Int(count))
    });

    env.def_subr("SNVALID", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount {
                expected: "1 or 2 (sym-name [flag])",
                actual: args.len(),
            });
        }
        let name = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        let allow_bar = match args.get(1) {
            None | Some(Value::Nil) | Some(Value::Int(0)) => false,
            Some(Value::Int(_)) => true,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "integer",
                    actual: other.to_string(),
                })
            }
        };
        if name.is_empty() || name.len() > 255 || name.starts_with(' ') || name.ends_with(' ') {
            return Ok(Value::Nil);
        }
        if allow_bar && (name.starts_with('|') || name.ends_with('|') || name.matches('|').count() > 1) {
            return Ok(Value::Nil);
        }
        for ch in name.chars() {
            if ch.is_control()
                || matches!(
                    ch,
                    '<' | '>' | '/' | '\\' | '"' | ':' | ';' | '?' | '*' | ',' | '=' | '`'
                )
                || (ch == '|' && !allow_bar)
            {
                return Ok(Value::Nil);
            }
        }
        Ok(Value::T)
    });

    env.def_subr("ACAD_STRLSORT", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (string-list)",
                actual: args.len(),
            });
        }
        if args[0].is_nil() {
            return Ok(Value::Nil);
        }
        let items = args[0].to_vec().ok_or_else(|| LispError::TypeError {
            expected: "list of strings",
            actual: args[0].to_string(),
        })?;
        let mut strings = Vec::with_capacity(items.len());
        for item in items.into_iter().rev() {
            match item {
                Value::Str(s) => strings.push((s.to_lowercase(), s)),
                _ => return Ok(Value::Nil),
            }
        }
        let strings = stable_sort(strings, &mut |a, b| Ok(a.0 < b.0))?;
        let vals: Vec<Value> = strings.into_iter().map(|(_, s)| Value::Str(s)).collect();
        Ok(Value::from_slice(&vals))
    });

    env.def_subr("VL-STRING-SUBST", |args, _| {
        if args.len() < 3 || args.len() > 4 {
            return Err(LispError::WrongArgCount { expected: "3 or 4", actual: args.len() });
        }
        let new_str = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "new string", actual: other.to_string() }),
        };
        let pattern = match &args[1] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "pattern string", actual: other.to_string() }),
        };
        let string = match &args[2] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "target string", actual: other.to_string() }),
        };
        let start_pos = match args.get(3) {
            None | Some(Value::Nil) => 0usize,
            Some(Value::Int(n)) => *n.max(&0) as usize,
            Some(other) => return Err(LispError::TypeError { expected: "integer start position", actual: other.to_string() }),
        };

        // The reference puts the new text at the end for an empty pattern.
        if pattern.is_empty() {
            return Ok(Value::Str(format!("{string}{new_str}")));
        }
        let Some((start_byte, _)) = string.char_indices().nth(start_pos) else {
            return Ok(Value::Str(string.clone()));
        };

        let prefix = &string[..start_byte];
        let remainder = &string[start_byte..];

        if let Some(pos) = remainder.find(pattern) {
            let mut result = String::with_capacity(string.len() + new_str.len());
            result.push_str(prefix);
            result.push_str(&remainder[..pos]);
            result.push_str(new_str);
            result.push_str(&remainder[pos + pattern.len()..]);
            Ok(Value::Str(result))
        } else {
            Ok(Value::Str(string.clone()))
        }
    });

    env.def_subr("VL-STRING-TRIM", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let char_set = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "char set string", actual: other.to_string() }),
        };
        let string = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "target string", actual: other.to_string() }),
        };
        let trimmed = string.trim_matches(|c| char_set.contains(c));
        Ok(Value::Str(trimmed.to_string()))
    });

    env.def_subr("VL-STRING-LEFT-TRIM", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let char_set = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "char set string", actual: other.to_string() }),
        };
        let string = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "target string", actual: other.to_string() }),
        };
        let trimmed = string.trim_start_matches(|c| char_set.contains(c));
        Ok(Value::Str(trimmed.to_string()))
    });

    env.def_subr("VL-STRING-RIGHT-TRIM", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let char_set = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "char set string", actual: other.to_string() }),
        };
        let string = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "target string", actual: other.to_string() }),
        };
        let trimmed = string.trim_end_matches(|c| char_set.contains(c));
        Ok(Value::Str(trimmed.to_string()))
    });

    env.def_subr("VL-STRING-TRANSLATE", |args, _| {
        if args.len() != 3 {
            return Err(LispError::WrongArgCount { expected: "3 (from-str to-str str)", actual: args.len() });
        }
        let from_str = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        let to_str = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        let target = match &args[2] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };

        let from_chars: Vec<char> = from_str.chars().collect();
        let to_chars: Vec<char> = to_str.chars().collect();

        let mut result = String::with_capacity(target.len());
        for c in target.chars() {
            if let Some(pos) = from_chars.iter().position(|&fc| fc == c) {
                if pos < to_chars.len() {
                    result.push(to_chars[pos]);
                } else {
                    result.push(c);
                }
            } else {
                result.push(c);
            }
        }
        Ok(Value::Str(result))
    });

    env.def_subr("VL-STRING->LIST", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(s) => {
                // One code per character, as ascii and vl-string-elt give it.
                let list: Vec<Value> = s.chars().map(|c| Value::Int(c as u32 as i64)).collect();
                Ok(Value::from_slice(&list))
            }
            other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        }
    });

    env.def_subr("VL-LIST->STRING", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        if let Some(items) = args[0].to_vec() {
            let mut out = String::new();
            for item in items {
                match item {
                    // The reference drops a 0 code.
                    Value::Int(0) => {}
                    Value::Int(n) => {
                        let ch = u32::try_from(n)
                            .ok()
                            .and_then(char::from_u32)
                            .ok_or_else(|| LispError::Eval(format!("invalid character code: {n}")))?;
                        out.push(ch);
                    }
                    other => return Err(LispError::TypeError { expected: "integer character code", actual: other.to_string() }),
                }
            }
            Ok(Value::Str(out))
        } else if args[0].is_nil() {
            Ok(Value::Str(String::new()))
        } else {
            Err(LispError::TypeError { expected: "list of integer character codes", actual: args[0].to_string() })
        }
    });

    env.def_subr("VL-PRIN1-TO-STRING", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        Ok(Value::Str(format!("{}", args[0])))
    });

    env.def_subr("VL-PRINC-TO-STRING", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(s) => Ok(Value::Str(s.clone())),
            other => Ok(Value::Str(format!("{}", other))),
        }
    });

    env.def_subr("VL-SYMBOL-NAME", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Sym(s) => Ok(Value::Str(s.to_string())),
            Value::T => Ok(Value::Str("T".to_string())),
            other => Err(LispError::TypeError { expected: "symbol", actual: other.to_string() }),
        }
    });

    // ── Extended LISP List Utilities ─────────────────────────────────────────

    env.def_subr("VL-REMOVE", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        if args[1].is_nil() {
            return Ok(Value::Nil);
        }
        let item = &args[0];
        let mut filtered = Vec::new();
        let mut curr = &args[1];
        while let Value::Cons(c) = curr {
            if &c.car != item {
                filtered.push(c.car.clone());
            }
            curr = &c.cdr;
        }
        if !curr.is_nil() {
            if matches!(args[1], Value::Cons(_)) {
                return Err(crate::builtins::list::bad_list(&args[1]));
            }
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        Ok(Value::from_slice(&filtered))
    });

    env.def_subr("VL-REMOVE-IF", |args, env_rc| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        if args[1].is_nil() {
            return Ok(Value::Nil);
        }
        if !matches!(args[1], Value::Cons(_)) {
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        let pred = crate::eval::resolve_callable(&args[0], env_rc)?;
        let mut filtered = Vec::new();
        let mut curr = &args[1];
        while let Value::Cons(c) = curr {
            let res = crate::eval::apply(&pred, std::slice::from_ref(&c.car), env_rc)?;
            if !res.is_truthy() {
                filtered.push(c.car.clone());
            }
            curr = &c.cdr;
        }
        if !curr.is_nil() {
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        Ok(Value::from_slice(&filtered))
    });

    env.def_subr("VL-REMOVE-IF-NOT", |args, env_rc| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        if args[1].is_nil() {
            return Ok(Value::Nil);
        }
        if !matches!(args[1], Value::Cons(_)) {
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        let pred = crate::eval::resolve_callable(&args[0], env_rc)?;
        let mut filtered = Vec::new();
        let mut curr = &args[1];
        while let Value::Cons(c) = curr {
            let res = crate::eval::apply(&pred, std::slice::from_ref(&c.car), env_rc)?;
            if res.is_truthy() {
                filtered.push(c.car.clone());
            }
            curr = &c.cdr;
        }
        if !curr.is_nil() {
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        Ok(Value::from_slice(&filtered))
    });

    env.def_subr("VL-POSITION", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        if args[1].is_nil() {
            return Ok(Value::Nil);
        }
        if !matches!(args[1], Value::Cons(_)) {
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        let item = &args[0];
        let mut idx: i64 = 0;
        let mut curr = &args[1];
        while let Value::Cons(c) = curr {
            // An integer never matches a real here, unlike in member.
            let same_kind = !matches!(
                (item, &c.car),
                (Value::Int(_), Value::Real(_)) | (Value::Real(_), Value::Int(_))
            );
            if same_kind && &c.car == item {
                return Ok(Value::Int(idx));
            }
            idx += 1;
            curr = &c.cdr;
        }
        if !curr.is_nil() {
            return Err(crate::builtins::list::bad_list(&args[1]));
        }
        Ok(Value::Nil)
    });

    env.def_subr("VL-SORT", |args, env_rc| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let mut list = match args[0].to_vec() {
            Some(v) => v,
            None => if args[0].is_nil() { return Ok(Value::Nil); } else {
                return Err(LispError::TypeError { expected: "list", actual: args[0].to_string() });
            },
        };
        if list.len() <= 1 {
            return Ok(Value::from_slice(&list));
        }
        let comparator = crate::eval::resolve_callable(&args[1], env_rc)?;
        list = stable_sort(list, &mut |a, b| {
            Ok(crate::eval::apply(&comparator, &[a.clone(), b.clone()], env_rc)?.is_truthy())
        })?;
        // The reference drops repeats of the same integer or symbol (not of reals, strings or lists).
        let mut ints = std::collections::HashSet::new();
        let mut syms = std::collections::HashSet::new();
        list.retain(|v| match v {
            Value::Int(n) => ints.insert(*n),
            Value::Sym(s) => syms.insert(*s),
            _ => true,
        });
        Ok(Value::from_slice(&list))
    });

    env.def_subr("VL-SORT-I", |args, env_rc| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let list = match args[0].to_vec() {
            Some(v) => v,
            None => if args[0].is_nil() { return Ok(Value::Nil); } else {
                return Err(LispError::TypeError { expected: "list", actual: args[0].to_string() });
            },
        };
        // Equal elements come out last first, as in the reference.
        let mut indices: Vec<usize> = (0..list.len()).rev().collect();
        if indices.len() > 1 {
            let comparator = crate::eval::resolve_callable(&args[1], env_rc)?;
            indices = stable_sort(indices, &mut |&i, &j| {
                Ok(crate::eval::apply(&comparator, &[list[i].clone(), list[j].clone()], env_rc)?.is_truthy())
            })?;
        }

        let result_vals: Vec<Value> = indices.into_iter().map(|idx| Value::Int(idx as i64)).collect();
        Ok(Value::from_slice(&result_vals))
    });

    env.def_subr("VL-LIST*", |args, _| {
        if args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "at least 1",
                actual: 0,
            });
        }
        let mut acc = args.last().unwrap().clone();
        for item in args[..args.len() - 1].iter().rev() {
            acc = Value::cons(item.clone(), acc);
        }
        Ok(acc)
    });

    env.def_subr("VL-LIST-EXPORT", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        Ok(args[0].clone())
    });

    env.def_subr("VL-LIST-LENGTH", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        if args[0].is_nil() {
            return Ok(Value::Int(0));
        }
        if !matches!(args[0], Value::Cons(_)) {
            return Err(LispError::TypeError { expected: "list", actual: args[0].to_string() });
        }
        let mut len: i64 = 0;
        let mut curr = &args[0];
        while let Value::Cons(c) = curr {
            len += 1;
            curr = &c.cdr;
        }
        if curr.is_nil() {
            Ok(Value::Int(len))
        } else {
            // Standard Visual LISP: dotted / improper list returns nil (not an error)
            Ok(Value::Nil)
        }
    });

    env.def_subr("VL-MEMBER-IF", |args, env_rc| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2 (predicate list)", actual: args.len() }); }
        let mut curr = &args[1];
        if curr.is_nil() {
            return Ok(Value::Nil);
        }
        if !matches!(curr, Value::Cons(_)) {
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        let pred = crate::eval::resolve_callable(&args[0], env_rc)?;
        while let Value::Cons(c) = curr {
            let res = crate::eval::apply(&pred, std::slice::from_ref(&c.car), env_rc)?;
            if res.is_truthy() {
                return Ok(curr.clone());
            }
            curr = &c.cdr;
        }
        if !curr.is_nil() {
            return Err(crate::builtins::list::bad_list(&args[1]));
        }
        Ok(Value::Nil)
    });

    env.def_subr("VL-MEMBER-IF-NOT", |args, env_rc| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2 (predicate list)", actual: args.len() }); }
        let mut curr = &args[1];
        if curr.is_nil() {
            return Ok(Value::Nil);
        }
        if !matches!(curr, Value::Cons(_)) {
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        let pred = crate::eval::resolve_callable(&args[0], env_rc)?;
        while let Value::Cons(c) = curr {
            let res = crate::eval::apply(&pred, std::slice::from_ref(&c.car), env_rc)?;
            if !res.is_truthy() {
                return Ok(curr.clone());
            }
            curr = &c.cdr;
        }
        if !curr.is_nil() {
            return Err(crate::builtins::list::bad_list(&args[1]));
        }
        Ok(Value::Nil)
    });

    env.def_subr("VL-EVERY", |args, env_rc| {
        if args.len() < 2 { return Err(LispError::WrongArgCount { expected: "at least 2", actual: args.len() }); }
        for arg in &args[1..] {
            if !arg.is_nil() && !matches!(arg, Value::Cons(_)) {
                return Err(LispError::TypeError { expected: "list", actual: arg.to_string() });
            }
        }
        if args.len() == 2 {
            let mut curr = &args[1];
            if curr.is_nil() {
                return Ok(Value::T);
            }
            let pred = crate::eval::resolve_callable(&args[0], env_rc)?;
            while let Value::Cons(c) = curr {
                let res = crate::eval::apply(&pred, std::slice::from_ref(&c.car), env_rc)?;
                if !res.is_truthy() {
                    return Ok(Value::Nil);
                }
                curr = &c.cdr;
            }
            if !curr.is_nil() {
                return Err(crate::builtins::list::bad_list(&args[1]));
            }
            return Ok(Value::T);
        }

        let mut cursors: Vec<&Value> = args[1..].iter().collect();
        if cursors.iter().any(|c| c.is_nil()) {
            return Ok(Value::T);
        }
        let pred = crate::eval::resolve_callable(&args[0], env_rc)?;
        let mut call_args = Vec::with_capacity(cursors.len());
        loop {
            call_args.clear();
            for (idx, cursor) in cursors.iter_mut().enumerate() {
                match *cursor {
                    Value::Cons(c) => {
                        call_args.push(c.car.clone());
                        *cursor = &c.cdr;
                    }
                    Value::Nil => return Ok(Value::T),
                    _ => return Err(crate::builtins::list::bad_list(&args[1 + idx])),
                }
            }
            let res = crate::eval::apply(&pred, &call_args, env_rc)?;
            if !res.is_truthy() {
                return Ok(Value::Nil);
            }
        }
    });

    env.def_subr("VL-SOME", |args, env_rc| {
        if args.len() < 2 { return Err(LispError::WrongArgCount { expected: "at least 2", actual: args.len() }); }
        for arg in &args[1..] {
            if !arg.is_nil() && !matches!(arg, Value::Cons(_)) {
                return Err(LispError::TypeError { expected: "list", actual: arg.to_string() });
            }
        }
        if args.len() == 2 {
            let mut curr = &args[1];
            if curr.is_nil() {
                return Ok(Value::Nil);
            }
            let pred = crate::eval::resolve_callable(&args[0], env_rc)?;
            while let Value::Cons(c) = curr {
                let res = crate::eval::apply(&pred, std::slice::from_ref(&c.car), env_rc)?;
                if res.is_truthy() {
                    return Ok(res);
                }
                curr = &c.cdr;
            }
            if !curr.is_nil() {
                return Err(crate::builtins::list::bad_list(&args[1]));
            }
            return Ok(Value::Nil);
        }

        let mut cursors: Vec<&Value> = args[1..].iter().collect();
        if cursors.iter().any(|c| c.is_nil()) {
            return Ok(Value::Nil);
        }
        let pred = crate::eval::resolve_callable(&args[0], env_rc)?;
        let mut call_args = Vec::with_capacity(cursors.len());
        loop {
            call_args.clear();
            for (idx, cursor) in cursors.iter_mut().enumerate() {
                match *cursor {
                    Value::Cons(c) => {
                        call_args.push(c.car.clone());
                        *cursor = &c.cdr;
                    }
                    Value::Nil => return Ok(Value::Nil),
                    _ => return Err(crate::builtins::list::bad_list(&args[1 + idx])),
                }
            }
            let res = crate::eval::apply(&pred, &call_args, env_rc)?;
            if res.is_truthy() {
                return Ok(res);
            }
        }
    });

    // ── Extended LISP File & Path Utilities ──────────────────────────────────

    env.def_subr("VL-FILENAME-BASE", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(p) => {
                if p.ends_with('/') || p.ends_with('\\') {
                    return Ok(Value::Str(String::new()));
                }
                let name = p.rsplit(['/', '\\']).next().unwrap_or("");
                let base = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or("");
                Ok(Value::Str(base.to_string()))
            }
            other => Err(LispError::TypeError { expected: "path string", actual: other.to_string() }),
        }
    });

    env.def_subr("VL-FILENAME-DIRECTORY", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(p) => {
                // A root keeps its separator: "/", "C:\".
                let dir = match p.rfind(['/', '\\']) {
                    None => "",
                    Some(last) => match p[..last].trim_end_matches(['/', '\\']) {
                        "" => &p[..1],
                        drive if drive.len() == 2 && drive.ends_with(':') => &p[..3],
                        dir => dir,
                    },
                };
                Ok(Value::Str(dir.to_string()))
            }
            other => Err(LispError::TypeError { expected: "path string", actual: other.to_string() }),
        }
    });

    env.def_subr("VL-FILENAME-EXTENSION", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(p) => {
                if p.ends_with('/') || p.ends_with('\\') {
                    return Ok(Value::Nil);
                }
                let name = p.rsplit(['/', '\\']).next().unwrap_or("");
                // A name without an extension gives nil.
                Ok(Path::new(name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map_or(Value::Nil, |e| Value::Str(format!(".{e}"))))
            }
            other => Err(LispError::TypeError { expected: "path string", actual: other.to_string() }),
        }
    });

    env.def_subr("VL-FILE-COPY", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "2 or 3 (src dst [append])", actual: args.len() });
        }
        let src = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "source file string", actual: other.to_string() }),
        };
        let dst = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "dest file string", actual: other.to_string() }),
        };

        let append = args.get(2).is_some_and(|v| v.is_truthy());
        if append {
            use std::io::Write;
            // Standard CAD LISP: copying a file onto itself fails instead of appending it to itself
            if let (Ok(s), Ok(d)) = (std::fs::canonicalize(src), std::fs::canonicalize(dst)) {
                if s == d {
                    return Ok(Value::Nil);
                }
            }
            let Ok(bytes) = std::fs::read(src) else {
                return Ok(Value::Nil);
            };
            let Ok(mut out) = std::fs::OpenOptions::new().create(true).append(true).open(dst) else {
                return Ok(Value::Nil);
            };
            match out.write_all(&bytes) {
                Ok(_) => Ok(Value::Int(bytes.len() as i64)),
                Err(_) => Ok(Value::Nil),
            }
        } else {
            // Standard CAD LISP: without append=T, refuse to overwrite an existing destination file
            if Path::new(dst).exists() {
                return Ok(Value::Nil);
            }
            match std::fs::copy(src, dst) {
                Ok(bytes) => Ok(Value::Int(bytes as i64)),
                Err(_) => Ok(Value::Nil),
            }
        }
    });

    env.def_subr("VL-FILE-DELETE", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1 (filename)", actual: args.len() }); }
        let filename = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "filename string", actual: other.to_string() }),
        };
        match std::fs::remove_file(filename) {
            Ok(_) => Ok(Value::T),
            Err(_) => Ok(Value::Nil),
        }
    });

    env.def_subr("VL-FILE-RENAME", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2 (old new)", actual: args.len() }); }
        let old_p = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "old filename string", actual: other.to_string() }),
        };
        let new_p = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "new filename string", actual: other.to_string() }),
        };
        // Standard CAD LISP: fail when the target already exists instead of replacing it
        if Path::new(new_p).exists() {
            return Ok(Value::Nil);
        }
        match std::fs::rename(old_p, new_p) {
            Ok(_) => Ok(Value::T),
            Err(_) => Ok(Value::Nil),
        }
    });

    env.def_subr("VL-FILE-DIRECTORY-P", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (filename)",
                actual: args.len(),
            });
        }
        let filename = match &args[0] {
            Value::Str(s) => s,
            other => {
                return Err(LispError::TypeError {
                    expected: "filename string",
                    actual: other.to_string(),
                })
            }
        };
        if Path::new(filename).is_dir() {
            Ok(Value::T)
        } else {
            Ok(Value::Nil)
        }
    });

    env.def_subr("VL-FILENAME-MKTEMP", |args, _| {
        use std::sync::atomic::{AtomicU64, Ordering};
        static MKTEMP_SEQ: AtomicU64 = AtomicU64::new(1);

        if args.len() > 3 {
            return Err(LispError::WrongArgCount {
                expected: "0 to 3 ([pattern [directory [extension]]])",
                actual: args.len(),
            });
        }
        let pattern = match args.first() {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) if !s.is_empty() => Some(s.as_str()),
            Some(Value::Str(_)) => None,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "pattern string or nil",
                    actual: other.to_string(),
                })
            }
        };
        let directory = match args.get(1) {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) if !s.is_empty() => Some(s.as_str()),
            Some(Value::Str(_)) => None,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "directory string or nil",
                    actual: other.to_string(),
                })
            }
        };
        let extension = match args.get(2) {
            None | Some(Value::Nil) => None,
            Some(Value::Str(s)) if !s.is_empty() => Some(s.as_str()),
            Some(Value::Str(_)) => None,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "extension string or nil",
                    actual: other.to_string(),
                })
            }
        };

        let pat_path = pattern.map(Path::new);
        let dir_buf = if let Some(d) = directory {
            std::path::PathBuf::from(d)
        } else if let Some(parent) = pat_path.and_then(|p| p.parent()).filter(|p| !p.as_os_str().is_empty()) {
            parent.to_path_buf()
        } else {
            std::env::temp_dir()
        };
        let stem = pat_path
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("ocs");
        let ext_raw = extension
            .or_else(|| pat_path.and_then(|p| p.extension()).and_then(|e| e.to_str()))
            .unwrap_or(".tmp");
        let ext = if ext_raw.starts_with('.') {
            ext_raw.to_string()
        } else {
            format!(".{ext_raw}")
        };
        let pid = std::process::id();
        let seq = MKTEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = dir_buf.join(format!("{stem}_{pid}_{seq}{ext}"));
        Ok(Value::Str(candidate.to_string_lossy().into_owned()))
    });

    env.def_subr("TERPRI", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "0",
                actual: args.len(),
            });
        }
        crate::write_output("\n");
        Ok(Value::Nil)
    });

    env.def_subr("TEXTPAGE", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "0",
                actual: args.len(),
            });
        }
        Ok(Value::Nil)
    });

    env.def_subr("VL-FILE-SIZE", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1 (filename)", actual: args.len() }); }
        let filename = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "filename string", actual: other.to_string() }),
        };
        match std::fs::metadata(filename) {
            Ok(m) => Ok(Value::Int(if m.is_dir() { 0 } else { m.len() as i64 })),
            Err(_) => Ok(Value::Nil),
        }
    });

    env.def_subr("VL-FILE-SYSTIME", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1 (filename)", actual: args.len() }); }
        let filename = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "filename string", actual: other.to_string() }),
        };
        // The reference lists the local time the file was last written:
        // (year month day-of-week day hours minutes seconds), Monday being 1.
        Ok(std::fs::metadata(filename)
            .and_then(|m| m.modified())
            .ok()
            .and_then(local_systime)
            .map_or(Value::Nil, |time| Value::from_slice(&time.map(Value::Int))))
    });

    env.def_subr("VL-DIRECTORY-FILES", |args, _| {
        if args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "0, 1, 2, or 3 ([dir] [pattern] [directories-p])", actual: args.len() });
        }
        let dir_path = if !args.is_empty() && !args[0].is_nil() {
            match &args[0] {
                Value::Str(s) => s.as_str(),
                other => return Err(LispError::TypeError { expected: "directory string", actual: other.to_string() }),
            }
        } else {
            "."
        };

        let pattern = if args.len() >= 2 && !args[1].is_nil() {
            match &args[1] {
                Value::Str(s) => Some(s.clone()),
                other => return Err(LispError::TypeError { expected: "pattern string", actual: other.to_string() }),
            }
        } else {
            None
        };

        let dir_mode = match args.get(2) {
            None | Some(Value::Nil) => 0, // 0 = files and dirs, < 0 = directories only, > 0 = files only
            Some(Value::Int(n)) => *n,
            Some(other) => {
                return Err(LispError::TypeError {
                    expected: "integer",
                    actual: other.to_string(),
                })
            }
        };

        let mut results = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir_path) {
            for entry in entries.flatten() {
                let file_name = entry.file_name().to_string_lossy().into_owned();
                let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);

                if dir_mode < 0 && !is_dir {
                    continue;
                }
                if dir_mode > 0 && is_dir {
                    continue;
                }

                if let Some(pat) = &pattern {
                    if !crate::builtins::string::wcmatch_with_case(&file_name, pat, cfg!(windows)) {
                        continue;
                    }
                }

                results.push(Value::Str(file_name));
            }
        }
        Ok(Value::from_slice(&results))
    });

    // ── Extended LISP Catch-All Error Handling ───────────────────────────────

    env.def_subr("VL-CATCH-ALL-APPLY", |args, env_rc| {
        // The argument list is optional: `(vl-catch-all-apply f)` calls `f` with none.
        if !(1..=2).contains(&args.len()) { return Err(LispError::WrongArgCount { expected: "1 or 2", actual: args.len() }); }
        let func = &args[0];
        let list = args.get(1).cloned().unwrap_or(Value::Nil);
        let arg_list = match list.to_vec() {
            Some(v) => v,
            None => if list.is_nil() { Vec::new() } else {
                return Err(LispError::TypeError { expected: "list", actual: list.to_string() });
            },
        };

        match crate::catching(|| crate::eval::apply(func, &arg_list, env_rc)) {
            Ok(val) => Ok(val),
            Err(LispError::ExitWithValue) => {
                let val = crate::error::take_exit_value();
                crate::error::clear_unwind_state();
                Ok(val)
            }
            Err(e) => {
                crate::error::clear_unwind_state();
                Ok(Value::CatchError(e.reference_message()))
            }
        }
    });

    env.def_subr("VL-CATCH-ALL-ERROR-P", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::CatchError(_) => Ok(Value::T),
            _ => Ok(Value::Nil),
        }
    });

    env.def_subr("VL-CATCH-ALL-ERROR-MESSAGE", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::CatchError(msg) => Ok(Value::Str(msg.clone())),
            other => Err(LispError::TypeError { expected: "vl-catch-all-apply-error", actual: other.to_string() }),
        }
    });

    env.def_subr("VL-BT", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        let mut frames = crate::error::get_active_call_stack();
        if let Some(diag) = crate::error::get_last_error_diagnostic() {
            for f in diag.frames {
                if !frames.iter().any(|existing| existing.call_expr == f.call_expr) {
                    frames.push(f);
                }
            }
        }
        let mut out_items = Vec::with_capacity(frames.len());
        if frames.is_empty() {
            crate::write_output("; Backtrace: (top-level)\n");
        } else {
            crate::write_output("; Backtrace:\n");
            for (idx, frame) in frames.iter().enumerate() {
                let line = format!(";   [{}] {}  -->  {}", idx, frame.call_expr, frame.defun_source);
                crate::write_output(&format!("{line}\n"));
                out_items.push(Value::Str(frame.call_expr.clone()));
            }
        }
        Ok(Value::from_slice(&out_items))
    });

    env.def_subr("VL-BT-OFF", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        Ok(Value::Nil)
    });

    env.def_subr("VL-GET-RESOURCE", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        match &args[0] {
            Value::Str(_) => Ok(Value::Nil),
            other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        }
    });

    env.def_subr("*PUSH-ERROR-USING-COMMAND*", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        Ok(Value::T)
    });

    env.def_subr("*POP-ERROR-USING-COMMAND*", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        Ok(Value::T)
    });

    env.def_subr("INITCOMMANDVERSION", |args, _| {
        if args.len() > 1 {
            return Err(LispError::WrongArgCount { expected: "0 or 1", actual: args.len() });
        }
        if let Some(arg) = args.first() {
            match arg {
                Value::Int(1 | 2) => {}
                Value::Int(n) => {
                    return Err(LispError::Eval(format!(
                        "initcommandversion: expected 1 or 2, got {n}"
                    )))
                }
                other => {
                    return Err(LispError::TypeError {
                        expected: "integer (1 or 2)",
                        actual: other.to_string(),
                    })
                }
            }
        }
        Ok(Value::T)
    });

    env.def_subr("VL-LOAD-COM", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        // Initializes object model support
        Ok(Value::T)
    });

    env.def_subr("VL-LOAD-REACTORS", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        // Reactors are built in; kept for compatibility with routines that call (vl-load-reactors).
        Ok(Value::Nil)
    });

    env.def_subr("VL-EXIT-WITH-ERROR", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (msg)", actual: args.len() });
        }
        let msg = match &args[0] {
            Value::Str(s) => s.clone(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                })
            }
        };
        Err(LispError::Eval(msg))
    });

    env.def_subr("VL-EXIT-WITH-VALUE", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (retvalue)", actual: args.len() });
        }
        crate::error::set_exit_value(args[0].clone());
        Err(LispError::ExitWithValue)
    });

    // `(vlax-add-cmd global-name func-sym [local-name [cmd-flags]])`: registers `func-sym` as
    // `C:<global-name>` (and `C:<local-name>` when a distinct localized alias is supplied).
    {
        use std::sync::{Mutex, OnceLock};
        static CMD_LOCAL_ALIASES: OnceLock<Mutex<std::collections::HashMap<String, String>>> =
            OnceLock::new();

        env.def_subr("VLAX-ADD-CMD", |args, env_rc| {
            if args.len() < 2 || args.len() > 4 {
                return Err(LispError::WrongArgCount {
                    expected: "2 to 4 (global-name func-sym [local-name cmd-flags])",
                    actual: args.len(),
                });
            }
            let global_name = match &args[0] {
                Value::Str(s) if !s.trim().is_empty() => s.trim().to_string(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "non-empty command name string",
                        actual: other.to_string(),
                    })
                }
            };
            let func_val = match &args[1] {
                Value::Sym(sym) => {
                    let bound = env_rc
                        .borrow()
                        .get(sym)
                        .ok_or_else(|| LispError::Eval(format!("vlax-add-cmd: unbound function symbol {sym}")))?;
                    if !crate::eval::is_callable_value(&bound) {
                        return Err(LispError::TypeError {
                            expected: "function",
                            actual: bound.to_string(),
                        });
                    }
                    bound
                }
                other if crate::eval::is_callable_value(other) => other.clone(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "function symbol",
                        actual: other.to_string(),
                    })
                }
            };
            let local_name: Option<String> = match args.get(2) {
                None | Some(Value::Nil) => None,
                Some(Value::Str(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
                Some(other) => {
                    return Err(LispError::TypeError {
                        expected: "non-empty local command name string",
                        actual: other.to_string(),
                    })
                }
            };
            if let Some(flags) = args.get(3) {
                if !matches!(flags, Value::Int(_) | Value::Nil) {
                    return Err(LispError::TypeError {
                        expected: "integer command flags",
                        actual: flags.to_string(),
                    });
                }
            }

            let global_upper = global_name.to_ascii_uppercase();
            let cmd_sym = Symbol::new(&format!("C:{global_upper}"));
            Env::setq(env_rc, cmd_sym, func_val.clone());

            let aliases = CMD_LOCAL_ALIASES.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
            if let Some(loc) = local_name {
                let loc_upper = loc.to_ascii_uppercase();
                if loc_upper != global_upper {
                    let loc_sym = Symbol::new(&format!("C:{loc_upper}"));
                    Env::setq(env_rc, loc_sym, func_val);
                    if let Ok(mut guard) = aliases.lock() {
                        guard.insert(global_upper, loc_upper);
                    }
                }
            }
            Ok(Value::Str(global_name))
        });

        // `(vlax-remove-cmd global-name)`: unregisters `C:<global-name>` (and any paired local alias).
        env.def_subr("VLAX-REMOVE-CMD", |args, env_rc| {
            if args.len() != 1 {
                return Err(LispError::WrongArgCount { expected: "1 (global-name)", actual: args.len() });
            }
            let global_name = match &args[0] {
                Value::Str(s) if !s.trim().is_empty() => s.trim(),
                other => {
                    return Err(LispError::TypeError {
                        expected: "non-empty command name string",
                        actual: other.to_string(),
                    })
                }
            };
            let global_upper = global_name.to_ascii_uppercase();
            let cmd_sym = Symbol::new(&format!("C:{global_upper}"));
            let existed = env_rc
                .borrow()
                .get(&cmd_sym)
                .is_some_and(|v| !v.is_nil());
            if existed {
                Env::setq(env_rc, cmd_sym, Value::Nil);
            }
            let aliases = CMD_LOCAL_ALIASES.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
            if let Some(loc_upper) = aliases.lock().ok().and_then(|mut g| g.remove(&global_upper)) {
                let loc_sym = Symbol::new(&format!("C:{loc_upper}"));
                if env_rc.borrow().get(&loc_sym).is_some_and(|v| !v.is_nil()) {
                    Env::setq(env_rc, loc_sym, Value::Nil);
                }
            }
            Ok(if existed { Value::T } else { Value::Nil })
        });
    }

    env.def_subr("VL-ACAD-DEFUN", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (symbol)", actual: args.len() });
        }
        match &args[0] {
            Value::Sym(_) => Ok(args[0].clone()),
            other => Err(LispError::TypeError { expected: "symbol", actual: other.to_string() }),
        }
    });

    env.def_subr("VL-ACAD-UNDEFUN", |args, env_rc| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (symbol)", actual: args.len() });
        }
        let Value::Sym(sym) = &args[0] else {
            return Err(LispError::TypeError { expected: "symbol", actual: args[0].to_string() });
        };
        let existed = env_rc.borrow().get(sym).is_some_and(|v| !v.is_nil());
        if existed {
            Env::setq(env_rc, *sym, Value::Nil);
            Ok(Value::T)
        } else {
            Ok(Value::Nil)
        }
    });

    // Unsupported separate-namespace / VLX / VBA / external help functions: fail explicitly
    // rather than silently returning nil and masking missing functionality.
    env.def_subr("VL-DOC-EXPORT", |_args, _| {
        Err(LispError::Eval(
            "vl-doc-export is not supported in OpenCAD Studio: separate VLX namespaces are unavailable".to_string(),
        ))
    });
    env.def_subr("VL-DOC-IMPORT", |_args, _| {
        Err(LispError::Eval(
            "vl-doc-import is not supported in OpenCAD Studio: separate VLX namespaces are unavailable".to_string(),
        ))
    });
    env.def_subr("VL-ARX-IMPORT", |_args, _| {
        Err(LispError::Eval(
            "vl-arx-import is not supported in OpenCAD Studio: native ARX modules are unavailable".to_string(),
        ))
    });
    env.def_subr("VL-UNLOAD-VLX", |_args, _| {
        Err(LispError::Eval(
            "vl-unload-vlx is not supported in OpenCAD Studio: compiled VLX applications are unavailable".to_string(),
        ))
    });
    env.def_subr("VL-VBALOAD", |_args, _| {
        Err(LispError::Eval(
            "vl-vbaload is not supported in OpenCAD Studio: VBA runtime is unavailable".to_string(),
        ))
    });
    env.def_subr("VL-VBARUN", |_args, _| {
        Err(LispError::Eval(
            "vl-vbarun is not supported in OpenCAD Studio: VBA runtime is unavailable".to_string(),
        ))
    });

    // `(setfunhelp "C:CMD" [helpfile [topic [command]]])`: stores help registration for C: commands.
    env.def_subr("SETFUNHELP", |args, _| {
        use std::sync::{Mutex, OnceLock};
        static FUNHELP: OnceLock<Mutex<std::collections::HashMap<String, (String, String, String)>>> =
            OnceLock::new();
        if args.is_empty() || args.len() > 4 {
            return Err(LispError::WrongArgCount {
                expected: "1 to 4 (c:fname [helpfile [topic [command]]])",
                actual: args.len(),
            });
        }
        let cmd = match &args[0] {
            Value::Str(s) => s.clone(),
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        if !cmd.to_ascii_uppercase().starts_with("C:") {
            return Ok(Value::Nil);
        }
        let map = FUNHELP.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
        if let Ok(mut guard) = map.lock() {
            let key = cmd.to_ascii_uppercase();
            if args.len() == 1 || args.get(1).is_some_and(Value::is_nil) {
                guard.remove(&key);
            } else {
                let helpfile = args.get(1).and_then(|v| match v { Value::Str(s) => Some(s.clone()), _ => None }).unwrap_or_default();
                let topic = args.get(2).and_then(|v| match v { Value::Str(s) => Some(s.clone()), _ => None }).unwrap_or_default();
                let hcmd = args.get(3).and_then(|v| match v { Value::Str(s) => Some(s.clone()), _ => None }).unwrap_or_default();
                guard.insert(key, (helpfile, topic, hcmd));
            }
        }
        Ok(Value::Str(cmd))
    });
    env.def_subr("HELP", |_args, _| {
        Err(LispError::Eval(
            "help is not supported in OpenCAD Studio: external Windows help files (.chm/.hlp) are unavailable".to_string(),
        ))
    });
    env.def_subr("ACAD_HELPDLG", |_args, _| {
        Err(LispError::Eval(
            "acad_helpdlg is not supported in OpenCAD Studio: external Windows help dialogs are unavailable".to_string(),
        ))
    });

    // Legacy memory functions (deprecated no-ops in standard CAD; `alloc` returns previous segment size).
    env.def_subr("ALLOC", |args, _| {
        use std::sync::atomic::{AtomicI64, Ordering};
        static SEG_SIZE: AtomicI64 = AtomicI64::new(512);
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1 (int)", actual: args.len() });
        }
        match &args[0] {
            Value::Int(n) => Ok(Value::Int(SEG_SIZE.swap((*n).max(1), Ordering::Relaxed))),
            other => Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
        }
    });
    env.def_subr("EXPAND", |args, _| {
        if args.len() > 1 {
            return Err(LispError::WrongArgCount { expected: "0 or 1 (int)", actual: args.len() });
        }
        match args.first() {
            None => Ok(Value::Int(1)),
            Some(Value::Int(n)) => Ok(Value::Int((*n).max(0))),
            Some(other) => Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
        }
    });
    env.def_subr("MEM", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        crate::write_output("OpenCAD LISP: dynamic memory management active.\n");
        Ok(Value::Nil)
    });
    env.def_subr("VMON", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        Ok(Value::Nil)
    });
    env.def_subr("ADS", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        Ok(Value::Nil)
    });
    env.def_subr("ARXLOAD", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (application [onfailure])", actual: args.len() });
        }
        let app = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        if let Some(fallback) = args.get(1) {
            Ok(fallback.clone())
        } else {
            Err(LispError::Eval(format!(
                "arxload is not supported in OpenCAD Studio: native ARX modules cannot be loaded ('{app}')"
            )))
        }
    });
    env.def_subr("ARXUNLOAD", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (application [onfailure])", actual: args.len() });
        }
        let app = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        if let Some(fallback) = args.get(1) {
            Ok(fallback.clone())
        } else {
            Err(LispError::Eval(format!(
                "arxunload is not supported in OpenCAD Studio: native ARX modules are unavailable ('{app}')"
            )))
        }
    });
    env.def_subr("AUTOARXLOAD", |args, _| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (filename cmdlist)",
                actual: args.len(),
            });
        }
        let app = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "string",
                    actual: other.to_string(),
                });
            }
        };
        Err(LispError::Eval(format!(
            "autoarxload is not supported in OpenCAD Studio: native ARX modules cannot be loaded ('{app}')"
        )))
    });

    // `(gc)`: memory is freed as values go out of use, so there is nothing to collect.
    env.def_subr("GC", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        Ok(Value::Nil)
    });

    // `(acet-str-format "text %1 %2" arg1 arg2)`: each `%n` takes the n-th argument as `princ` shows it.
    env.def_subr("ACET-STR-FORMAT", |args, _| {
        let [Value::Str(format), rest @ ..] = args else {
            return match args.first() {
                Some(other) => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
                None => Err(LispError::WrongArgCount { expected: "1 or more", actual: 0 }),
            };
        };
        let mut out = String::new();
        let mut chars = format.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '%' && chars.peek() == Some(&'%') {
                chars.next();
                out.push('%');
                continue;
            }
            let arg = match chars.peek().and_then(|d| d.to_digit(10)) {
                Some(n) if c == '%' && n >= 1 => rest.get(n as usize - 1),
                _ => None,
            };
            match arg {
                Some(value) => {
                    chars.next();
                    match value {
                        Value::Str(s) => out.push_str(s),
                        other => out.push_str(&other.to_string()),
                    }
                }
                None => out.push(c),
            }
        }
        Ok(Value::Str(out.into()))
    });

    // `(defun-q-list-ref 'name)`: the list a `defun-q` function is kept as.
    env.def_subr("DEFUN-Q-LIST-REF", |args, env_rc| {
        let [Value::Sym(sym)] = args else {
            return match args {
                [other] => Err(LispError::TypeError { expected: "symbol", actual: other.to_string() }),
                _ => Err(LispError::WrongArgCount { expected: "1", actual: args.len() }),
            };
        };
        Ok(env_rc
            .borrow()
            .get(sym)
            .filter(crate::eval::is_list_function)
            .unwrap_or(Value::Nil))
    });
    // `(defun-q-list-set 'name '((args) body...))`: sets the function's list.
    env.def_subr("DEFUN-Q-LIST-SET", |args, env_rc| {
        let [Value::Sym(sym), list] = args else {
            return match args {
                [other, _] => Err(LispError::TypeError { expected: "symbol", actual: other.to_string() }),
                _ => Err(LispError::WrongArgCount { expected: "2", actual: args.len() }),
            };
        };
        if !list.is_nil() && !matches!(list, Value::Cons(_)) {
            return Err(LispError::TypeError {
                expected: "list",
                actual: list.to_string(),
            });
        }
        if matches!(list, Value::Cons(_)) && !crate::builtins::list::is_proper_list(list) {
            return Err(crate::builtins::list::bad_list(list));
        }
        Env::setq(env_rc, *sym, list.clone());
        Ok(Value::Sym(*sym))
    });
    env.def_subr("VL-SYMBOL-VALUE", |args, env_rc| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (sym)",
                actual: args.len(),
            });
        }
        match &args[0] {
            Value::Sym(sym) => Ok(env_rc.borrow().get(sym).unwrap_or(Value::Nil)),
            Value::T => Ok(Value::T),
            Value::Nil => Ok(Value::Nil),
            other => Err(LispError::TypeError {
                expected: "symbol",
                actual: other.to_string(),
            }),
        }
    });

    // atoms-family: the symbols that have a value, as symbols (format 0) or names (any other
    // format). With a list of names it answers for each one, nil where it has no value.
    env.def_subr("ATOMS-FAMILY", |args, env_rc| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2", actual: args.len() });
        }
        let as_symbols = match &args[0] {
            Value::Int(n) => *n == 0,
            other => return Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
        };
        let mut top = env_rc.clone();
        loop {
            let parent = top.borrow().parent.clone();
            match parent {
                Some(p) => top = p,
                None => break,
            }
        }
        let top = top.borrow();
        let has_value = |sym: &Symbol| top.get(sym).is_some_and(|v| !v.is_nil());
        let show = |name: &str| {
            if as_symbols { Value::Sym(Symbol::new(name)) } else { Value::Str(name.to_string()) }
        };
        match args.get(1) {
            None => {
                let mut names: Vec<&'static str> =
                    top.bindings.keys().filter(|s| has_value(s)).map(|s| s.as_str()).collect();
                names.sort_unstable();
                Ok(Value::from_slice(&names.into_iter().map(show).collect::<Vec<_>>()))
            }
            Some(Value::Nil) => Ok(Value::Nil),
            Some(list @ Value::Cons(_)) => {
                let items = list.to_vec().ok_or_else(|| crate::builtins::list::bad_list(list))?;
                let mut out = Vec::new();
                for item in items {
                    let Value::Str(name) = &item else {
                        return Err(LispError::Eval(format!(
                            "invalid argument supplied, must be a string. {item}"
                        )));
                    };
                    let name = name.to_ascii_uppercase();
                    out.push(if has_value(&Symbol::new(&name)) { show(&name) } else { Value::Nil });
                }
                Ok(Value::from_slice(&out))
            }
            Some(other) => Err(LispError::TypeError { expected: "list", actual: other.to_string() }),
        }
    });

    // There is one drawing, so propagating a variable leaves it as it is; nil when unbound.
    env.def_subr("VL-PROPAGATE", |args, env_rc| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        match &args[0] {
            Value::Sym(sym) => Ok(env_rc.borrow().get(sym).unwrap_or(Value::Nil)),
            Value::T => Ok(Value::T),
            other => Err(LispError::TypeError { expected: "symbol", actual: other.to_string() }),
        }
    });

    // Whether a value can be stored with vlax-ldata-put: selection sets, safearrays, files and
    // functions cannot, nor a list holding one.
    env.def_subr("VLAX-LDATA-TEST", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        fn storable(v: &Value) -> bool {
            let mut stack = vec![v];
            while let Some(curr) = stack.pop() {
                match curr {
                    Value::Cons(c) => {
                        stack.push(&c.cdr);
                        stack.push(&c.car);
                    }
                    Value::SafeArray(_)
                    | Value::PickSet(_)
                    | Value::File(_)
                    | Value::Subr(_)
                    | Value::USubr(_)
                    | Value::VlaObject(_)
                    | Value::CatchError(_) => return false,
                    _ => {}
                }
            }
            true
        }
        Ok(if storable(&args[0]) { Value::T } else { Value::Nil })
    });

    // No compiled applications are ever loaded.
    env.def_subr("VL-VLX-LOADED-P", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        match &args[0] {
            Value::Str(_) | Value::Sym(_) => Ok(Value::Nil),
            other => Err(LispError::TypeError { expected: "string or symbol", actual: other.to_string() }),
        }
    });

    env.def_subr("VL-LIST-LOADED-VLX", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "0", actual: args.len() });
        }
        Ok(Value::Nil)
    });

    env.def_subr("VL-SYMBOLP", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (obj)",
                actual: args.len(),
            });
        }
        // nil is the empty list there, not a symbol.
        match &args[0] {
            Value::Sym(_) | Value::T => Ok(Value::T),
            _ => Ok(Value::Nil),
        }
    });

    env.def_subr("VL-MKDIR", |args, _| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (dirname)",
                actual: args.len(),
            });
        }
        let dir = match &args[0] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "directory path string",
                    actual: other.to_string(),
                })
            }
        };
        if dir.is_empty() {
            return Ok(Value::Nil);
        }
        // A folder that is already there counts as made.
        Ok(if std::fs::create_dir(dir).is_ok() || std::path::Path::new(dir).is_dir() {
            Value::T
        } else {
            Value::Nil
        })
    });

    env.def_subr("TEXTSCR", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "0",
                actual: args.len(),
            });
        }
        Ok(Value::Nil)
    });

    env.def_subr("GRAPHSCR", |args, _| {
        if !args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "0",
                actual: args.len(),
            });
        }
        Ok(Value::Nil)
    });

    env.def_subr("CVUNIT", |args, _| {
        if args.len() != 3 {
            return Err(LispError::WrongArgCount {
                expected: "3 (value from-unit to-unit)",
                actual: args.len(),
            });
        }
        let from_unit = match &args[1] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "from-unit string",
                    actual: other.to_string(),
                })
            }
        };
        let to_unit = match &args[2] {
            Value::Str(s) => s.as_str(),
            other => {
                return Err(LispError::TypeError {
                    expected: "to-unit string",
                    actual: other.to_string(),
                })
            }
        };

        match &args[0] {
            Value::Int(n) => Ok(cvunit_scalar(*n as f64, from_unit, to_unit)
                .map(Value::Real)
                .unwrap_or(Value::Nil)),
            Value::Real(r) => Ok(cvunit_scalar(*r, from_unit, to_unit)
                .map(Value::Real)
                .unwrap_or(Value::Nil)),
            Value::Cons(_) => {
                let Some(items) = args[0].to_vec() else {
                    return Err(LispError::TypeError {
                        expected: "number or 2D/3D point list",
                        actual: args[0].to_string(),
                    });
                };
                if items.len() != 2 && items.len() != 3 {
                    return Err(LispError::TypeError {
                        expected: "2D or 3D point list",
                        actual: args[0].to_string(),
                    });
                }
                let mut converted = Vec::with_capacity(items.len());
                for item in &items {
                    let v = match item {
                        Value::Int(n) => *n as f64,
                        Value::Real(r) => *r,
                        other => {
                            return Err(LispError::TypeError {
                                expected: "number in point list",
                                actual: other.to_string(),
                            })
                        }
                    };
                    let Some(c) = cvunit_scalar(v, from_unit, to_unit) else {
                        return Ok(Value::Nil);
                    };
                    converted.push(Value::Real(c));
                }
                Ok(Value::from_slice(&converted))
            }
            other => Err(LispError::TypeError {
                expected: "number or 2D/3D point list",
                actual: other.to_string(),
            }),
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnitDim {
    Length,
    Angle,
    Area,
    Mass,
    Time,
}

#[derive(Clone, Copy)]
enum UnitSpec {
    Linear(UnitDim, f64), // factor to SI base unit (m, rad, m^2, kg, s)
    TempCelsius,
    TempFahrenheit,
    TempKelvin,
    TempRankine,
}

fn resolve_cvunit(raw: &str) -> Option<UnitSpec> {
    let norm = raw
        .trim()
        .to_ascii_lowercase()
        .replace(['-', ' '], "_");
    let mut candidates = vec![norm.as_str()];
    if norm.len() > 2 && norm.ends_with('s') && !norm.ends_with("us") {
        candidates.push(&norm[..norm.len() - 1]);
    }
    if norm.len() > 3 && norm.ends_with("es") {
        candidates.push(&norm[..norm.len() - 2]);
    }

    for key in candidates {
        let spec = match key {
            // Length (base: meter)
            "m" | "meter" | "metre" => UnitSpec::Linear(UnitDim::Length, 1.0),
            "km" | "kilometer" | "kilometre" => UnitSpec::Linear(UnitDim::Length, 1_000.0),
            "dm" | "decimeter" | "decimetre" => UnitSpec::Linear(UnitDim::Length, 0.1),
            "cm" | "centimeter" | "centimetre" => UnitSpec::Linear(UnitDim::Length, 0.01),
            "mm" | "millimeter" | "millimetre" => UnitSpec::Linear(UnitDim::Length, 0.001),
            "um" | "micron" | "micrometer" | "micrometre" => UnitSpec::Linear(UnitDim::Length, 1e-6),
            "nm" | "nanometer" | "nanometre" => UnitSpec::Linear(UnitDim::Length, 1e-9),
            "angstrom" => UnitSpec::Linear(UnitDim::Length, 1e-10),
            "in" | "inch" => UnitSpec::Linear(UnitDim::Length, 0.0254),
            "mil" => UnitSpec::Linear(UnitDim::Length, 0.0000254),
            "microinch" => UnitSpec::Linear(UnitDim::Length, 2.54e-8),
            "ft" | "foot" | "feet" => UnitSpec::Linear(UnitDim::Length, 0.3048),
            "yd" | "yard" => UnitSpec::Linear(UnitDim::Length, 0.9144),
            "mi" | "mile" | "statute_mile" => UnitSpec::Linear(UnitDim::Length, 1609.344),
            "nautical_mile" | "nmi" => UnitSpec::Linear(UnitDim::Length, 1852.0),
            "fathom" => UnitSpec::Linear(UnitDim::Length, 1.8288),
            "rod" | "pole" | "perch" => UnitSpec::Linear(UnitDim::Length, 5.0292),
            "chain" => UnitSpec::Linear(UnitDim::Length, 20.1168),
            "furlong" => UnitSpec::Linear(UnitDim::Length, 201.168),
            // Angle (base: radian)
            "rad" | "radian" => UnitSpec::Linear(UnitDim::Angle, 1.0),
            "deg" | "degree" => UnitSpec::Linear(UnitDim::Angle, std::f64::consts::PI / 180.0),
            "grad" | "gon" | "grade" => UnitSpec::Linear(UnitDim::Angle, std::f64::consts::PI / 200.0),
            "arcmin" | "arcminute" => UnitSpec::Linear(UnitDim::Angle, std::f64::consts::PI / 10_800.0),
            "arcsec" | "arcsecond" => UnitSpec::Linear(UnitDim::Angle, std::f64::consts::PI / 648_000.0),
            "circle" | "turn" | "revolution" => UnitSpec::Linear(UnitDim::Angle, std::f64::consts::TAU),
            // Area (base: square meter)
            "sq_m" | "sq_meter" | "sq_metre" | "square_meter" | "square_metre" => {
                UnitSpec::Linear(UnitDim::Area, 1.0)
            }
            "sq_mm" | "sq_millimeter" | "square_millimeter" => UnitSpec::Linear(UnitDim::Area, 1e-6),
            "sq_cm" | "sq_centimeter" | "square_centimeter" => UnitSpec::Linear(UnitDim::Area, 1e-4),
            "sq_km" | "sq_kilometer" | "square_kilometer" => UnitSpec::Linear(UnitDim::Area, 1e6),
            "sq_in" | "sq_inch" | "square_inch" => UnitSpec::Linear(UnitDim::Area, 0.0254 * 0.0254),
            "sq_ft" | "sq_foot" | "sq_feet" | "square_foot" | "square_feet" => {
                UnitSpec::Linear(UnitDim::Area, 0.3048 * 0.3048)
            }
            "sq_yd" | "sq_yard" | "square_yard" => UnitSpec::Linear(UnitDim::Area, 0.9144 * 0.9144),
            "sq_mi" | "sq_mile" | "square_mile" => UnitSpec::Linear(UnitDim::Area, 1609.344 * 1609.344),
            "acre" => UnitSpec::Linear(UnitDim::Area, 4046.8564224),
            "hectare" | "ha" => UnitSpec::Linear(UnitDim::Area, 10_000.0),
            // Mass (base: kilogram)
            "kg" | "kilogram" => UnitSpec::Linear(UnitDim::Mass, 1.0),
            "g" | "gram" => UnitSpec::Linear(UnitDim::Mass, 0.001),
            "mg" | "milligram" => UnitSpec::Linear(UnitDim::Mass, 1e-6),
            "oz" | "ounce" => UnitSpec::Linear(UnitDim::Mass, 0.028349523125),
            "lb" | "pound" => UnitSpec::Linear(UnitDim::Mass, 0.45359237),
            "ton" | "short_ton" => UnitSpec::Linear(UnitDim::Mass, 907.18474),
            "metric_ton" | "tonne" => UnitSpec::Linear(UnitDim::Mass, 1_000.0),
            // Time (base: second)
            "s" | "sec" | "second" => UnitSpec::Linear(UnitDim::Time, 1.0),
            "min" | "minute" => UnitSpec::Linear(UnitDim::Time, 60.0),
            "hr" | "hour" => UnitSpec::Linear(UnitDim::Time, 3_600.0),
            "day" => UnitSpec::Linear(UnitDim::Time, 86_400.0),
            "week" => UnitSpec::Linear(UnitDim::Time, 604_800.0),
            "year" => UnitSpec::Linear(UnitDim::Time, 31_557_600.0),
            // Temperature
            "c" | "celsius" | "centigrade" => UnitSpec::TempCelsius,
            "f" | "fahrenheit" => UnitSpec::TempFahrenheit,
            "k" | "kelvin" => UnitSpec::TempKelvin,
            "r" | "rankine" => UnitSpec::TempRankine,
            _ => continue,
        };
        return Some(spec);
    }
    None
}

fn cvunit_scalar(val: f64, from_unit: &str, to_unit: &str) -> Option<f64> {
    let from = resolve_cvunit(from_unit)?;
    let to = resolve_cvunit(to_unit)?;
    match (from, to) {
        (UnitSpec::Linear(d1, f1), UnitSpec::Linear(d2, f2)) if d1 == d2 => {
            let mut ratio = f1 / f2;
            let rounded = ratio.round();
            if rounded != 0.0 && (ratio - rounded).abs() <= 1e-12 * rounded.abs() {
                ratio = rounded;
            }
            Some(val * ratio)
        }
        (
            UnitSpec::TempCelsius | UnitSpec::TempFahrenheit | UnitSpec::TempKelvin | UnitSpec::TempRankine,
            UnitSpec::TempCelsius | UnitSpec::TempFahrenheit | UnitSpec::TempKelvin | UnitSpec::TempRankine,
        ) => {
            let kelvin = match from {
                UnitSpec::TempCelsius => val + 273.15,
                UnitSpec::TempFahrenheit => (val - 32.0) * (5.0 / 9.0) + 273.15,
                UnitSpec::TempKelvin => val,
                UnitSpec::TempRankine => val * (5.0 / 9.0),
                UnitSpec::Linear(_, _) => unreachable!(),
            };
            let out = match to {
                UnitSpec::TempCelsius => kelvin - 273.15,
                UnitSpec::TempFahrenheit => (kelvin - 273.15) * (9.0 / 5.0) + 32.0,
                UnitSpec::TempKelvin => kelvin,
                UnitSpec::TempRankine => kelvin * (9.0 / 5.0),
                UnitSpec::Linear(_, _) => unreachable!(),
            };
            Some(out)
        }
        _ => None,
    }
}

/// A stable merge sort: an element only moves before an earlier one when `less(later, earlier)`
/// says so, so elements the comparator does not order keep their order.
pub(crate) fn stable_sort<T>(
    items: Vec<T>,
    less: &mut dyn FnMut(&T, &T) -> Result<bool, LispError>,
) -> Result<Vec<T>, LispError> {
    if items.len() <= 1 {
        return Ok(items);
    }
    let mut left = items;
    let right = left.split_off(left.len() / 2);
    let left = stable_sort(left, less)?;
    let right = stable_sort(right, less)?;
    let mut out = Vec::with_capacity(left.len() + right.len());
    let mut li = left.into_iter().peekable();
    let mut ri = right.into_iter().peekable();
    while let (Some(l), Some(r)) = (li.peek(), ri.peek()) {
        if less(r, l)? {
            out.push(ri.next().unwrap());
        } else {
            out.push(li.next().unwrap());
        }
    }
    out.extend(li);
    out.extend(ri);
    Ok(out)
}

/// `time` in the computer's time zone as year, month, day of the week (Sunday
/// 0, Monday 1), day of the month, hours, minutes and seconds.
#[cfg(windows)]
fn local_systime(time: std::time::SystemTime) -> Option<[i64; 7]> {
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn FileTimeToSystemTime(file_time: *const FileTime, system_time: *mut SystemTime) -> i32;
        fn SystemTimeToTzSpecificLocalTime(
            time_zone: *const std::ffi::c_void,
            universal_time: *const SystemTime,
            local_time: *mut SystemTime,
        ) -> i32;
    }
    // A FILETIME counts 100 ns intervals from 1601-01-01 UTC.
    const UNIX_EPOCH_TICKS: i128 = 116_444_736_000_000_000;
    let ticks = match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => UNIX_EPOCH_TICKS + (after.as_nanos() / 100) as i128,
        Err(before) => UNIX_EPOCH_TICKS - (before.duration().as_nanos() / 100) as i128,
    };
    let ticks = u64::try_from(ticks).ok()?;
    let file_time = FileTime {
        low: ticks as u32,
        high: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SystemTime::default(), SystemTime::default());
    // SAFETY: the pointers are to live `FILETIME` / `SYSTEMTIME` structs; a null
    // time zone means the computer's current one.
    let ok = unsafe {
        FileTimeToSystemTime(&file_time, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
    };
    ok.then(|| {
        [
            local.year,
            local.month,
            local.day_of_week,
            local.day,
            local.hour,
            local.minute,
            local.second,
        ]
        .map(i64::from)
    })
}

/// `time` in the computer's time zone as year, month, day of the week (Sunday
/// 0, Monday 1), day of the month, hours, minutes and seconds.
#[cfg(unix)]
fn local_systime(time: std::time::SystemTime) -> Option<[i64; 7]> {
    use std::os::raw::{c_char, c_int, c_long};
    #[repr(C)]
    struct Tm {
        sec: c_int,
        min: c_int,
        hour: c_int,
        mday: c_int,
        mon: c_int,
        year: c_int,
        wday: c_int,
        yday: c_int,
        isdst: c_int,
        gmtoff: c_long,
        zone: *const c_char,
    }
    extern "C" {
        fn localtime_r(time: *const c_long, result: *mut Tm) -> *mut Tm;
    }
    // Whole seconds (`time_t`), rounded down for a time before 1970.
    let seconds = match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(after) => after.as_secs() as c_long,
        Err(before) => {
            let before = before.duration();
            -(before.as_secs() as c_long) - c_long::from(before.subsec_nanos() > 0)
        }
    };
    // SAFETY: an all-zero `struct tm` is valid (the zone pointer is null), and
    // `localtime_r` only writes into the struct it is given.
    let tm = unsafe {
        let mut tm: Tm = std::mem::zeroed();
        if localtime_r(&seconds, &mut tm).is_null() {
            return None;
        }
        tm
    };
    Some([
        i64::from(tm.year) + 1900,
        i64::from(tm.mon) + 1,
        tm.wday.into(),
        tm.mday.into(),
        tm.hour.into(),
        tm.min.into(),
        tm.sec.into(),
    ])
}

#[cfg(not(any(windows, unix)))]
fn local_systime(_time: std::time::SystemTime) -> Option<[i64; 7]> {
    None
}
