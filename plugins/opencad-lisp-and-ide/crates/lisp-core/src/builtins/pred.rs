use crate::ast::{Symbol, Value};
use crate::env::Env;
use crate::error::LispError;

pub fn register(env: &mut Env) {
    env.def_subr("=", |args, _| {
        if args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "at least 1", actual: 0 });
        }
        let first = &args[0];
        for arg in &args[1..] {
            if !values_eq_op(first, arg) {
                return Ok(Value::Nil);
            }
        }
        Ok(Value::T)
    });

    env.def_subr("/=", |args, _| {
        if args.is_empty() {
            return Err(LispError::WrongArgCount { expected: "at least 1", actual: 0 });
        }
        if args.len() == 1 {
            return Ok(Value::T);
        }
        for pair in args.windows(2) {
            if values_eq_op(&pair[0], &pair[1]) {
                return Ok(Value::Nil);
            }
        }
        Ok(Value::T)
    });

    env.def_subr("<", |args, _| {
        if args.is_empty() { return Err(LispError::WrongArgCount { expected: "at least 1", actual: 0 }); }
        if let Value::Str(first_str) = &args[0] {
            let mut prev = first_str.as_str();
            for arg in &args[1..] {
                match arg {
                    Value::Str(s) => {
                        if !(prev < s.as_str()) { return Ok(Value::Nil); }
                        prev = s.as_str();
                    }
                    other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
                }
            }
            return Ok(Value::T);
        }
        let mut prev = to_num(&args[0])?;
        for arg in &args[1..] {
            let curr = to_num(arg)?;
            if !(prev < curr) { return Ok(Value::Nil); }
            prev = curr;
        }
        Ok(Value::T)
    });

    env.def_subr("<=", |args, _| {
        if args.is_empty() { return Err(LispError::WrongArgCount { expected: "at least 1", actual: 0 }); }
        if let Value::Str(first_str) = &args[0] {
            let mut prev = first_str.as_str();
            for arg in &args[1..] {
                match arg {
                    Value::Str(s) => {
                        if !(prev <= s.as_str()) { return Ok(Value::Nil); }
                        prev = s.as_str();
                    }
                    other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
                }
            }
            return Ok(Value::T);
        }
        let mut prev = to_num(&args[0])?;
        for arg in &args[1..] {
            let curr = to_num(arg)?;
            if !(prev <= curr) { return Ok(Value::Nil); }
            prev = curr;
        }
        Ok(Value::T)
    });

    env.def_subr(">", |args, _| {
        if args.is_empty() { return Err(LispError::WrongArgCount { expected: "at least 1", actual: 0 }); }
        if let Value::Str(first_str) = &args[0] {
            let mut prev = first_str.as_str();
            for arg in &args[1..] {
                match arg {
                    Value::Str(s) => {
                        if !(prev > s.as_str()) { return Ok(Value::Nil); }
                        prev = s.as_str();
                    }
                    other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
                }
            }
            return Ok(Value::T);
        }
        let mut prev = to_num(&args[0])?;
        for arg in &args[1..] {
            let curr = to_num(arg)?;
            if !(prev > curr) { return Ok(Value::Nil); }
            prev = curr;
        }
        Ok(Value::T)
    });

    env.def_subr(">=", |args, _| {
        if args.is_empty() { return Err(LispError::WrongArgCount { expected: "at least 1", actual: 0 }); }
        if let Value::Str(first_str) = &args[0] {
            let mut prev = first_str.as_str();
            for arg in &args[1..] {
                match arg {
                    Value::Str(s) => {
                        if !(prev >= s.as_str()) { return Ok(Value::Nil); }
                        prev = s.as_str();
                    }
                    other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
                }
            }
            return Ok(Value::T);
        }
        let mut prev = to_num(&args[0])?;
        for arg in &args[1..] {
            let curr = to_num(arg)?;
            if !(prev >= curr) { return Ok(Value::Nil); }
            prev = curr;
        }
        Ok(Value::T)
    });

    env.def_subr("EQ", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        // Atoms compare by value or handle;
        // lists and user functions compare by object identity.
        let is_eq = match (&args[0], &args[1]) {
            (Value::Nil, Value::Nil) => true,
            (Value::T, Value::T) => true,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Real(a), Value::Real(b)) => a == b,
            // A whole real and the same integer are eq, as in the reference.
            (Value::Int(a), Value::Real(b)) | (Value::Real(b), Value::Int(a)) => *a as f64 == *b,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Sym(a), Value::Sym(b)) => a == b,
            (Value::Cons(a), Value::Cons(b)) => std::rc::Rc::ptr_eq(a, b),
            (Value::Subr(a), Value::Subr(b)) => a.name == b.name,
            (Value::USubr(a), Value::USubr(b)) => std::sync::Arc::ptr_eq(a, b),
            (Value::Ename(a), Value::Ename(b)) => a == b,
            (Value::PickSet(a), Value::PickSet(b)) => a == b,
            (Value::SafeArray(a), Value::SafeArray(b)) => std::rc::Rc::ptr_eq(a, b),
            (Value::Variant(a), Value::Variant(b)) => std::rc::Rc::ptr_eq(a, b),
            (Value::VlaObject(a), Value::VlaObject(b)) => a == b,
            (Value::File(a), Value::File(b)) => a == b,
            (Value::CatchError(a), Value::CatchError(b)) => a == b,
            _ => false,
        };
        Ok(if is_eq { Value::T } else { Value::Nil })
    });

    env.def_subr("EQUAL", |args, _| {
        match args.len() {
            2 => {
                if args[0] == args[1] { Ok(Value::T) } else { Ok(Value::Nil) }
            }
            3 => {
                let fuzz = match &args[2] {
                    Value::Int(n) => *n as f64,
                    Value::Real(r) => *r,
                    other => return Err(LispError::TypeError { expected: "fuzz real", actual: other.to_string() }),
                };
                if equal_with_fuzz(&args[0], &args[1], fuzz) { Ok(Value::T) } else { Ok(Value::Nil) }
            }
            n => Err(LispError::WrongArgCount { expected: "2 or 3", actual: n }),
        }
    });

    env.def_subr("NOT", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        if args[0].is_nil() { Ok(Value::T) } else { Ok(Value::Nil) }
    });

    env.def_subr("NULL", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        if args[0].is_nil() { Ok(Value::T) } else { Ok(Value::Nil) }
    });

    env.def_subr("ATOM", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Cons(_) => Ok(Value::Nil),
            _ => Ok(Value::T),
        }
    });

    env.def_subr("LISTP", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Nil | Value::Cons(_) => Ok(Value::T),
            _ => Ok(Value::Nil),
        }
    });

    env.def_subr("VL-CONSP", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Cons(_) => Ok(Value::T),
            _ => Ok(Value::Nil),
        }
    });

    env.def_subr("NUMBERP", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(_) | Value::Real(_) => Ok(Value::T),
            _ => Ok(Value::Nil),
        }
    });

    env.def_subr("MINUSP", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(n) => if *n < 0 { Ok(Value::T) } else { Ok(Value::Nil) },
            Value::Real(r) => if *r < 0.0 { Ok(Value::T) } else { Ok(Value::Nil) },
            other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        }
    });

    env.def_subr("ZEROP", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(n) => if *n == 0 { Ok(Value::T) } else { Ok(Value::Nil) },
            Value::Real(r) => if r.abs() < 1e-12 { Ok(Value::T) } else { Ok(Value::Nil) },
            other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
        }
    });

    env.def_subr("TYPE", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        if args[0].is_nil() {
            Ok(Value::Nil)
        } else {
            Ok(Value::Sym(Symbol::new(args[0].type_name())))
        }
    });
}

fn to_num(val: &Value) -> Result<f64, LispError> {
    match val {
        Value::Int(n) => Ok(*n as f64),
        Value::Real(r) => Ok(*r),
        other => Err(LispError::TypeError { expected: "number", actual: other.to_string() }),
    }
}

fn equal_with_fuzz(a: &Value, b: &Value, fuzz: f64) -> bool {
    let mut stack = vec![(a, b)];
    while let Some((lhs, rhs)) = stack.pop() {
        match (lhs, rhs) {
            (Value::Int(x), Value::Int(y)) => {
                if !((x.abs_diff(*y) as f64) <= fuzz) {
                    return false;
                }
            }
            (Value::Real(x), Value::Real(y)) => {
                if !((x - y).abs() <= fuzz) {
                    return false;
                }
            }
            (Value::Int(x), Value::Real(y)) => {
                if !(((*x as f64) - y).abs() <= fuzz) {
                    return false;
                }
            }
            (Value::Real(x), Value::Int(y)) => {
                if !((x - (*y as f64)).abs() <= fuzz) {
                    return false;
                }
            }
            (Value::Cons(x), Value::Cons(y)) => {
                if !std::rc::Rc::ptr_eq(x, y) {
                    stack.push((&x.cdr, &y.cdr));
                    stack.push((&x.car, &y.car));
                }
            }
            (other_a, other_b) => {
                if other_a != other_b {
                    return false;
                }
            }
        }
    }
    true
}

/// Value equality for standard CAD LISP `=` and `/=`: compares numbers with
/// `Int`/`Real` coercion and compares all other types structurally/by identity,
/// returning `false` (never raising a type error) when types differ.
fn values_eq_op(a: &Value, b: &Value) -> bool {
    let mut stack = vec![(a, b)];
    while let Some((lhs, rhs)) = stack.pop() {
        let eq = match (lhs, rhs) {
            (Value::Nil, Value::Nil) => true,
            (Value::T, Value::T) => true,
            (Value::Int(x), Value::Int(y)) => x == y,
            (Value::Real(x), Value::Real(y)) => (x - y).abs() <= 1e-12,
            (Value::Int(x), Value::Real(y)) => ((*x as f64) - y).abs() <= 1e-12,
            (Value::Real(x), Value::Int(y)) => (x - (*y as f64)).abs() <= 1e-12,
            (Value::Str(x), Value::Str(y)) => x == y,
            (Value::Sym(x), Value::Sym(y)) => x == y,
            (Value::Ename(x), Value::Ename(y)) => x == y,
            (Value::PickSet(x), Value::PickSet(y)) => x == y,
            (Value::SafeArray(x), Value::SafeArray(y)) => std::rc::Rc::ptr_eq(x, y),
            (Value::Variant(x), Value::Variant(y)) => std::rc::Rc::ptr_eq(x, y),
            (Value::VlaObject(x), Value::VlaObject(y)) => x == y,
            (Value::File(x), Value::File(y)) => x == y,
            (Value::CatchError(x), Value::CatchError(y)) => x == y,
            (Value::Subr(x), Value::Subr(y)) => x.name == y.name,
            (Value::USubr(x), Value::USubr(y)) => std::sync::Arc::ptr_eq(x, y),
            (Value::Cons(x), Value::Cons(y)) => {
                if !std::rc::Rc::ptr_eq(x, y) {
                    stack.push((&x.cdr, &y.cdr));
                    stack.push((&x.car, &y.car));
                }
                continue;
            }
            _ => false,
        };
        if !eq {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use crate::ast::{Symbol, Value};
    use crate::error::LispError;
    use crate::{create_default_env, eval_str};

    fn eq_of(src: &str, env: &mut std::rc::Rc<std::cell::RefCell<crate::env::Env>>) -> Value {
        eval_str(src, env).unwrap_or_else(|e| panic!("{src} failed: {e}"))
    }

    fn assert_eq_t(src: &str, env: &mut std::rc::Rc<std::cell::RefCell<crate::env::Env>>) {
        assert_eq!(eq_of(src, env), Value::T, "expected T for {src}");
    }

    fn assert_eq_nil(src: &str, env: &mut std::rc::Rc<std::cell::RefCell<crate::env::Env>>) {
        assert_eq!(eq_of(src, env), Value::Nil, "expected nil for {src}");
    }

    #[test]
    fn eq_nil_and_t() {
        let mut env = create_default_env();
        assert_eq_t("(eq nil nil)", &mut env);
        assert_eq_t("(eq 'nil nil)", &mut env);
        assert_eq_t("(eq '() nil)", &mut env);
        assert_eq_t("(eq T T)", &mut env);
        assert_eq_t("(eq 't T)", &mut env);
        assert_eq_nil("(eq nil T)", &mut env);
    }

    #[test]
    fn eq_numbers_by_value() {
        let mut env = create_default_env();
        assert_eq_t("(eq 42 42)", &mut env);
        assert_eq_nil("(eq 42 43)", &mut env);
        assert_eq_t("(eq 1.5 1.5)", &mut env);
        assert_eq_t("(eq (+ 1.0 0.5) 1.5)", &mut env);
        assert_eq_t("(progn (setq r 1.5) (eq r r))", &mut env);
        assert_eq_nil("(eq 1.5 2.5)", &mut env);
        assert_eq_t("(eq 1 1.0)", &mut env);
        assert_eq_nil("(eq 1 1.5)", &mut env);
        assert_eq_nil("(eq \"1\" 1)", &mut env);
    }

    #[test]
    fn eq_strings_and_symbols() {
        let mut env = create_default_env();
        assert_eq_t("(eq \"LINE\" \"LINE\")", &mut env);
        assert_eq_t("(eq (strcat \"LI\" \"NE\") \"LINE\")", &mut env);
        assert_eq_t("(eq (strcase \"y\") \"Y\")", &mut env);
        assert_eq_t("(progn (setq s \"LINE\" s2 s) (eq s s2))", &mut env);
        assert_eq_nil("(eq \"LINE\" \"line\")", &mut env);
        assert_eq_t("(eq 'abc 'ABC)", &mut env);
        assert_eq_nil("(eq 'abc 'def)", &mut env);
    }

    #[test]
    fn eq_lists_by_identity() {
        let mut env = create_default_env();
        eq_of("(setq f1 '(a b c) f2 '(a b c) f3 f2)", &mut env);
        assert_eq_nil("(eq f1 f2)", &mut env);
        assert_eq_nil("(eq f1 f3)", &mut env);
        assert_eq_t("(eq f2 f3)", &mut env);
        assert_eq_nil("(eq (list 1 2) (list 1 2))", &mut env);
        assert_eq_t("(eq (cdr f1) (cdr f1))", &mut env);
        assert_eq_t("(equal f1 f2)", &mut env);
    }

    #[test]
    fn eq_functions() {
        let mut env = create_default_env();
        assert_eq_t("(eq + +)", &mut env);
        assert_eq_t("(eq car car)", &mut env);
        assert_eq_nil("(eq + -)", &mut env);
        eq_of("(defun foo (x) x)", &mut env);
        eq_of("(setq bar foo)", &mut env);
        assert_eq_t("(eq foo foo)", &mut env);
        assert_eq_t("(eq foo bar)", &mut env);
        assert_eq_nil("(eq (lambda (x) x) (lambda (x) x))", &mut env);
        eq_of("(defun g1 (x) x)", &mut env);
        eq_of("(defun g2 (x) x)", &mut env);
        assert_eq_nil("(eq g1 g2)", &mut env);
    }

    #[test]
    fn eq_handles() {
        let mut env = create_default_env();
        {
            let mut e = env.borrow_mut();
            e.set_local(Symbol::new("E1"), Value::Ename(7));
            e.set_local(Symbol::new("E1B"), Value::Ename(7));
            e.set_local(Symbol::new("E2"), Value::Ename(8));
            e.set_local(Symbol::new("SS1"), Value::PickSet(3));
            e.set_local(Symbol::new("SS2"), Value::PickSet(4));
            e.set_local(Symbol::new("O1"), Value::VlaObject(7));
            e.set_local(Symbol::new("O2"), Value::VlaObject(9));
            e.set_local(Symbol::new("F1"), Value::File(std::rc::Rc::new(crate::ast::FileHandle::synthetic(1))));
            e.set_local(Symbol::new("F2"), Value::File(std::rc::Rc::new(crate::ast::FileHandle::synthetic(2))));
        }
        assert_eq_t("(eq e1 e1b)", &mut env);
        assert_eq_nil("(eq e1 e2)", &mut env);
        assert_eq_t("(eq ss1 ss1)", &mut env);
        assert_eq_nil("(eq ss1 ss2)", &mut env);
        assert_eq_t("(eq o1 o1)", &mut env);
        assert_eq_nil("(eq o1 o2)", &mut env);
        assert_eq_nil("(eq e1 o1)", &mut env);
        assert_eq_t("(eq f1 f1)", &mut env);
        assert_eq_nil("(eq f1 f2)", &mut env);

        eq_of("(setq err (vl-catch-all-apply 'error '(\"boom\")) err2 err)", &mut env);
        assert_eq_t("(vl-catch-all-error-p err)", &mut env);
        assert_eq_t("(eq err err2)", &mut env);
    }

    #[test]
    fn eq_arity_errors() {
        let mut env = create_default_env();
        for src in ["(eq)", "(eq 1)", "(eq 1 2 3)"] {
            assert!(
                matches!(eval_str(src, &mut env), Err(LispError::WrongArgCount { .. })),
                "expected WrongArgCount for {src}"
            );
        }
    }

    #[test]
    fn princ_quiet_symbol_is_distinct_from_nil() {
        let mut env = create_default_env();
        let q = eq_of("(princ)", &mut env);
        assert!(q.is_quiet_symbol());
        assert_eq!(eq_of("(type (princ))", &mut env), Value::Sym(Symbol::new("SYM")));
        assert_eq!(eq_of("(vl-symbol-name (princ))", &mut env), Value::Str(String::new()));
        assert_eq_nil("(null (princ))", &mut env);
        assert_eq_nil("(eq (princ) nil)", &mut env);
        assert_eq_t("(eq (princ) (princ))", &mut env);
        assert_eq_t("(eq (princ) (prin1))", &mut env);
        assert!(eq_of("(prin1)", &mut env).is_quiet_symbol());
        assert!(eq_of("(print)", &mut env).is_quiet_symbol());
    }

    #[test]
    fn equal_with_fuzz_handles_extreme_ints_and_nan_fuzz() {
        use super::equal_with_fuzz;
        assert!(!equal_with_fuzz(&Value::Int(i64::MIN), &Value::Int(1), 0.0));
        assert!(!equal_with_fuzz(&Value::Int(i64::MIN), &Value::Int(i64::MAX), 0.0));
        assert!(equal_with_fuzz(&Value::Int(i64::MIN), &Value::Int(i64::MIN), 0.0));
        assert!(!equal_with_fuzz(&Value::Int(1), &Value::Int(1), f64::NAN));
        assert!(!equal_with_fuzz(&Value::Real(1.0), &Value::Real(1.0), -0.1));
    }
}
