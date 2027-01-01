use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::ast::{
    Symbol, UserFunction, Value, SYM_AND, SYM_BOUNDP, SYM_COND, SYM_DEFUN, SYM_ERROR, SYM_EVAL,
    SYM_FOREACH, SYM_FUNCTION, SYM_IF, SYM_LAMBDA, SYM_LET, SYM_OR, SYM_PROGN, SYM_QUASIQUOTE,
    SYM_QUOTE, SYM_REPEAT, SYM_SET, SYM_SETQ, SYM_SLASH, SYM_TRACE, SYM_UNQUOTE,
    SYM_UNQUOTE_SPLICING, SYM_UNTRACE, SYM_VLAX_COLL_ITEMS, SYM_VLAX_FOR, SYM_VLAX_GET_PROP,
    SYM_VLAX_INVOKE, SYM_VLAX_PUT_PROP, SYM_WHILE,
};
use crate::env::Env;
use crate::error::{
    active_call_depth, debug_enter_cons, debug_exit_cons, debug_pop_depth, has_traced_functions,
    is_debug_hook_enabled, is_function_traced, pop_active_frame, push_active_call,
    record_error_frame, record_error_primitive, record_failing_expr, LispError,
};

/// Maximum user function call recursion depth before raising `LispError::StackOverflow`.
pub const MAX_CALL_DEPTH: usize = 2500;

/// Maximum structural evaluation nesting before raising `LispError::StackOverflow`.
const MAX_EVAL_NESTING: usize = 10_000;

/// Maximum quasiquote AST nesting depth before raising `LispError::StackOverflow`.
const MAX_QUASIQUOTE_DEPTH: usize = 512;

thread_local! {
    static CURRENT_CALL_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static CURRENT_EVAL_NESTING: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Whether a program has bound `T` (a parameter or local named `T`, or a
    /// `setq` of it). Until then `T` evaluates to itself without a lookup.
    static T_REBOUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `T` read as a symbol: the reader gives `Value::T`, but a program may still
/// name a parameter or local `T` and set it, as in `(defun c:b0 (/ t j) ...)`.
fn t_symbol() -> Symbol {
    T_REBOUND.with(|c| c.set(true));
    crate::ast::SYM_T
}

struct CellDepthGuard {
    cell: &'static std::thread::LocalKey<std::cell::Cell<usize>>,
    prev: usize,
}

impl CellDepthGuard {
    fn push(
        cell: &'static std::thread::LocalKey<std::cell::Cell<usize>>,
        next: usize,
        limit: usize,
    ) -> Result<Self, LispError> {
        if next > limit {
            return Err(LispError::StackOverflow);
        }
        let prev = cell.with(|c| {
            let p = c.get();
            c.set(next);
            p
        });
        Ok(Self { cell, prev })
    }
}

impl Drop for CellDepthGuard {
    fn drop(&mut self) {
        self.cell.with(|c| c.set(self.prev));
    }
}

/// Maximum depth tracked in live `ACTIVE_CALL_STACK` for `(vl-bt)`.
const MAX_ACTIVE_BT_DEPTH: usize = 64;

struct ActiveFrameGuard(bool);

impl Drop for ActiveFrameGuard {
    fn drop(&mut self) {
        if self.0 {
            pop_active_frame();
        }
    }
}

struct DebugConsGuard {
    active: bool,
    completed: bool,
}

impl Drop for DebugConsGuard {
    fn drop(&mut self) {
        if self.active && !self.completed {
            debug_pop_depth();
        }
    }
}

#[inline(never)]
fn trace_enter_subr(name: &str, args: &[Value]) {
    let indent = "  ".repeat(active_call_depth());
    let call_str = if args.is_empty() {
        format!("({name})")
    } else {
        let a_str = args
            .iter()
            .map(|a| a.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        format!("({name} {a_str})")
    };
    crate::write_output(&format!("{indent}Entering {call_str}\n"));
}

#[inline(never)]
fn trace_exit_subr(name: &str, res: &Result<Value, LispError>) {
    let indent = "  ".repeat(active_call_depth());
    match res {
        Ok(val) => crate::write_output(&format!("{indent}{name} -> {val}\n")),
        Err(e) => crate::write_output(&format!("{indent}{name} !-> {e}\n")),
    }
}

#[inline(never)]
fn trace_enter_usubr(user_fn: &UserFunction, args: &[Value], depth: usize) {
    let indent = "  ".repeat(depth);
    crate::write_output(&format!("{indent}Entering {}\n", user_fn.format_call(args)));
}

#[inline(never)]
fn trace_exit_usubr(user_fn: &UserFunction, res: &Result<Value, LispError>, depth: usize) {
    let indent = "  ".repeat(depth);
    let name = user_fn.display_name();
    match res {
        Ok(val) => crate::write_output(&format!("{indent}{name} -> {val}\n")),
        Err(e) => crate::write_output(&format!("{indent}{name} !-> {e}\n")),
    }
}

thread_local! {
    /// Reusable pool of argument buffers so function calls do not allocate a fresh
    /// `Vec<Value>` on the heap while keeping `eval_with_depth`'s stack frame tiny.
    static ARG_BUF_POOL: RefCell<Vec<Vec<Value>>> = const { RefCell::new(Vec::new()) };
}

struct PooledArgs(Vec<Value>);

impl PooledArgs {
    #[inline]
    fn take() -> Self {
        let buf = ARG_BUF_POOL.with(|pool| pool.borrow_mut().pop()).unwrap_or_default();
        Self(buf)
    }

    #[inline]
    fn push(&mut self, val: Value) {
        self.0.push(val);
    }

    #[inline]
    fn as_slice(&self) -> &[Value] {
        self.0.as_slice()
    }
}

impl Drop for PooledArgs {
    #[inline]
    fn drop(&mut self) {
        self.0.clear();
        let buf = std::mem::take(&mut self.0);
        if buf.capacity() > 0 && buf.capacity() <= 64 {
            let _ = ARG_BUF_POOL.try_with(|pool| {
                let mut p = pool.borrow_mut();
                if p.len() < 128 {
                    p.push(buf);
                }
            });
        }
    }
}

/// Checks that `val` is a proper list (`Nil` or cons chain ending in `Nil`) without allocating.
#[inline]
fn is_proper_list(val: &Value) -> bool {
    let mut curr = val;
    while let Value::Cons(c) = curr {
        curr = &c.cdr;
    }
    curr.is_nil()
}

/// Counts the elements of a proper list without allocating; returns `None` if dotted/improper.
#[inline]
fn proper_list_len(val: &Value) -> Option<usize> {
    let mut len = 0usize;
    let mut curr = val;
    while let Value::Cons(c) = curr {
        len += 1;
        curr = &c.cdr;
    }
    if curr.is_nil() {
        Some(len)
    } else {
        None
    }
}

/// Evaluates every expression in a proper cons list `head` in order, returning the last result.
#[inline]
fn eval_body_list(
    head: &Value,
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Value, LispError> {
    let mut last = Value::Nil;
    let mut curr = head;
    while let Value::Cons(c) = curr {
        last = eval_with_depth(&c.car, env, call_depth)?;
        curr = &c.cdr;
    }
    Ok(last)
}

/// Resolves a callable expression (symbol or quoted `(LAMBDA ...)`) once so higher-order
/// loops (`mapcar`, `vl-sort`, `vl-every`, `vl-some`, etc.) do not re-lookup symbols or
/// re-construct `UserFunction` closures on every iteration.
pub fn resolve_callable(func: &Value, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    let mut current = func.clone();
    for _ in 0..8 {
        match &current {
            Value::Subr(_) | Value::USubr(_) => return Ok(current),
            Value::Sym(sym) => {
                if let Some(resolved) = env.borrow().get(sym) {
                    current = resolved;
                } else {
                    // Keep unresolved symbol so dynamic `VLA-*` dispatch in `apply_with_depth` works.
                    return Ok(current);
                }
            }
            Value::Cons(c) => {
                if matches!(c.car, Value::Sym(SYM_LAMBDA)) {
                    return eval_lambda(&c.cdr);
                }
                return Ok(current);
            }
            _ => return Ok(current),
        }
    }
    Ok(current)
}

/// Evaluates a Lisp expression in the given environment.
pub fn eval(expr: &Value, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    let depth = CURRENT_CALL_DEPTH.with(|c| c.get());
    eval_with_depth(expr, env, depth)
}

/// Evaluates a Lisp expression tracking user function call depth to prevent OS thread stack overflow.
pub fn eval_with_depth(
    expr: &Value,
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Value, LispError> {
    let effective_depth = call_depth.max(CURRENT_CALL_DEPTH.with(|c| c.get()));
    if effective_depth > MAX_CALL_DEPTH {
        return Err(LispError::StackOverflow);
    }

    let cons_rc = match expr {
        Value::T => {
            if T_REBOUND.with(|c| c.get()) {
                if let Some(value) = env.borrow().get(&crate::ast::SYM_T) {
                    return Ok(value);
                }
            }
            return Ok(Value::T);
        }
        Value::Nil | Value::Int(_) | Value::Real(_) | Value::Str(_) => {
            return Ok(expr.clone());
        }
        Value::Subr(_)
        | Value::USubr(_)
        | Value::Ename(_)
        | Value::PickSet(_)
        | Value::SafeArray(_)
        | Value::Variant(_)
        | Value::VlaObject(_)
        | Value::CatchError(_)
        | Value::File(_) => return Ok(expr.clone()),
        Value::Sym(sym) => return Ok(env.borrow().get(sym).unwrap_or(Value::Nil)),
        Value::Cons(cons_rc) => cons_rc,
    };

    let next_nesting = CURRENT_EVAL_NESTING.with(|c| c.get()) + 1;
    let _nesting_guard = CellDepthGuard::push(&CURRENT_EVAL_NESTING, next_nesting, MAX_EVAL_NESTING)?;
    let _call_guard = CellDepthGuard::push(&CURRENT_CALL_DEPTH, effective_depth, MAX_CALL_DEPTH)?;
    let call_depth = effective_depth;

    let is_debug = is_debug_hook_enabled();
    let mut dbg_guard = DebugConsGuard {
        active: if is_debug {
            debug_enter_cons(expr, env)?
        } else {
            false
        },
        completed: false,
    };

    let car = &cons_rc.car;
    let cdr = &cons_rc.cdr;

    let res = 'eval_cons: {
        // Check for special forms if car is a symbol (pure u32 integer match on pre-interned IDs)
        if let Value::Sym(op_sym) = *car {
            match op_sym {
                // `function` is `quote` for a function: there is no compiler here.
                SYM_QUOTE | SYM_FUNCTION => break 'eval_cons eval_quote(op_sym.as_str(), expr, cdr),
                SYM_QUASIQUOTE => break 'eval_cons eval_quasiquote_form(expr, cdr, env, call_depth),

                SYM_UNQUOTE | SYM_UNQUOTE_SPLICING => {
                    record_error_primitive(op_sym.as_str());
                    record_failing_expr(expr);
                    break 'eval_cons Err(LispError::Syntax(
                        "unquote or unquote-splicing outside of quasiquote".into(),
                    ));
                }

                SYM_SETQ => {
                    let res = eval_setq(cdr, env, call_depth);
                    if let Err(ref e) = res {
                        if !matches!(e, LispError::UserExit | LispError::ExitWithValue) {
                            record_error_primitive("SETQ");
                            record_failing_expr(expr);
                        }
                    }
                    break 'eval_cons res;
                }
                SYM_DEFUN => {
                    let res = eval_defun(cdr, env);
                    if let Err(ref e) = res {
                        if !matches!(e, LispError::UserExit | LispError::ExitWithValue) {
                            record_error_primitive("DEFUN");
                            record_failing_expr(expr);
                        }
                    }
                    break 'eval_cons res;
                }
                SYM_LAMBDA => {
                    let res = eval_lambda(cdr);
                    if let Err(ref e) = res {
                        if !matches!(e, LispError::UserExit | LispError::ExitWithValue) {
                            record_error_primitive("LAMBDA");
                            record_failing_expr(expr);
                        }
                    }
                    break 'eval_cons res;
                }

                SYM_IF => {
                    let (test_expr, then_expr, else_expr) = match unpack_if(expr, cdr) {
                        Ok(parts) => parts,
                        Err(e) => break 'eval_cons Err(e),
                    };
                    let test_res = match eval_with_depth(test_expr, env, call_depth) {
                        Ok(v) => v,
                        Err(e) => break 'eval_cons Err(e),
                    };
                    break 'eval_cons if test_res.is_truthy() {
                        eval_with_depth(then_expr, env, call_depth)
                    } else if let Some(el) = else_expr {
                        eval_with_depth(el, env, call_depth)
                    } else {
                        Ok(Value::Nil)
                    };
                }
                SYM_COND => break 'eval_cons eval_cond(cdr, env, call_depth),
                SYM_WHILE => break 'eval_cons eval_while(cdr, env, call_depth),
                SYM_REPEAT => break 'eval_cons eval_repeat(cdr, env, call_depth),
                SYM_FOREACH => break 'eval_cons eval_foreach(cdr, env, call_depth),
                SYM_VLAX_FOR => break 'eval_cons eval_vlax_for(cdr, env, call_depth),
                SYM_PROGN => break 'eval_cons eval_progn(cdr, env, call_depth),
                SYM_AND => break 'eval_cons eval_and(cdr, env, call_depth),
                SYM_OR => break 'eval_cons eval_or(cdr, env, call_depth),
                SYM_EVAL => break 'eval_cons eval_eval_form(expr, cdr, env, call_depth),
                SYM_SET => break 'eval_cons eval_set_form(expr, cdr, env, call_depth),
                SYM_BOUNDP => break 'eval_cons eval_boundp_form(expr, cdr, env, call_depth),
                SYM_TRACE => break 'eval_cons eval_trace(cdr, env, call_depth),
                SYM_UNTRACE => break 'eval_cons eval_untrace(cdr, env, call_depth),
                SYM_LET => break 'eval_cons eval_let(cdr, env, call_depth),

                _ => {}
            }
        }

        // Normal function application: evaluate operator and all arguments
        let func = match car {
            Value::Sym(op_sym) => {
                let maybe_f = env.borrow().get(op_sym);
                if let Some(f) = maybe_f {
                    f
                } else if op_sym.as_str() == "DEFUN-Q" {
                    break 'eval_cons eval_defun_q(cdr, env);
                } else {
                    match try_eval_dynamic_vla(op_sym.as_str(), cdr, env, call_depth) {
                        Ok(Some(vla_res)) => break 'eval_cons Ok(vla_res),
                        Ok(None) => {
                            record_failing_expr(expr);
                            break 'eval_cons Err(LispError::UnboundSymbol(op_sym.to_string()));
                        }
                        Err(e) => break 'eval_cons Err(e),
                    }
                }
            }
            _ => match eval_with_depth(car, env, call_depth) {
                Ok(f) => f,
                Err(e) => break 'eval_cons Err(e),
            },
        };

        let mut evaluated_args = PooledArgs::take();
        let mut arg_curr = cdr;
        while let Value::Cons(c) = arg_curr {
            match eval_with_depth(&c.car, env, call_depth) {
                Ok(v) => evaluated_args.push(v),
                Err(e) => break 'eval_cons Err(e),
            }
            arg_curr = &c.cdr;
        }
        if !arg_curr.is_nil() {
            break 'eval_cons Err(LispError::Syntax("Malformed function argument list".into()));
        }

        let res = apply_with_depth(&func, evaluated_args.as_slice(), env, call_depth);
        if let Err(ref e) = res {
            if !matches!(e, LispError::UserExit | LispError::ExitWithValue) {
                record_failing_expr(expr);
            }
        }
        res
    };

    match res {
        Ok(val) => {
            if dbg_guard.active {
                dbg_guard.completed = true;
                debug_exit_cons(expr, &val, env)?;
            }
            Ok(val)
        }
        Err(e) => {
            crate::error::record_error_place(expr);
            Err(e)
        }
    }
}

#[inline(never)]
fn eval_quote(op_name: &str, expr: &Value, cdr: &Value) -> Result<Value, LispError> {
    let Value::Cons(c) = cdr else {
        if cdr.is_nil() {
            record_error_primitive(op_name);
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "1",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid quote syntax".into()));
    };
    if !c.cdr.is_nil() {
        if let Some(extra) = proper_list_len(&c.cdr) {
            record_error_primitive(op_name);
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "1",
                actual: 1 + extra,
            });
        }
        return Err(LispError::Syntax("Invalid quote syntax".into()));
    }
    Ok(c.car.clone())
}

#[inline(never)]
fn eval_quasiquote_form(
    expr: &Value,
    cdr: &Value,
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Value, LispError> {
    let Value::Cons(c) = cdr else {
        if cdr.is_nil() {
            record_error_primitive("QUASIQUOTE");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "1",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid quasiquote syntax".into()));
    };
    if !c.cdr.is_nil() {
        if let Some(extra) = proper_list_len(&c.cdr) {
            record_error_primitive("QUASIQUOTE");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "1",
                actual: 1 + extra,
            });
        }
        return Err(LispError::Syntax("Invalid quasiquote syntax".into()));
    }
    eval_quasiquote(&c.car, env, 0, call_depth, 0)
}

#[inline(never)]
fn unpack_if<'a>(
    expr: &Value,
    cdr: &'a Value,
) -> Result<(&'a Value, &'a Value, Option<&'a Value>), LispError> {
    let Value::Cons(c1) = cdr else {
        if cdr.is_nil() {
            record_error_primitive("IF");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (test then [else])",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid if syntax".into()));
    };
    let Value::Cons(c2) = &c1.cdr else {
        if c1.cdr.is_nil() {
            record_error_primitive("IF");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "2 or 3 (test then [else])",
                actual: 1,
            });
        }
        return Err(LispError::Syntax("Invalid if syntax".into()));
    };
    let else_expr = match &c2.cdr {
        Value::Nil => None,
        Value::Cons(c3) => {
            if !c3.cdr.is_nil() {
                if let Some(extra) = proper_list_len(&c3.cdr) {
                    record_error_primitive("IF");
                    record_failing_expr(expr);
                    return Err(LispError::WrongArgCount {
                        expected: "2 or 3 (test then [else])",
                        actual: 3 + extra,
                    });
                }
                return Err(LispError::Syntax("Invalid if syntax".into()));
            }
            Some(&c3.car)
        }
        _ => return Err(LispError::Syntax("Invalid if syntax".into())),
    };
    Ok((&c1.car, &c2.car, else_expr))
}

#[inline(never)]
fn eval_progn(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let mut last = Value::Nil;
    let mut curr = cdr;
    while let Value::Cons(c) = curr {
        last = eval_with_depth(&c.car, env, call_depth)?;
        curr = &c.cdr;
    }
    if !curr.is_nil() {
        return Err(LispError::Syntax("Invalid progn syntax".into()));
    }
    Ok(last)
}

#[inline(never)]
fn eval_and(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    // Like the reference, the result is T or nil, never the last value.
    let mut curr = cdr;
    while let Value::Cons(c) = curr {
        let res = eval_with_depth(&c.car, env, call_depth)?;
        if !res.is_truthy() {
            return Ok(Value::Nil);
        }
        curr = &c.cdr;
    }
    if !curr.is_nil() {
        return Err(LispError::Syntax("Invalid and syntax".into()));
    }
    Ok(Value::T)
}

#[inline(never)]
fn eval_or(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let mut curr = cdr;
    while let Value::Cons(c) = curr {
        let res = eval_with_depth(&c.car, env, call_depth)?;
        if res.is_truthy() {
            return Ok(Value::T);
        }
        curr = &c.cdr;
    }
    if !curr.is_nil() {
        return Err(LispError::Syntax("Invalid or syntax".into()));
    }
    Ok(Value::Nil)
}

#[inline(never)]
fn eval_eval_form(
    expr: &Value,
    cdr: &Value,
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Value, LispError> {
    let Value::Cons(c) = cdr else {
        if cdr.is_nil() {
            record_error_primitive("EVAL");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "1",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid eval syntax".into()));
    };
    if !c.cdr.is_nil() {
        if let Some(extra) = proper_list_len(&c.cdr) {
            record_error_primitive("EVAL");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "1",
                actual: 1 + extra,
            });
        }
        return Err(LispError::Syntax("Invalid eval syntax".into()));
    }
    let evaluated_arg = eval_with_depth(&c.car, env, call_depth)?;
    let next_depth = call_depth + 1;
    let _guard = CellDepthGuard::push(&CURRENT_CALL_DEPTH, next_depth, MAX_CALL_DEPTH)?;
    eval_with_depth(&evaluated_arg, env, next_depth)
}

#[inline(never)]
fn eval_set_form(
    expr: &Value,
    cdr: &Value,
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Value, LispError> {
    let Value::Cons(c1) = cdr else {
        if cdr.is_nil() {
            record_error_primitive("SET");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "2 (sym-expr val-expr)",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid set syntax".into()));
    };
    let Value::Cons(c2) = &c1.cdr else {
        if c1.cdr.is_nil() {
            record_error_primitive("SET");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "2 (sym-expr val-expr)",
                actual: 1,
            });
        }
        return Err(LispError::Syntax("Invalid set syntax".into()));
    };
    if !c2.cdr.is_nil() {
        if let Some(extra) = proper_list_len(&c2.cdr) {
            record_error_primitive("SET");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "2 (sym-expr val-expr)",
                actual: 2 + extra,
            });
        }
        return Err(LispError::Syntax("Invalid set syntax".into()));
    }
    let target = eval_with_depth(&c1.car, env, call_depth)?;
    let sym = match target {
        Value::Sym(s) => s,
        other => {
            record_error_primitive("SET");
            record_failing_expr(expr);
            return Err(LispError::TypeError {
                expected: "symbol",
                actual: other.to_string(),
            });
        }
    };
    let val = eval_with_depth(&c2.car, env, call_depth)?;
    Env::setq(env, sym, val.clone());
    Ok(val)
}

#[inline(never)]
fn eval_boundp_form(
    expr: &Value,
    cdr: &Value,
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Value, LispError> {
    let Value::Cons(c) = cdr else {
        if cdr.is_nil() {
            record_error_primitive("BOUNDP");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "1",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid boundp syntax".into()));
    };
    if !c.cdr.is_nil() {
        if let Some(extra) = proper_list_len(&c.cdr) {
            record_error_primitive("BOUNDP");
            record_failing_expr(expr);
            return Err(LispError::WrongArgCount {
                expected: "1",
                actual: 1 + extra,
            });
        }
        return Err(LispError::Syntax("Invalid boundp syntax".into()));
    }
    let target = eval_with_depth(&c.car, env, call_depth)?;
    let sym = match target {
        Value::Sym(s) => s,
        // The symbol T, whose value is T.
        Value::T => return Ok(Value::T),
        _ => return Ok(Value::Nil),
    };
    // A symbol set to nil is unbound, as in the reference.
    match env.borrow().get(&sym) {
        Some(value) if !value.is_nil() => Ok(Value::T),
        _ => Ok(Value::Nil),
    }
}

#[inline(never)]
fn eval_trace(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let args = cdr
        .to_vec()
        .ok_or_else(|| LispError::Syntax("Invalid trace syntax".into()))?;
    let mut last = Value::Nil;
    for arg in args {
        let sym_name = match &arg {
            Value::Sym(s) => s.as_str().to_string(),
            Value::Str(s) => s.to_ascii_uppercase(),
            _ => match eval_with_depth(&arg, env, call_depth)? {
                Value::Sym(s) => s.as_str().to_string(),
                Value::Str(s) => s.to_ascii_uppercase(),
                other => {
                    record_error_primitive("TRACE");
                    return Err(LispError::TypeError {
                        expected: "function symbol",
                        actual: other.to_string(),
                    });
                }
            },
        };
        crate::error::trace_function(&sym_name);
        last = Value::Sym(Symbol::new(&sym_name));
    }
    Ok(last)
}

#[inline(never)]
fn eval_untrace(
    cdr: &Value,
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Value, LispError> {
    let args = cdr
        .to_vec()
        .ok_or_else(|| LispError::Syntax("Invalid untrace syntax".into()))?;
    if args.is_empty() {
        let removed = crate::error::untrace_all();
        return Ok(removed
            .last()
            .map(|s| Value::Sym(Symbol::new(s)))
            .unwrap_or(Value::Nil));
    }
    let mut last = Value::Nil;
    for arg in args {
        let sym_name = match &arg {
            Value::Sym(s) => s.as_str().to_string(),
            Value::Str(s) => s.to_ascii_uppercase(),
            _ => match eval_with_depth(&arg, env, call_depth)? {
                Value::Sym(s) => s.as_str().to_string(),
                Value::Str(s) => s.to_ascii_uppercase(),
                other => {
                    record_error_primitive("UNTRACE");
                    return Err(LispError::TypeError {
                        expected: "function symbol",
                        actual: other.to_string(),
                    });
                }
            },
        };
        crate::error::untrace_function(&sym_name);
        last = Value::Sym(Symbol::new(&sym_name));
    }
    Ok(last)
}

#[inline(never)]
fn eval_setq(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let len = proper_list_len(cdr)
        .ok_or_else(|| LispError::Syntax("Invalid setq syntax".into()))?;
    if len % 2 != 0 {
        return Err(LispError::Syntax(
            "setq requires an even number of arguments (sym val ...)".into(),
        ));
    }
    let mut last_val = Value::Nil;
    let mut curr = cdr;
    while let Value::Cons(sym_cell) = curr {
        let sym = match sym_cell.car {
            Value::Sym(s) => s,
            Value::T => t_symbol(),
            ref other => {
                return Err(LispError::TypeError {
                    expected: "symbol to set",
                    actual: other.to_string(),
                })
            }
        };
        let Value::Cons(val_cell) = &sym_cell.cdr else {
            return Err(LispError::Syntax(
                "setq requires an even number of arguments (sym val ...)".into(),
            ));
        };
        let val = eval_with_depth(&val_cell.car, env, call_depth)?;
        Env::setq(env, sym, val.clone());
        last_val = val;
        curr = &val_cell.cdr;
    }
    Ok(last_val)
}

#[inline(never)]
fn eval_defun(cdr: &Value, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    let args = cdr
        .to_vec()
        .ok_or_else(|| LispError::Syntax("Invalid defun syntax".into()))?;
    if args.len() < 2 {
        return Err(LispError::WrongArgCount {
            expected: "at least 2 (name args body...)",
            actual: args.len(),
        });
    }
    let name_sym = match &args[0] {
        Value::Sym(s) => s.clone(),
        other => {
            return Err(LispError::TypeError {
                expected: "function name symbol",
                actual: other.to_string(),
            })
        }
    };

    let (params, locals) = parse_param_list(&args[1])?;
    let body = args[2..].to_vec();

    let user_fn = Arc::new(UserFunction {
        name: Some(name_sym.clone()),
        params,
        locals,
        body,
    });

    // As `setq`: the caller's local of that name, else the global one.
    Env::setq(env, name_sym, Value::USubr(user_fn));
    Ok(Value::Sym(name_sym))
}

/// `(defun-q name (args / locals) body...)`: the function is kept as the list
/// `((args / locals) body...)`, which `defun-q-list-ref` reads, `append`
/// joins (`s::startup`) and a call runs like a lambda.
#[inline(never)]
fn eval_defun_q(cdr: &Value, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    let Value::Cons(c) = cdr else {
        return Err(LispError::WrongArgCount { expected: "at least 2 (name args body...)", actual: 0 });
    };
    let name = match &c.car {
        Value::Sym(s) => *s,
        other => {
            return Err(LispError::TypeError { expected: "function name symbol", actual: other.to_string() })
        }
    };
    let Value::Cons(rest) = &c.cdr else {
        return Err(LispError::WrongArgCount { expected: "at least 2 (name args body...)", actual: 1 });
    };
    if !is_proper_list(&rest.cdr) {
        return Err(LispError::Syntax("Invalid defun-q body".into()));
    }
    parse_param_list(&rest.car)?;
    Env::setq(env, name, c.cdr.clone());
    Ok(Value::Sym(name))
}

/// Whether `func` is a function kept as a list, `((args / locals) body...)`.
pub fn is_list_function(func: &Value) -> bool {
    let Value::Cons(c) = func else { return false };
    match &c.car {
        Value::Nil => true,
        params @ Value::Cons(_) => params
            .to_vec()
            .is_some_and(|items| items.iter().all(|v| matches!(v, Value::Sym(_)))),
        _ => false,
    }
}

/// Whether `val` is a callable function object (built-in, user function, lambda form,
/// or `defun-q` list function).
pub fn is_callable_value(val: &Value) -> bool {
    match val {
        Value::Subr(_) | Value::USubr(_) => true,
        Value::Cons(c) => matches!(c.car, Value::Sym(SYM_LAMBDA)) || is_list_function(val),
        _ => false,
    }
}

#[inline(never)]
fn eval_lambda(cdr: &Value) -> Result<Value, LispError> {
    let args = cdr
        .to_vec()
        .ok_or_else(|| LispError::Syntax("Invalid lambda syntax".into()))?;
    if args.is_empty() {
        return Err(LispError::WrongArgCount {
            expected: "at least 1 (args body...)",
            actual: 0,
        });
    }
    let (params, locals) = parse_param_list(&args[0])?;
    let body = args[1..].to_vec();

    let user_fn = Arc::new(UserFunction {
        name: None,
        params,
        locals,
        body,
    });

    Ok(Value::USubr(user_fn))
}

#[inline(never)]
fn eval_cond(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    if !is_proper_list(cdr) {
        return Err(LispError::Syntax("Invalid cond syntax".into()));
    }
    let mut curr = cdr;
    while let Value::Cons(c) = curr {
        if c.car.is_nil() {
            curr = &c.cdr;
            continue;
        }
        let Value::Cons(cl) = &c.car else {
            return Err(LispError::Syntax("cond clause must be a list".into()));
        };
        if !is_proper_list(&cl.cdr) {
            return Err(LispError::Syntax("cond clause must be a list".into()));
        }
        let test_val = eval_with_depth(&cl.car, env, call_depth)?;
        if test_val.is_truthy() {
            if cl.cdr.is_nil() {
                return Ok(test_val);
            }
            return eval_body_list(&cl.cdr, env, call_depth);
        }
        curr = &c.cdr;
    }
    Ok(Value::Nil)
}

#[inline(never)]
fn eval_while(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let Value::Cons(c) = cdr else {
        record_error_primitive("WHILE");
        if cdr.is_nil() {
            return Err(LispError::WrongArgCount {
                expected: "at least 1 (test body...)",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid while syntax".into()));
    };
    if !is_proper_list(&c.cdr) {
        record_error_primitive("WHILE");
        return Err(LispError::Syntax("Invalid while syntax".into()));
    }
    let test_expr = &c.car;
    let body_head = &c.cdr;
    let mut last_val = Value::Nil;

    while eval_with_depth(test_expr, env, call_depth)?.is_truthy() {
        let mut b = body_head;
        while let Value::Cons(bc) = b {
            last_val = eval_with_depth(&bc.car, env, call_depth)?;
            b = &bc.cdr;
        }
    }
    Ok(last_val)
}

#[inline(never)]
fn eval_repeat(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let Value::Cons(c) = cdr else {
        record_error_primitive("REPEAT");
        if cdr.is_nil() {
            return Err(LispError::WrongArgCount {
                expected: "at least 1 (count body...)",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid repeat syntax".into()));
    };
    if !is_proper_list(&c.cdr) {
        record_error_primitive("REPEAT");
        return Err(LispError::Syntax("Invalid repeat syntax".into()));
    }
    let count = match eval_with_depth(&c.car, env, call_depth)? {
        // Verified in real CAD: despite docs saying "positive integer", a count
        // below one (0 or negative) does NOT error—it runs the body no times and
        // returns nil. Do not change negative counts to an error.
        Value::Int(n) => n.max(0) as usize,
        other => {
            record_error_primitive("REPEAT");
            return Err(LispError::TypeError {
                expected: "integer count",
                actual: other.to_string(),
            });
        }
    };
    let body_head = &c.cdr;
    let mut last_val = Value::Nil;

    for _ in 0..count {
        let mut b = body_head;
        while let Value::Cons(bc) = b {
            last_val = eval_with_depth(&bc.car, env, call_depth)?;
            b = &bc.cdr;
        }
    }
    Ok(last_val)
}

#[inline(never)]
fn eval_let(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let args = cdr
        .to_vec()
        .ok_or_else(|| {
            record_error_primitive("LET");
            LispError::Syntax("Invalid let syntax".into())
        })?;
    if args.is_empty() {
        record_error_primitive("LET");
        return Err(LispError::WrongArgCount {
            expected: "at least 1 ((bindings...) body...)",
            actual: 0,
        });
    }

    let binding_list = args[0]
        .to_vec()
        .ok_or_else(|| LispError::Syntax("let bindings must be a list of (var val) pairs".into()))?;

    let mut evaluated_bindings = Vec::with_capacity(binding_list.len());
    for item in binding_list {
        match item {
            Value::Cons(_) => {
                let pair = item.to_vec().ok_or_else(|| LispError::Syntax("Malformed let binding pair".into()))?;
                if pair.is_empty() || pair.len() > 2 {
                    return Err(LispError::Syntax("let binding must be (var) or (var val)".into()));
                }
                let sym = match &pair[0] {
                    Value::Sym(s) => s.clone(),
                    Value::T => t_symbol(),
                    other => return Err(LispError::TypeError { expected: "symbol", actual: other.to_string() }),
                };
                let val = if pair.len() == 2 {
                    eval_with_depth(&pair[1], env, call_depth)?
                } else {
                    Value::Nil
                };
                evaluated_bindings.push((sym, val));
            }
            Value::Sym(sym) => {
                evaluated_bindings.push((sym, Value::Nil));
            }
            other => return Err(LispError::TypeError { expected: "binding pair or symbol", actual: other.to_string() }),
        }
    }

    let let_env = Env::with_parent_capacity(env.clone(), evaluated_bindings.len());
    {
        let mut guard = let_env.borrow_mut();
        for (sym, val) in evaluated_bindings {
            guard.set_local(sym, val);
        }
    }

    let mut let_env_rc = let_env;
    let body = &args[1..];
    let mut last_val = Value::Nil;
    for expr in body {
        last_val = eval_with_depth(expr, &mut let_env_rc, call_depth)?;
    }
    Ok(last_val)
}

fn try_eval_dynamic_vla(
    sym_name: &str,
    cdr: &Value,
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Option<Value>, LispError> {
    let upper = sym_name.to_ascii_uppercase();
    if upper.starts_with("VLA-GET-") && upper.len() > "VLA-GET-".len() {
        let prop = &upper["VLA-GET-".len()..];
        let raw_args = cdr.to_vec().ok_or_else(|| LispError::Syntax("Malformed arguments for vla-get".into()))?;
        if raw_args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (vla-object)",
                actual: raw_args.len(),
            });
        }
        let obj = eval_with_depth(&raw_args[0], env, call_depth)?;
        let func = env.borrow().get(&SYM_VLAX_GET_PROP).ok_or_else(|| {
            LispError::UnboundSymbol("VLAX-GET-PROPERTY".to_string())
        })?;
        let res = apply_with_depth(&func, &[obj, Value::Str(prop.to_string())], env, call_depth)?;
        return Ok(Some(res));
    } else if upper.starts_with("VLA-PUT-") && upper.len() > "VLA-PUT-".len() {
        let prop = &upper["VLA-PUT-".len()..];
        let raw_args = cdr.to_vec().ok_or_else(|| LispError::Syntax("Malformed arguments for vla-put".into()))?;
        if raw_args.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (vla-object new-value)",
                actual: raw_args.len(),
            });
        }
        let obj = eval_with_depth(&raw_args[0], env, call_depth)?;
        let val = eval_with_depth(&raw_args[1], env, call_depth)?;
        let func = env.borrow().get(&SYM_VLAX_PUT_PROP).ok_or_else(|| {
            LispError::UnboundSymbol("VLAX-PUT-PROPERTY".to_string())
        })?;
        let res = apply_with_depth(&func, &[obj, Value::Str(prop.to_string()), val], env, call_depth)?;
        return Ok(Some(res));
    } else if upper.starts_with("VLA-") && upper.len() > "VLA-".len() {
        let method = &upper["VLA-".len()..];
        let raw_args = cdr.to_vec().ok_or_else(|| LispError::Syntax("Malformed arguments for vla method".into()))?;
        if raw_args.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "at least 1 (vla-object [args...])",
                actual: 0,
            });
        }
        let mut evaluated = Vec::with_capacity(raw_args.len());
        for a in raw_args {
            evaluated.push(eval_with_depth(&a, env, call_depth)?);
        }
        let func = env.borrow().get(&SYM_VLAX_INVOKE);
        if let Some(f) = func {
            let mut invoke_args = Vec::with_capacity(evaluated.len() + 1);
            invoke_args.push(evaluated[0].clone());
            invoke_args.push(Value::Str(method.to_string()));
            invoke_args.extend_from_slice(&evaluated[1..]);
            let res = apply_with_depth(&f, &invoke_args, env, call_depth)?;
            return Ok(Some(res));
        }
    }
    Ok(None)
}

fn try_apply_dynamic_vla(
    sym_name: &str,
    evaluated: &[Value],
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Option<Value>, LispError> {
    let upper = sym_name.to_ascii_uppercase();
    if let Some(prop) = upper.strip_prefix("VLA-GET-").filter(|p| !p.is_empty()) {
        if evaluated.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (vla-object)",
                actual: evaluated.len(),
            });
        }
        let sym = crate::ast::SYM_VLAX_GET_PROP;
        let maybe_func = env.borrow().get(&sym);
        if let Some(func) = maybe_func {
            return Ok(Some(apply_with_depth(
                &func,
                &[evaluated[0].clone(), Value::Str(prop.to_string())],
                env,
                call_depth,
            )?));
        }
    } else if let Some(prop) = upper.strip_prefix("VLA-PUT-").filter(|p| !p.is_empty()) {
        if evaluated.len() != 2 {
            return Err(LispError::WrongArgCount {
                expected: "2 (vla-object new-value)",
                actual: evaluated.len(),
            });
        }
        let sym = crate::ast::SYM_VLAX_PUT_PROP;
        let maybe_func = env.borrow().get(&sym);
        if let Some(func) = maybe_func {
            return Ok(Some(apply_with_depth(
                &func,
                &[
                    evaluated[0].clone(),
                    Value::Str(prop.to_string()),
                    evaluated[1].clone(),
                ],
                env,
                call_depth,
            )?));
        }
    } else if let Some(method) = upper.strip_prefix("VLA-").filter(|m| !m.is_empty()) {
        if evaluated.is_empty() {
            return Err(LispError::WrongArgCount {
                expected: "at least 1 (vla-object [args...])",
                actual: 0,
            });
        }
        let sym = crate::ast::SYM_VLAX_INVOKE;
        let maybe_func = env.borrow().get(&sym);
        if let Some(func) = maybe_func {
            let mut invoke_args = Vec::with_capacity(evaluated.len() + 1);
            invoke_args.push(evaluated[0].clone());
            invoke_args.push(Value::Str(method.to_string()));
            invoke_args.extend_from_slice(&evaluated[1..]);
            return Ok(Some(apply_with_depth(&func, &invoke_args, env, call_depth)?));
        }
    }
    Ok(None)
}

#[inline(never)]
fn eval_foreach(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let Value::Cons(c1) = cdr else {
        record_error_primitive("FOREACH");
        if cdr.is_nil() {
            return Err(LispError::WrongArgCount {
                expected: "at least 2 (var list body...)",
                actual: 0,
            });
        }
        return Err(LispError::Syntax("Invalid foreach syntax".into()));
    };
    let Value::Cons(c2) = &c1.cdr else {
        record_error_primitive("FOREACH");
        if c1.cdr.is_nil() {
            return Err(LispError::WrongArgCount {
                expected: "at least 2 (var list body...)",
                actual: 1,
            });
        }
        return Err(LispError::Syntax("Invalid foreach syntax".into()));
    };
    let body_head = &c2.cdr;
    if !is_proper_list(body_head) {
        record_error_primitive("FOREACH");
        return Err(LispError::Syntax("Invalid foreach syntax".into()));
    }
    let var_sym = match c1.car {
        Value::Sym(s) => s,
        Value::T => t_symbol(),
        ref other => {
            record_error_primitive("FOREACH");
            return Err(LispError::TypeError {
                expected: "iteration variable symbol",
                actual: other.to_string(),
            });
        }
    };
    let list_val = eval_with_depth(&c2.car, env, call_depth)?;
    if list_val.is_nil() {
        return Ok(Value::Nil);
    }
    if !matches!(list_val, Value::Cons(_)) {
        record_error_primitive("FOREACH");
        return Err(LispError::Eval(format!("bad argument type: consp {list_val}")));
    }

    // The loop variable is local to the loop: the caller's variable of that name is back after it.
    let mut loop_env = Env::with_parent_capacity(env.clone(), 1);
    let mut last_val = Value::Nil;
    let mut curr = &list_val;

    while let Value::Cons(item_cell) = curr {
        loop_env.borrow_mut().set_local(var_sym, item_cell.car.clone());
        let mut b = body_head;
        while let Value::Cons(bc) = b {
            last_val = eval_with_depth(&bc.car, &mut loop_env, call_depth)?;
            b = &bc.cdr;
        }
        curr = &item_cell.cdr;
    }
    if !curr.is_nil() {
        record_error_primitive("FOREACH");
        return Err(LispError::Eval(format!("bad argument type: consp {curr}")));
    }
    Ok(last_val)
}

#[inline(never)]
fn eval_vlax_for(cdr: &Value, env: &mut Rc<RefCell<Env>>, call_depth: usize) -> Result<Value, LispError> {
    let args = cdr.to_vec().ok_or_else(|| {
        record_error_primitive("VLAX-FOR");
        LispError::Syntax("Invalid vlax-for syntax".into())
    })?;
    if args.len() < 2 {
        record_error_primitive("VLAX-FOR");
        return Err(LispError::WrongArgCount {
            expected: "at least 2 (sym collection body...)",
            actual: args.len(),
        });
    }
    let var_sym = match &args[0] {
        Value::Sym(s) => s.clone(),
        other => {
            record_error_primitive("VLAX-FOR");
            return Err(LispError::TypeError {
                expected: "iteration variable symbol",
                actual: other.to_string(),
            });
        }
    };
    let collection_val = eval_with_depth(&args[1], env, call_depth)?;
    let items: Vec<Value> = match &collection_val {
        Value::VlaObject(_) => {
            let helper = env.borrow().get(&SYM_VLAX_COLL_ITEMS).ok_or_else(|| {
                LispError::Cad("ActiveX collection iteration is not initialized".into())
            })?;
            let list_val = apply_with_depth(&helper, &[collection_val], env, call_depth)?;
            list_val.to_vec().unwrap_or_default()
        }
        Value::Cons(_) => collection_val.to_vec().unwrap_or_default(),
        Value::Nil => Vec::new(),
        other => {
            record_error_primitive("VLAX-FOR");
            return Err(LispError::TypeError {
                expected: "VLA collection object",
                actual: other.to_string(),
            });
        }
    };
    let mut loop_env = Env::with_parent_capacity(env.clone(), 1);
    let body = &args[2..];
    let mut last_val = Value::Nil;
    for item in items {
        loop_env.borrow_mut().set_local(var_sym.clone(), item);
        for expr in body {
            last_val = eval_with_depth(expr, &mut loop_env, call_depth)?;
        }
    }
    Ok(last_val)
}

/// Recursively expands a quasiquoted expression.
fn eval_quasiquote(
    expr: &Value,
    env: &mut Rc<RefCell<Env>>,
    quote_level: usize,
    call_depth: usize,
    qq_depth: usize,
) -> Result<Value, LispError> {
    if call_depth > MAX_CALL_DEPTH || qq_depth > MAX_QUASIQUOTE_DEPTH {
        return Err(LispError::StackOverflow);
    }
    match expr {
        Value::Cons(c) => {
            let car = &c.car;
            let cdr = &c.cdr;

            if let Value::Sym(s) = *car {
                match s {
                    SYM_QUASIQUOTE => {
                        let args = cdr
                            .to_vec()
                            .ok_or_else(|| LispError::Syntax("Invalid quasiquote".into()))?;
                        if args.is_empty() {
                            return Err(LispError::WrongArgCount {
                                expected: "1",
                                actual: 0,
                            });
                        }
                        let expanded =
                            eval_quasiquote(&args[0], env, quote_level + 1, call_depth, qq_depth + 1)?;
                        return Ok(Value::from_slice(&[
                            Value::Sym(SYM_QUASIQUOTE),
                            expanded,
                        ]));
                    }
                    SYM_UNQUOTE if quote_level == 0 => {
                        let args = cdr
                            .to_vec()
                            .ok_or_else(|| LispError::Syntax("Invalid unquote".into()))?;
                        if args.is_empty() {
                            return Err(LispError::WrongArgCount {
                                expected: "1",
                                actual: 0,
                            });
                        }
                        return eval_with_depth(&args[0], env, call_depth);
                    }
                    SYM_UNQUOTE => {
                        let args = cdr
                            .to_vec()
                            .ok_or_else(|| LispError::Syntax("Invalid unquote".into()))?;
                        if args.is_empty() {
                            return Err(LispError::WrongArgCount {
                                expected: "1",
                                actual: 0,
                            });
                        }
                        let expanded =
                            eval_quasiquote(&args[0], env, quote_level - 1, call_depth, qq_depth + 1)?;
                        return Ok(Value::from_slice(&[
                            Value::Sym(SYM_UNQUOTE),
                            expanded,
                        ]));
                    }
                    SYM_UNQUOTE_SPLICING if quote_level == 0 => {
                        return Err(LispError::Syntax(
                            ",@ (unquote-splicing) not valid outside of a list".into(),
                        ));
                    }
                    SYM_UNQUOTE_SPLICING => {
                        let args = cdr.to_vec().ok_or_else(|| {
                            LispError::Syntax("Invalid unquote-splicing".into())
                        })?;
                        if args.is_empty() {
                            return Err(LispError::WrongArgCount {
                                expected: "1",
                                actual: 0,
                            });
                        }
                        let expanded =
                            eval_quasiquote(&args[0], env, quote_level - 1, call_depth, qq_depth + 1)?;
                        return Ok(Value::from_slice(&[
                            Value::Sym(SYM_UNQUOTE_SPLICING),
                            expanded,
                        ]));
                    }
                    _ => {}
                }
            }

            // Iterative traversal over the spine (`cdr`) so long quasiquoted lists do not
            // overflow the Rust stack, while nesting depth (`car`) is bounded by `qq_depth`.
            let mut items = Vec::new();
            let mut curr = expr;
            let mut first = true;
            let tail = loop {
                let Value::Cons(cell) = curr else {
                    break eval_quasiquote(curr, env, quote_level, call_depth, qq_depth + 1)?;
                };
                if !first
                    && matches!(
                        cell.car,
                        Value::Sym(SYM_QUASIQUOTE | SYM_UNQUOTE | SYM_UNQUOTE_SPLICING)
                    )
                {
                    break eval_quasiquote(curr, env, quote_level, call_depth, qq_depth + 1)?;
                }
                first = false;

                if quote_level == 0 {
                    if let Value::Cons(car_c) = &cell.car {
                        if matches!(car_c.car, Value::Sym(SYM_UNQUOTE_SPLICING)) {
                            let args = car_c.cdr.to_vec().ok_or_else(|| {
                                LispError::Syntax("Invalid unquote-splicing".into())
                            })?;
                            if args.is_empty() {
                                return Err(LispError::WrongArgCount {
                                    expected: "1",
                                    actual: 0,
                                });
                            }
                            let spliced_val = eval_with_depth(&args[0], env, call_depth)?;
                            match spliced_val {
                                Value::Nil => {}
                                Value::Cons(_) => {
                                    let spliced_items = spliced_val.to_vec().ok_or_else(|| {
                                        LispError::TypeError {
                                            expected: "proper list for unquote-splicing",
                                            actual: spliced_val.to_string(),
                                        }
                                    })?;
                                    items.extend(spliced_items);
                                }
                                other => {
                                    return Err(LispError::TypeError {
                                        expected: "list for unquote-splicing",
                                        actual: other.to_string(),
                                    })
                                }
                            }
                            curr = &cell.cdr;
                            continue;
                        }
                    }
                }

                let expanded_car =
                    eval_quasiquote(&cell.car, env, quote_level, call_depth, qq_depth + 1)?;
                items.push(expanded_car);
                curr = &cell.cdr;
            };

            let mut result = tail;
            for item in items.into_iter().rev() {
                result = Value::cons(item, result);
            }
            Ok(result)
        }
        _ => Ok(expr.clone()),
    }
}

/// Special forms the reference also accepts as functions (`apply`, `mapcar`, `vl-some`, ...).
/// `SETQ`, `COND`, `FOREACH` and `DEFUN` are left out: there they fail the same way.
const APPLICABLE_SPECIAL_FORMS: [Symbol; 11] = [
    SYM_AND, SYM_OR, SYM_EVAL, SYM_SET, SYM_BOUNDP, SYM_IF, SYM_WHILE, SYM_REPEAT, SYM_PROGN,
    SYM_TRACE, SYM_UNTRACE,
];

/// Applies a function to evaluated arguments.
pub fn apply(func: &Value, args: &[Value], env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    let next_depth = CURRENT_CALL_DEPTH.with(|c| c.get()) + 1;
    let _guard = CellDepthGuard::push(&CURRENT_CALL_DEPTH, next_depth, MAX_CALL_DEPTH)?;
    apply_with_depth(func, args, env, next_depth)
}

/// Applies a function to evaluated arguments, tracking user function call depth.
pub fn apply_with_depth(
    func: &Value,
    args: &[Value],
    env: &mut Rc<RefCell<Env>>,
    call_depth: usize,
) -> Result<Value, LispError> {
    let effective_depth = call_depth.max(CURRENT_CALL_DEPTH.with(|c| c.get()));
    if effective_depth > MAX_CALL_DEPTH {
        return Err(LispError::StackOverflow);
    }
    let _depth_guard = CellDepthGuard::push(&CURRENT_CALL_DEPTH, effective_depth, MAX_CALL_DEPTH)?;
    let call_depth = effective_depth;

    match func {
        Value::Subr(subr) => {
            let name = subr.name;
            let traced = has_traced_functions() && is_function_traced(name);
            if traced {
                trace_enter_subr(name, args);
            }

            let res = (subr.func)(args, env);

            if traced {
                trace_exit_subr(name, &res);
            }
            if let Err(ref e) = res {
                if !matches!(e, LispError::UserExit | LispError::ExitWithValue) {
                    record_error_primitive(name);
                }
            }
            res
        }

        Value::USubr(user_fn) => {
            // The reference refuses a call with a different number of arguments than the
            // function takes.
            if args.len() != user_fn.params.len() {
                let which = if args.len() < user_fn.params.len() { "few" } else { "many" };
                return Err(LispError::Eval(format!("too {which} arguments")));
            }

            let traced = has_traced_functions() && is_function_traced(user_fn.display_name());
            if traced {
                trace_enter_usubr(user_fn, args, call_depth);
            }

            let pushed = if call_depth < MAX_ACTIVE_BT_DEPTH {
                push_active_call(user_fn.clone(), args);
                true
            } else {
                false
            };
            let _frame_guard = ActiveFrameGuard(pushed);

            let has_bindings = !user_fn.params.is_empty() || !user_fn.locals.is_empty();
            let mut call_env_ref = if has_bindings {
                let total = user_fn.params.len() + user_fn.locals.len();
                let call_env = Env::with_parent_capacity(env.clone(), total);
                {
                    let mut guard = call_env.borrow_mut();
                    for (i, &param) in user_fn.params.iter().enumerate() {
                        let val = args.get(i).cloned().unwrap_or(Value::Nil);
                        guard.bindings.bind_fresh(param, val);
                    }
                    // A local that repeats an argument's name keeps the argument's value.
                    for &local in &user_fn.locals {
                        if !user_fn.params.contains(&local) {
                            guard.bindings.bind_fresh(local, Value::Nil);
                        }
                    }
                }
                call_env
            } else {
                env.clone()
            };

            let mut last_val = Value::Nil;
            for expr in &user_fn.body {
                match eval_with_depth(expr, &mut call_env_ref, call_depth + 1) {
                    Ok(v) => last_val = v,
                    Err(e) => {
                        if traced {
                            let err_res: Result<Value, LispError> = Err(e.clone());
                            trace_exit_usubr(user_fn, &err_res, call_depth);
                        }
                        if !matches!(e, LispError::UserExit | LispError::ExitWithValue)
                            && call_depth < MAX_ACTIVE_BT_DEPTH
                        {
                            record_error_frame(user_fn, args);
                        }
                        // An `*error*` that is local to this function is gone once it returns.
                        if has_bindings && !matches!(e, LispError::ExitWithValue) {
                            crate::handle_error(
                                &e,
                                &mut call_env_ref,
                                |env| env.bindings.get(&SYM_ERROR).cloned(),
                                call_depth + 1,
                            );
                        }
                        return Err(e);
                    }
                }
            }

            if traced {
                let ok_res = Ok(last_val.clone());
                trace_exit_usubr(user_fn, &ok_res, call_depth);
            }

            Ok(last_val)
        }

        Value::Cons(c) => {
            if matches!(c.car, Value::Sym(SYM_LAMBDA)) {
                let lambda_fn = eval_lambda(&c.cdr)?;
                let next_depth = call_depth + 1;
                let _guard = CellDepthGuard::push(&CURRENT_CALL_DEPTH, next_depth, MAX_CALL_DEPTH)?;
                return apply_with_depth(&lambda_fn, args, env, next_depth);
            }
            if is_list_function(func) {
                let list_fn = eval_lambda(func)?;
                let next_depth = call_depth + 1;
                let _guard = CellDepthGuard::push(&CURRENT_CALL_DEPTH, next_depth, MAX_CALL_DEPTH)?;
                return apply_with_depth(&list_fn, args, env, next_depth);
            }
            Err(LispError::Eval(format!(
                "bad function: {}",
                func
            )))
        }

        Value::Sym(sym) => {
            let maybe_resolved = env.borrow().get(sym);
            if let Some(resolved) = maybe_resolved {
                let next_depth = call_depth + 1;
                let _guard = CellDepthGuard::push(&CURRENT_CALL_DEPTH, next_depth, MAX_CALL_DEPTH)?;
                return apply_with_depth(&resolved, args, env, next_depth);
            }
            if let Some(vla_res) = try_apply_dynamic_vla(sym.as_str(), args, env, call_depth)? {
                return Ok(vla_res);
            }
            // `(mapcar 'set ...)`, `(apply 'and ...)`, `(vl-some 'eval ...)`: a special form
            // handed over as a function runs as a call with every argument quoted.
            if APPLICABLE_SPECIAL_FORMS.contains(sym) {
                let quoted_args = args.iter().rev().fold(Value::Nil, |tail, arg| {
                    let quoted =
                        Value::cons(Value::Sym(SYM_QUOTE), Value::cons(arg.clone(), Value::Nil));
                    Value::cons(quoted, tail)
                });
                let next_depth = call_depth + 1;
                let _guard = CellDepthGuard::push(&CURRENT_CALL_DEPTH, next_depth, MAX_CALL_DEPTH)?;
                return eval_with_depth(&Value::cons(Value::Sym(*sym), quoted_args), env, next_depth);
            }
            Err(LispError::UnboundSymbol(sym.to_string()))
        }

        other => Err(LispError::Eval(format!(
            "bad function: {}",
            other
        ))),
    }
}

fn parse_param_list(val: &Value) -> Result<(Vec<Symbol>, Vec<Symbol>), LispError> {
    let items = val
        .to_vec()
        .ok_or_else(|| LispError::Syntax("Parameter list must be a list".into()))?;
    let mut params = Vec::new();
    let mut locals = Vec::new();
    let mut in_locals = false;

    for item in items {
        match item {
            Value::Sym(s) => {
                if s == SYM_SLASH {
                    in_locals = true;
                } else if in_locals {
                    locals.push(s);
                } else {
                    params.push(s);
                }
            }
            Value::T if in_locals => locals.push(t_symbol()),
            Value::T => params.push(t_symbol()),
            other => {
                return Err(LispError::TypeError {
                    expected: "symbol in parameter list",
                    actual: other.to_string(),
                })
            }
        }
    }

    Ok((params, locals))
}
