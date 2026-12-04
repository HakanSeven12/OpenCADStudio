use crate::ast::Value;
use crate::env::Env;
use crate::error::LispError;

/// car of a list, nil of nil; anything else is refused as the reference refuses it.
fn first(v: &Value) -> Result<Value, LispError> {
    match v {
        Value::Cons(c) => Ok(c.car.clone()),
        Value::Nil => Ok(Value::Nil),
        other => Err(LispError::TypeError { expected: "cons", actual: other.to_string() }),
    }
}

/// cdr of a list, nil of nil; anything else is refused.
fn rest(v: &Value) -> Result<Value, LispError> {
    match v {
        Value::Cons(c) => Ok(c.cdr.clone()),
        Value::Nil => Ok(Value::Nil),
        other => Err(LispError::TypeError { expected: "cons", actual: other.to_string() }),
    }
}

/// `c<path>r`: the path's letters taken from the right.
fn walk(v: &Value, path: &str) -> Result<Value, LispError> {
    let mut cur = v.clone();
    for step in path.bytes().rev() {
        cur = if step == b'A' { first(&cur)? } else { rest(&cur)? };
    }
    Ok(cur)
}

pub fn register(env: &mut Env) {
    env.def_subr("CAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "A")
    });

    env.def_subr("CDR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "D")
    });

    // 2-level
    env.def_subr("CAAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "AA")
    });
    env.def_subr("CADR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "AD")
    });
    env.def_subr("CDAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DA")
    });
    env.def_subr("CDDR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DD")
    });

    // 3-level
    env.def_subr("CAAAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "AAA")
    });
    env.def_subr("CAADR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "AAD")
    });
    env.def_subr("CADAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "ADA")
    });
    env.def_subr("CADDR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "ADD")
    });
    env.def_subr("CDAAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DAA")
    });
    env.def_subr("CDADR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DAD")
    });
    env.def_subr("CDDAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DDA")
    });
    env.def_subr("CDDDR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DDD")
    });

    // 4-level
    env.def_subr("CAAAAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "AAAA")
    });
    env.def_subr("CAAADR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "AAAD")
    });
    env.def_subr("CAADAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "AADA")
    });
    env.def_subr("CAADDR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "AADD")
    });
    env.def_subr("CADAAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "ADAA")
    });
    env.def_subr("CADADR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "ADAD")
    });
    env.def_subr("CADDAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "ADDA")
    });
    env.def_subr("CADDDR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "ADDD")
    });
    env.def_subr("CDAAAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DAAA")
    });
    env.def_subr("CDAADR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DAAD")
    });
    env.def_subr("CDADAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DADA")
    });
    env.def_subr("CDADDR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DADD")
    });
    env.def_subr("CDDAAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DDAA")
    });
    env.def_subr("CDDADR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DDAD")
    });
    env.def_subr("CDDDAR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DDDA")
    });
    env.def_subr("CDDDDR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        walk(&args[0], "DDDD")
    });

    env.def_subr("CONS", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        Ok(Value::cons(args[0].clone(), args[1].clone()))
    });

    env.def_subr("LIST", |args, _| {
        Ok(Value::from_slice(args))
    });

    env.def_subr("APPEND", |args, _| {
        // Validate all arguments are proper lists (or nil) and find the last non-nil list
        // so its cons cells can be shared directly as the tail without copying.
        let mut last_non_nil: Option<usize> = None;
        for (i, arg) in args.iter().enumerate() {
            if arg.is_nil() {
                continue;
            }
            if !is_proper_list(arg) {
                if matches!(arg, Value::Cons(_)) {
                    return Err(bad_list(arg));
                }
                return Err(LispError::TypeError { expected: "list", actual: arg.to_string() });
            }
            last_non_nil = Some(i);
        }
        let Some(tail_idx) = last_non_nil else {
            return Ok(Value::Nil);
        };
        let mut prefix = Vec::new();
        for arg in &args[..tail_idx] {
            if !arg.is_nil() {
                append_list_items(arg, &mut prefix);
            }
        }
        let mut acc = args[tail_idx].clone();
        for item in prefix.into_iter().rev() {
            acc = Value::cons(item, acc);
        }
        Ok(acc)
    });

    env.def_subr("REVERSE", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        if args[0].is_nil() {
            return Ok(Value::Nil);
        }
        let mut acc = Value::Nil;
        let mut curr = &args[0];
        while let Value::Cons(c) = curr {
            acc = Value::cons(c.car.clone(), acc);
            curr = &c.cdr;
        }
        if curr.is_nil() {
            Ok(acc)
        } else if matches!(args[0], Value::Cons(_)) {
            Err(bad_list(&args[0]))
        } else {
            Err(LispError::TypeError { expected: "list", actual: args[0].to_string() })
        }
    });

    env.def_subr("LENGTH", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        if args[0].is_nil() {
            return Ok(Value::Int(0));
        }
        let mut len: i64 = 0;
        let mut curr = &args[0];
        while let Value::Cons(c) = curr {
            len += 1;
            curr = &c.cdr;
        }
        if curr.is_nil() {
            Ok(Value::Int(len))
        } else if matches!(args[0], Value::Cons(_)) {
            Err(bad_list(&args[0]))
        } else {
            Err(LispError::TypeError { expected: "list", actual: args[0].to_string() })
        }
    });

    env.def_subr("NTH", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let idx = match &args[0] {
            Value::Int(n) => *n,
            other => return Err(LispError::TypeError { expected: "integer index", actual: other.to_string() }),
        };
        if idx < 0 {
            return Err(LispError::Eval(format!("bad argument value: non-negative: {idx}")));
        }
        if !matches!(args[1], Value::Cons(_)) {
            return Err(LispError::TypeError { expected: "cons", actual: args[1].to_string() });
        }
        let mut remaining = idx as usize;
        let mut curr = &args[1];
        while let Value::Cons(c) = curr {
            if remaining == 0 {
                return Ok(c.car.clone());
            }
            remaining -= 1;
            curr = &c.cdr;
        }
        match curr {
            Value::Nil => Ok(Value::Nil),
            tail => Err(LispError::Eval(format!("bad list: {tail}"))),
        }
    });

    env.def_subr("LAST", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        if !matches!(args[0], Value::Cons(_) | Value::Nil) {
            return Err(LispError::TypeError { expected: "list", actual: args[0].to_string() });
        }
        let mut curr = &args[0];
        while let Value::Cons(c) = curr {
            match &c.cdr {
                Value::Nil => return Ok(c.car.clone()),
                Value::Cons(_) => curr = &c.cdr,
                tail => return Err(LispError::Eval(format!("bad list: {tail}"))),
            }
        }
        Ok(Value::Nil)
    });

    env.def_subr("ASSOC", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let key = &args[0];
        if !matches!(args[1], Value::Cons(_) | Value::Nil) {
            return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
        }
        let mut curr = &args[1];

        while let Value::Cons(c) = curr {
            match &c.car {
                Value::Cons(p) if &p.car == key => return Ok(c.car.clone()),
                Value::Cons(_) => {}
                // The reference stops at an element that is not a pair, nil included.
                _ => return Err(LispError::Eval(format!("bad association list: {curr}"))),
            }
            curr = &c.cdr;
        }

        match curr {
            Value::Nil => Ok(Value::Nil),
            tail => Err(LispError::Eval(format!("bad association list: {tail}"))),
        }
    });

    env.def_subr("MEMBER", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let item = &args[0];
        let mut curr = &args[1];

        while let Value::Cons(c) = curr {
            if &c.car == item {
                return Ok(curr.clone());
            }
            curr = &c.cdr;
        }
        match curr {
            Value::Nil => Ok(Value::Nil),
            tail => Err(LispError::TypeError { expected: "cons", actual: tail.to_string() }),
        }
    });

    env.def_subr("SUBST", |args, _| {
        if args.len() != 3 { return Err(LispError::WrongArgCount { expected: "3", actual: args.len() }); }
        let new_item = &args[0];
        let old_item = &args[1];
        // Only the top-level elements are compared, and the list must be a proper one.
        let mut out = Vec::new();
        let mut curr = &args[2];
        while let Value::Cons(c) = curr {
            out.push(if &c.car == old_item { new_item.clone() } else { c.car.clone() });
            curr = &c.cdr;
        }
        if !curr.is_nil() {
            return Err(LispError::Eval(format!("bad argument type: consp {curr}")));
        }
        Ok(Value::from_slice(&out))
    });

    env.def_subr("APPLY", |args, env_rc| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let func = &args[0];
        let arg_list = match args[1].to_vec() {
            Some(v) => v,
            None if matches!(args[1], Value::Cons(_)) => {
                return Err(LispError::Eval(format!("bad argument list tail: {}", list_tail(&args[1]))));
            }
            None => if args[1].is_nil() { Vec::new() } else {
                return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
            },
        };

        crate::eval::apply(func, &arg_list, env_rc)
    });

    env.def_subr("MAPCAR", |args, env_rc| {
        if args.len() < 2 { return Err(LispError::WrongArgCount { expected: "at least 2", actual: args.len() }); }
        for arg in &args[1..] {
            if !arg.is_nil() && !matches!(arg, Value::Cons(_)) {
                return Err(LispError::TypeError { expected: "list", actual: arg.to_string() });
            }
            if !is_proper_list(arg) {
                return Err(bad_list(arg));
            }
        }
        // Single-list fast path: walk cons cells directly by reference with zero per-item Vec allocations.
        if args.len() == 2 {
            let mut curr = &args[1];
            if curr.is_nil() {
                return Ok(Value::Nil);
            }
            let func = crate::eval::resolve_callable(&args[0], env_rc)?;
            let mut results = Vec::new();
            while let Value::Cons(c) = curr {
                results.push(crate::eval::apply(&func, std::slice::from_ref(&c.car), env_rc)?);
                curr = &c.cdr;
            }
            if !curr.is_nil() {
                return Err(LispError::TypeError { expected: "list", actual: args[1].to_string() });
            }
            return Ok(Value::from_slice(&results));
        }

        // Multi-list path: advance borrowed cursors in lockstep with a single reused argument buffer.
        let mut cursors: Vec<&Value> = args[1..].iter().collect();
        if cursors.iter().any(|c| c.is_nil()) {
            return Ok(Value::Nil);
        }
        let func = crate::eval::resolve_callable(&args[0], env_rc)?;
        let mut call_args = Vec::with_capacity(cursors.len());
        let mut results = Vec::new();

        loop {
            call_args.clear();
            let mut exhausted = false;
            for (idx, cursor) in cursors.iter_mut().enumerate() {
                match *cursor {
                    Value::Nil => {
                        exhausted = true;
                        break;
                    }
                    Value::Cons(c) => {
                        call_args.push(c.car.clone());
                        *cursor = &c.cdr;
                    }
                    _ => {
                        return Err(LispError::TypeError {
                            expected: "list",
                            actual: args[idx + 1].to_string(),
                        });
                    }
                }
            }
            if exhausted {
                break;
            }
            results.push(crate::eval::apply(&func, &call_args, env_rc)?);
        }

        Ok(Value::from_slice(&results))
    });
}

/// What is left after the last cons cell: nil for a proper list.
pub(crate) fn list_tail(val: &Value) -> &Value {
    let mut curr = val;
    while let Value::Cons(c) = curr {
        curr = &c.cdr;
    }
    curr
}

/// The error for a list that ends in a dotted tail, as the reference words it.
pub(crate) fn bad_list(val: &Value) -> LispError {
    LispError::Eval(format!("bad list: {}", list_tail(val)))
}

fn is_proper_list(val: &Value) -> bool {
    let mut curr = val;
    while let Value::Cons(c) = curr {
        curr = &c.cdr;
    }
    curr.is_nil()
}

fn append_list_items(val: &Value, out: &mut Vec<Value>) {
    let mut curr = val;
    while let Value::Cons(c) = curr {
        out.push(c.car.clone());
        curr = &c.cdr;
    }
}
