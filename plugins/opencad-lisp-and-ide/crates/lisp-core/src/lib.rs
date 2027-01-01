pub mod ast;
pub mod builtins;
pub mod env;
pub mod error;
pub mod eval;
pub mod lexer;
pub mod parser;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub use ast::{variant_number_text, Cons, ExprSpan, SafeArray, Symbol, UserFunction, Value, Variant};
pub use env::Env;
pub use error::{
    finalize_error_diagnostic, get_last_error_diagnostic, set_debug_breakpoints,
    set_debug_pause_callback, set_debug_step_mode, DebugEventKind, DebugPauseCallback, DebugPauseInfo,
    DebugResumeAction, DebugStepMode, ErrorDiagnostic, ErrorFrame, LispError,
};
pub use eval::{apply, apply_with_depth, eval, eval_with_depth, MAX_CALL_DEPTH};
pub use lexer::{tokenize, tokenize_spanned, Span, SpannedToken, Token};
pub use parser::{parse, parse_one};

/// Creates a standard OpenCAD LISP environment loaded with all core and extended LISP built-ins.
pub fn create_default_env() -> Rc<RefCell<Env>> {
    let env = Env::new();
    builtins::register_all(&mut env.borrow_mut());
    env
}

pub type OutputSink = Box<dyn Fn(&str) + Send + Sync>;
static OUTPUT_SINK: std::sync::Mutex<Option<OutputSink>> = std::sync::Mutex::new(None);

thread_local! {
    static IN_ERROR_HANDLER: Cell<bool> = const { Cell::new(false) };
    /// The error on its way up has been given to an `*error*`.
    static ERROR_HANDLED: Cell<bool> = const { Cell::new(false) };
    /// How many `vl-catch-all-apply` are running; an error inside one is not `*error*`'s.
    static CATCH_DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// The error text of a prompt the user left with Esc.
pub const FUNCTION_CANCELLED: &str = "Function cancelled";

/// Run `f` with its errors kept from `*error*`.
pub(crate) fn catching<T>(f: impl FnOnce() -> T) -> T {
    CATCH_DEPTH.with(|c| c.set(c.get() + 1));
    let res = f();
    CATCH_DEPTH.with(|c| c.set(c.get() - 1));
    res
}

/// Give `e` to the `*error*` that `bound` finds, unless one had it already.
pub(crate) fn handle_error(
    e: &LispError,
    env: &mut Rc<RefCell<Env>>,
    bound: impl FnOnce(&Env) -> Option<Value>,
    call_depth: usize,
) {
    if IN_ERROR_HANDLER.with(Cell::get)
        || ERROR_HANDLED.with(Cell::get)
        || CATCH_DEPTH.with(Cell::get) > 0
    {
        return;
    }
    let Some(handler) = bound(&env.borrow()) else {
        return;
    };
    if handler.is_nil() {
        ERROR_HANDLED.with(|c| c.set(true));
        return;
    }
    let msg = match e {
        other => other.reference_message(),
    };
    // What the handler does must not show in the report of this error.
    let unwinding = error::take_unwind_state();
    IN_ERROR_HANDLER.with(|c| c.set(true));
    let depth = if matches!(e, LispError::StackOverflow) {
        0
    } else {
        call_depth
    };
    let _ = apply_with_depth(&handler, &[Value::Str(msg)], env, depth);
    IN_ERROR_HANDLER.with(|c| c.set(false));
    error::restore_unwind_state(unwinding);
    ERROR_HANDLED.with(|c| c.set(true));
}

/// Evaluate the expressions of one source text, with `*error*` called for an error.
fn eval_all(exprs: Vec<Value>, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    struct FlushWritersOnDrop;
    impl Drop for FlushWritersOnDrop {
        fn drop(&mut self) {
            builtins::io::flush_open_writers();
        }
    }
    let _flush_guard = FlushWritersOnDrop;

    take_unfinished_line();
    let mut last_val = Value::Nil;
    for expr in exprs {
        error::clear_unwind_state();
        ERROR_HANDLED.with(|c| c.set(false));
        match eval(&expr, env) {
            Ok(val) => last_val = val,
            Err(LispError::ExitWithValue) => {
                let val = error::take_exit_value();
                error::clear_unwind_state();
                return Ok(val);
            }
            Err(e) => {
                handle_error(&e, env, |env| env.get(&ast::SYM_ERROR), 0);
                if matches!(e, LispError::UserExit) {
                    error::clear_unwind_state();
                } else {
                    error::finalize_error_diagnostic(&e);
                }
                return Err(e);
            }
        }
    }
    Ok(last_val)
}

/// Set a global hook for OpenCAD LISP standard output functions (`princ`, `prin1`, `print`, `prompt`, `write-line`).
/// When None (the default), output is written to `std::io::stdout()`.
pub fn set_output_sink(sink: Option<OutputSink>) {
    *OUTPUT_SINK.lock().unwrap() = sink;
}

thread_local! {
    /// What was printed on this thread since the last line end.
    static UNFINISHED_LINE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// The line printed so far without a line end, given once: an input asked for
/// without a prompt of its own stands behind it, as after `(princ "\nHeight: ")`.
pub fn take_unfinished_line() -> String {
    UNFINISHED_LINE.with(|line| line.take().trim().to_string())
}

/// Write output to the current sink or stdout.
pub fn write_output(s: &str) {
    UNFINISHED_LINE.with(|line| {
        let mut line = line.borrow_mut();
        match s.rfind('\n') {
            Some(end) => *line = s[end + 1..].to_string(),
            None => line.push_str(s),
        }
    });
    if let Ok(guard) = OUTPUT_SINK.lock() {
        if let Some(sink) = guard.as_ref() {
            sink(s);
            return;
        }
    }
    use std::io::Write;
    print!("{}", s);
    let _ = std::io::stdout().flush();
}

/// Parses and evaluates an OpenCAD LISP source string in the given environment.
/// Automatically executes the user-defined `*error*` handler if an evaluation error occurs.
pub fn eval_str(source: &str, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    error::clear_unwind_state();
    let exprs = match parse(source) {
        Ok(v) => v,
        Err(e) => {
            error::finalize_error_diagnostic(&e);
            return Err(e);
        }
    };
    eval_all(exprs, env)
}

/// [`eval_str`] for the text of a loaded file: errors name the file and the line.
pub fn eval_file(source: &str, file: &str, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    error::clear_unwind_state();
    let loaded = match ast::with_source_file(file, || parse(source)) {
        Ok(exprs) => eval_all(exprs, env),
        Err(e) => {
            error::record_unreadable_file(file);
            error::finalize_error_diagnostic(&e);
            Err(e)
        }
    };
    if matches!(&loaded, Err(e) if !matches!(e, LispError::UserExit)) {
        // A `load` inside another file: the outer report keeps the inner place.
        error::resume_unwind();
    }
    loaded
}

/// Parses and evaluates an OpenCAD LISP source string without attaching source spans to top-level expressions.
/// Useful for synthetic command wrappers like `(c:mycmd)` so they do not trigger `(1, 1)` breakpoints,
/// while preserving all spans inside the user functions they invoke.
pub fn eval_str_unspanned(source: &str, env: &mut Rc<RefCell<Env>>) -> Result<Value, LispError> {
    error::clear_unwind_state();
    let tokens = match tokenize(source) {
        Ok(t) => t,
        Err(e) => {
            error::finalize_error_diagnostic(&e);
            return Err(e);
        }
    };
    let spanned: Vec<SpannedToken> = tokens
        .into_iter()
        .map(|token| SpannedToken {
            token,
            span: Span { line: 0, col: 0 },
        })
        .collect();
    let mut parser = parser::Parser::from_spanned(spanned);
    let exprs = match parser.parse_all() {
        Ok(v) => v,
        Err(e) => {
            error::finalize_error_diagnostic(&e);
            return Err(e);
        }
    };
    eval_all(exprs, env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_arithmetic() {
        let mut env = create_default_env();
        let res = eval_str("(+ 1 2 (* 3 4))", &mut env).unwrap();
        assert_eq!(res, Value::Int(15));

        let res2 = eval_str("(/ 10 2 2)", &mut env).unwrap();
        assert_eq!(res2, Value::Int(2));
    }

    #[test]
    fn integers_are_32_bit() {
        let mut env = create_default_env();
        let mut eval = |code: &str| match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        // Values checked against the reference.
        for (code, want) in [
            ("(+ 2147483647 1)", "-2147483648"),
            ("(* 65536 65536)", "0"),
            ("(* 100000 100000)", "1410065408"),
            ("(1+ 2147483647)", "-2147483648"),
            ("(- -2147483647 2)", "2147483647"),
            ("(/ (- -2147483647 1) -1)", "-2147483648"),
            ("(expt 2 31)", "-2147483648"),
            ("(expt 10 10)", "1410065408"),
            ("(type 2147483647)", "INT"),
            ("(type 2147483648)", "REAL"),
            ("(type -2147483648)", "REAL"),
            ("(type (fix 3e9))", "REAL"),
            ("(fix 2147483647.9)", "2147483647"),
            ("(expt 2 -1)", "0"),
            ("(expt 1 -1)", "1"),
            ("(expt -1 -3)", "-1"),
            ("(expt 2.0 -1)", "0.5"),
            ("(lsh 1 31)", "-2147483648"),
            ("(lsh 1 32)", "1"),
            ("(lsh 1 33)", "2"),
            ("(lsh -1 -1)", "2147483647"),
            ("(lsh -8 -1)", "2147483644"),
            ("(lsh 1 -32)", "1"),
            ("(lsh 5)", "5"),
            ("(lsh)", "0"),
            ("(logand)", "0"),
            ("(max)", "0"),
            ("(min)", "0"),
            ("(*)", "0"),
            ("(-)", "0"),
            ("(/ 5)", "5"),
            ("(/ -7 2)", "-3"),
            ("(rem -7 2)", "-1"),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
        for code in ["(expt 0 0)", "(expt 0 -1)", "(expt 0.0 -1)", "(expt -8 (/ 1.0 3))", "(gcd 0 0)", "(gcd 12 -18)"] {
            assert!(eval(code).starts_with("ERR"), "{code}");
        }
    }

    #[test]
    fn rem_takes_any_number_of_arguments() {
        let mut env = create_default_env();
        let mut eval = |code: &str| match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        // The reference's documented examples, plus no argument and one argument.
        for (code, want) in [
            ("(rem 42 12)", "6"),
            ("(rem 12.0 16)", "12.0"),
            ("(rem 26 7 2)", "1"),
            ("(rem 26 7 2.0)", "1.0"),
            ("(rem)", "0"),
            ("(rem 5)", "5"),
            ("(rem 5.5)", "5.5"),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
        for code in ["(rem 26 7 0)", "(rem \"a\")", "(rem 26 7 \"a\")"] {
            assert!(eval(code).starts_with("ERR"), "{code}");
        }
    }

    #[test]
    fn divide_takes_zero_or_more_numbers() {
        let mut env = create_default_env();
        let mut eval = |code: &str| match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        // The reference's documented examples, plus no argument, as + - and * give it.
        for (code, want) in [
            ("(/ 100 2)", "50"),
            ("(/ 100 2.0)", "50.0"),
            ("(/ 100 20.0 2)", "2.5"),
            ("(/ 100 20 2)", "2"),
            ("(/ 4)", "4"),
            ("(/)", "0"),
            ("(apply '/ nil)", "0"),
            ("(+)", "0"),
            ("(-)", "0"),
            ("(*)", "0"),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
        for code in ["(/ 1 0)", "(/ \"a\")", "(/ 4 \"a\")"] {
            assert!(eval(code).starts_with("ERR"), "{code}");
        }
    }

    #[test]
    fn boundp_is_nil_for_a_symbol_set_to_nil() {
        let mut env = create_default_env();
        let mut eval = |code: &str| match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        eval("(setq a 2 b nil) (setq x 5) (setq x nil) (set 'y nil)");
        eval("(defun bp-local (/ loc) (boundp 'loc)) (defun bp-arg (p) (boundp 'p))");
        // A symbol counts as bound only while its value is not nil.
        for (code, want) in [
            ("(boundp 'a)", "T"),
            ("(boundp 'b)", "nil"),
            ("(boundp 'x)", "nil"),
            ("(boundp 'y)", "nil"),
            ("(bp-local)", "nil"),
            ("(bp-arg nil)", "nil"),
            ("(bp-arg 1)", "T"),
            ("(mapcar 'boundp '(a b))", "(T nil)"),
            ("(boundp 't)", "T"),
            ("(boundp 'pi)", "T"),
            ("(boundp 'car)", "T"),
            ("(boundp 'bp-no-such-symbol)", "nil"),
            ("(boundp nil)", "nil"),
            ("(boundp 1)", "nil"),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
    }

    #[test]
    fn reals_and_strings_print_like_the_reference() {
        let mut env = create_default_env();
        let mut eval = |code: &str| eval_str(code, &mut env).unwrap().to_string();
        // Values checked against the reference.
        for (code, want) in [
            ("(vl-prin1-to-string pi)", r#""3.14159""#),
            ("(vl-princ-to-string pi)", r#""3.14159""#),
            ("(vl-prin1-to-string 1e10)", r#""1.0e+10""#),
            ("(vl-prin1-to-string 123456.0)", r#""123456.0""#),
            ("(vl-prin1-to-string 1234567.0)", r#""1.23457e+06""#),
            ("(vl-prin1-to-string 0.0001)", r#""0.0001""#),
            ("(vl-prin1-to-string 0.00001)", r#""1.0e-05""#),
            ("(vl-prin1-to-string 2.5e-10)", r#""2.5e-10""#),
            ("(vl-prin1-to-string -0.0)", r#""0.0""#),
            ("(vl-prin1-to-string 1e100)", r#""1.0e+100""#),
            ("(vl-prin1-to-string 999999.5)", r#""1.0e+06""#),
            ("(vl-prin1-to-string 99999.95)", r#""99999.9""#),
            ("(vl-prin1-to-string 123.456789)", r#""123.457""#),
            ("(vl-prin1-to-string (list 1.0 2.5 pi))", r#""(1.0 2.5 3.14159)""#),
            ("(vl-prin1-to-string (exp 1000))", r#""inf.0""#),
            ("(vl-prin1-to-string 0.30000000000000004)", r#""0.3""#),
            ("(vl-prin1-to-string 12.0)", r#""12.0""#),
            ("(vl-prin1-to-string \"tab\\there\")", r#""\"tab\\there\"""#),
            ("(vl-prin1-to-string \"nl\\nx\")", r#""\"nl\\nx\"""#),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
        // Stored values keep every digit and read back as they were.
        let stored = eval_str("(list pi 1e10 \"a\\tb\\ec\")", &mut env).unwrap();
        let text = crate::ast::exact_repr(&stored);
        assert_eq!(text, "(3.141592653589793 10000000000.0 \"a\\tb\\ec\")");
        assert_eq!(crate::parse_one(&text).unwrap(), stored);
    }

    #[test]
    fn function_quotes_a_lambda_or_a_name() {
        let mut env = create_default_env();
        let mut eval = |code: &str| eval_str(code, &mut env).unwrap().to_string();
        assert_eq!(eval("(mapcar (function (lambda (x) (* x x))) '(1 2 3))"), "(1 4 9)");
        assert_eq!(eval("(apply (function +) '(1 2))"), "3");
        assert_eq!(eval("(vl-sort '(2 3 1) (function (lambda (a b) (< a b))))"), "(1 2 3)");
    }

    #[test]
    fn special_forms_can_be_handed_over_as_functions() {
        let mut env = create_default_env();
        let mut eval = |code: &str| eval_str(code, &mut env).unwrap().to_string();
        assert_eq!(eval("(mapcar 'set '(sfa sfb) '(1 2))"), "(1 2)");
        assert_eq!(eval("(list sfa sfb)"), "(1 2)");
        assert_eq!(eval("(mapcar 'boundp '(sfa sf-unbound))"), "(T nil)");
        assert_eq!(eval("(apply 'and '(1 2))"), "T");
        assert_eq!(eval("(apply 'or '(nil 3))"), "T");
        assert_eq!(eval("(vl-some 'eval '((+ 1 2)))"), "3");
        assert_eq!(eval("(apply 'eval '('(1)))"), "(1)");
        assert_eq!(eval("(apply 'if '(T 1 2))"), "1");
        assert_eq!(eval("(apply 'repeat '(2 3))"), "3");
        assert_eq!(eval("(apply 'progn '(1 2))"), "2");
        assert_eq!(eval("(vl-every 'boundp '(sfa))"), "T");
        assert!(eval_str("(apply 'setq '(sfc 5))", &mut env).is_err());
    }

    #[test]
    fn blackboard_is_shared_and_document_variables_are_not() {
        let mut one = create_default_env();
        let mut two = create_default_env();
        let eval = |env: &mut _, code: &str| eval_str(code, env).unwrap().to_string();
        assert_eq!(eval(&mut one, "(vl-bb-set 'bbtest 5)"), "5");
        assert_eq!(eval(&mut two, "(vl-bb-ref 'bbtest)"), "5");
        assert_eq!(eval(&mut two, "bbtest"), "nil");
        // from inside a function that has a local of the same name
        assert_eq!(eval(&mut one, "(defun f (/ v) (setq v 1) (vl-doc-set 'v 7) (list v (vl-doc-ref 'v)))(f)"), "(1 7)");
        assert_eq!(eval(&mut one, "v"), "7");
        assert_eq!(eval(&mut two, "(vl-doc-ref 'v)"), "nil");
    }

    #[test]
    fn test_multiline_setq() {
        let mut env = create_default_env();
        let code = r#"
            (setq a 10
                  b 20
                  c (+ a b))
        "#;
        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::Int(30));
        assert_eq!(eval_str("a", &mut env).unwrap(), Value::Int(10));
        assert_eq!(eval_str("b", &mut env).unwrap(), Value::Int(20));
    }

    #[test]
    fn test_defun_and_locals() {
        let mut env = create_default_env();
        let code = r#"
            (defun add-and-square (x y / sum)
                (setq sum (+ x y))
                (* sum sum)
            )
            (add-and-square 3 4)
        "#;
        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::Int(49));
        // Ensure local `sum` is not leaked to global scope (evaluates to nil in OpenCAD LISP)
        assert_eq!(eval_str("sum", &mut env).unwrap(), Value::Nil);
    }

    #[test]
    fn test_list_assoc_and_dxf_pairs() {
        let mut env = create_default_env();
        let code = r#"
            (setq elist '((0 . "LINE") (8 . "WALLS") (10 0.0 0.0 0.0) (11 10.0 10.0 0.0)))
            (cdr (assoc 0 elist))
        "#;
        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::Str("LINE".into()));

        let layer = eval_str("(cdr (assoc 8 elist))", &mut env).unwrap();
        assert_eq!(layer, Value::Str("WALLS".into()));
    }

    #[test]
    fn test_mapcar_lambda() {
        let mut env = create_default_env();
        let code = r#"
            (mapcar '(lambda (x) (* x 2)) '(1 2 3 4))
        "#;
        let res = eval_str(code, &mut env).unwrap();
        let expected = Value::from_slice(&[Value::Int(2), Value::Int(4), Value::Int(6), Value::Int(8)]);
        assert_eq!(res, expected);
    }

    #[test]
    fn test_vl_string_and_sort() {
        let mut env = create_default_env();
        let code = r#"
            (vl-string-subst "OpenCAD" "LISP" "LISP is great")
        "#;
        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::Str("OpenCAD is great".into()));

        let sort_code = r#"
            (vl-sort '(5 2 8 1 9) '<)
        "#;
        let sorted = eval_str(sort_code, &mut env).unwrap();
        let expected = Value::from_slice(&[Value::Int(1), Value::Int(2), Value::Int(5), Value::Int(8), Value::Int(9)]);
        assert_eq!(sorted, expected);
    }

    #[test]
    fn test_vl_catch_all() {
        let mut env = create_default_env();
        let code = r#"
            (setq err (vl-catch-all-apply '/ '(10 0)))
            (vl-catch-all-error-p err)
        "#;
        let res = eval_str(code, &mut env).unwrap();
        assert_eq!(res, Value::T);
    }

    #[test]
    fn test_file_io() {
        let mut env = create_default_env();
        let test_file = std::env::temp_dir().join("opencad_lisp_test_io.txt");
        let path_str = test_file.to_str().unwrap().replace('\\', "/");

        let write_code = format!(
            r#"
            (setq f (open "{}" "w"))
            (write-line "Line 1: Hello from OpenCAD LISP" f)
            (write-line "Line 2: 12345" f)
            (close f)
        "#,
            path_str
        );
        eval_str(&write_code, &mut env).unwrap();

        let read_code = format!(
            r#"
            (setq f (open "{}" "r"))
            (setq l1 (read-line f))
            (setq l2 (read-line f))
            (close f)
            (list l1 l2)
        "#,
            path_str
        );
        let res = eval_str(&read_code, &mut env).unwrap();
        let expected = Value::from_slice(&[
            Value::Str("Line 1: Hello from OpenCAD LISP".into()),
            Value::Str("Line 2: 12345".into()),
        ]);
        assert_eq!(res, expected);

        let _ = std::fs::remove_file(test_file);
    }

    #[test]
    fn open_gives_nil_when_the_file_cannot_be_opened() {
        let mut env = create_default_env();
        let mut eval = |code: &str| match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        let existing = std::env::temp_dir().join(format!("ocs-lisp-open-nil-{}.txt", std::process::id()));
        std::fs::write(&existing, "x\n").unwrap();
        let missing_dir = std::env::temp_dir().join(format!("ocs-lisp-open-nil-{}-missing", std::process::id()));
        let existing = existing.to_string_lossy().replace('\\', "/");
        let missing_dir = missing_dir.to_string_lossy().replace('\\', "/");
        eval(&format!("(setq ok \"{existing}\" no-file \"{missing_dir}/a.txt\")"));
        for (code, want) in [
            ("(open no-file \"r\")", "nil"),
            ("(open no-file \"w\")", "nil"),
            ("(open no-file \"a\")", "nil"),
            ("(if (setq f (open no-file \"r\")) (progn (close f) 'found) 'missing)", "MISSING"),
            ("(type (setq f (open ok \"r\")))", "FILE"),
            ("(read-line f)", "\"x\""),
            ("(close f)", "nil"),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
        // A bad mode or a non-string name is still an error.
        assert!(eval("(open ok \"x\")").starts_with("ERR"));
        assert!(eval("(open 5 \"r\")").starts_with("ERR"));
        let _ = std::fs::remove_file(&existing);
    }

    /// read-line reads a line that is not UTF-8 (a Windows-1252 CSV, a byte from
    /// write-char) as Windows-1252, as load reads source, instead of failing.
    #[test]
    fn read_line_reads_a_line_that_is_not_utf8() {
        let mut env = create_default_env();
        let mut eval = |code: &str| match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        let path = std::env::temp_dir().join(format!("ocs-lisp-read-line-1252-{}.txt", std::process::id()));
        std::fs::write(&path, b"M\xfcller;3\r\n\x80 5\r\nN\xc3\xa4he\r\n").unwrap();
        let name = path.to_string_lossy().replace('\\', "/");
        eval(&format!("(setq name \"{name}\" f (open name \"r\"))"));
        for (code, want) in [
            ("(read-line f)", "\"Müller;3\""),
            ("(read-line f)", "\"€ 5\""),
            // A UTF-8 line still reads as UTF-8.
            ("(read-line f)", "\"Nähe\""),
            ("(read-line f)", "nil"),
            ("(close f)", "nil"),
            // A byte written with write-char reads back as the same character code.
            ("(progn (setq f (open name \"w\")) (write-char 233 f) (write-line \"t\" f) (close f))", "nil"),
            ("(progn (setq f (open name \"r\")) (setq l (read-line f)) (close f) (list l (ascii l)))", "(\"ét\" 233)"),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
        let _ = std::fs::remove_file(&path);
    }

    /// vl-file-rename fails (nil) when the target file already exists, as the
    /// reference does, instead of replacing the target.
    #[test]
    fn vl_file_rename_does_not_replace_an_existing_file() {
        let mut env = create_default_env();
        let mut eval = |code: &str| match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        let dir = std::env::temp_dir().join(format!("ocs-lisp-rename-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        std::fs::write(dir.join("b.txt"), "b\n").unwrap();
        let d = dir.to_string_lossy().replace('\\', "/");
        eval(&format!("(setq a \"{d}/a.txt\" b \"{d}/b.txt\" c \"{d}/c.txt\")"));
        for (code, want) in [
            ("(vl-file-rename a b)", "nil"),
            ("(vl-file-rename a a)", "nil"),
            // Both files are left as they were.
            ("(vl-file-size a)", "2"),
            ("(progn (setq f (open b \"r\") l (read-line f)) (close f) l)", "\"b\""),
            // A target that does not exist is still renamed to.
            ("(vl-file-rename a c)", "T"),
            ("(list (vl-file-size a) (vl-file-size c))", "(nil 2)"),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// vl-file-copy with append fails (nil) when the source and the destination
    /// are the same file, as the reference does, instead of appending the file to itself.
    #[test]
    fn vl_file_copy_does_not_append_a_file_to_itself() {
        let mut env = create_default_env();
        let mut eval = |code: &str| match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        let dir = std::env::temp_dir().join(format!("ocs-lisp-copy-self-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        std::fs::write(dir.join("b.txt"), "b\n").unwrap();
        let d = dir.to_string_lossy().replace('\\', "/");
        eval(&format!(
            "(setq a \"{d}/a.txt\" a2 \"{d}/sub/../a.txt\" b \"{d}/b.txt\" c \"{d}/c.txt\")"
        ));
        for (code, want) in [
            ("(vl-file-copy a a T)", "nil"),
            // The same file under another spelling.
            ("(vl-file-copy a a2 T)", "nil"),
            // The file is left as it was.
            ("(vl-file-size a)", "2"),
            // Appending to another file, existing or not, works as before.
            ("(vl-file-copy a b T)", "2"),
            ("(vl-file-size b)", "4"),
            ("(vl-file-copy a c T)", "2"),
            ("(vl-file-size c)", "2"),
        ] {
            assert_eq!(eval(code), want, "{code}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// vl-file-systime gives the file's local modification time as the
    /// reference lists it, (year month day-of-week day hours minutes seconds),
    /// not a count of seconds.
    #[test]
    fn vl_file_systime_lists_the_modification_time() {
        let mut env = create_default_env();
        let path =
            std::env::temp_dir().join(format!("ocs-lisp-systime-{}.txt", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        // 2021-06-15 12:34:56 UTC, a Tuesday.
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_623_760_496);
        file.set_modified(time).unwrap();
        drop(file);
        let name = path.to_string_lossy().replace('\\', "/");
        let got = eval_str(&format!("(vl-file-systime \"{name}\")"), &mut env).unwrap();
        let _ = std::fs::remove_file(&path);
        let parts: Vec<i64> = got
            .to_vec()
            .unwrap_or_else(|| panic!("not a list: {got}"))
            .iter()
            .map(|v| match v {
                Value::Int(n) => *n,
                other => panic!("not an integer: {other} in {got}"),
            })
            .collect();
        // Every time zone has it on Tuesday June 15 or Wednesday June 16, at 56 seconds.
        assert_eq!(parts.len(), 7, "{got}");
        assert_eq!((parts[0], parts[1], parts[6]), (2021, 6, 56), "{got}");
        assert!(matches!((parts[2], parts[3]), (2, 15) | (3, 16)), "{got}");
        assert!(
            (0..24).contains(&parts[4]) && (0..60).contains(&parts[5]),
            "{got}"
        );
        assert_eq!(
            eval_str(&format!("(vl-file-systime \"{name}\")"), &mut env).unwrap(),
            Value::Nil
        );
    }

    #[test]
    fn test_geometry_math() {
        let mut env = create_default_env();
        let code = r#"
            (setq p1 '(10.0 20.0 0.0))
            (setq p2 '(40.0 60.0 0.0))
            (setq d (distance p1 p2))
            (setq a (angle '(0.0 0.0 0.0) '(10.0 10.0 0.0)))
            (setq p3 (polar '(0.0 0.0 0.0) 0.0 50.0))
            (list d (< (abs (- a (/ pi 4.0))) 1e-4) p3)
        "#;
        let res = eval_str(code, &mut env).unwrap();
        let items = res.to_vec().unwrap();
        assert_eq!(items[0], Value::Real(50.0));
        assert_eq!(items[1], Value::T);
        let p3_items = items[2].to_vec().unwrap();
        assert_eq!(p3_items[0], Value::Real(50.0));
        assert_eq!(p3_items[1], Value::Real(0.0));
        assert_eq!(p3_items[2], Value::Real(0.0));
    }

    #[test]
    fn test_unassigned_symbols_eval_to_nil() {
        let mut env = create_default_env();
        let res1 = eval_str("sdfsdf", &mut env).unwrap();
        assert_eq!(res1, Value::Nil);

        let res2 = eval_str("(null sdfsdf)", &mut env).unwrap();
        assert_eq!(res2, Value::T);

        let res3 = eval_str("(if sdfsdf \"yes\" \"no\")", &mut env).unwrap();
        assert_eq!(res3, Value::Str("no".into()));
    }

    #[test]
    fn test_equality_and_comparison_strings() {
        let mut env = create_default_env();
        assert_eq!(eval_str(r#"(= "+" "+")"#, &mut env).unwrap(), Value::T);
        assert_eq!(eval_str(r#"(= "+" "-")"#, &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str(r#"(/= "+" "-")"#, &mut env).unwrap(), Value::T);
        assert_eq!(eval_str(r#"(< "abc" "def")"#, &mut env).unwrap(), Value::T);
        assert_eq!(eval_str(r#"(<= "abc" "abc")"#, &mut env).unwrap(), Value::T);
        assert_eq!(eval_str(r#"(> "def" "abc")"#, &mut env).unwrap(), Value::T);
    }

    #[test]
    fn test_quasiquote_unquote_and_splice() {
        let mut env = create_default_env();

        // Basic unquote
        let res = eval_str("`(+ 1 ,(+ 2 3) 4)", &mut env).unwrap();
        assert_eq!(
            res,
            Value::from_slice(&[
                Value::Sym(Symbol::new("+")),
                Value::Int(1),
                Value::Int(5),
                Value::Int(4),
            ])
        );

        // Unquote-splicing
        let res2 = eval_str("`(a ,@'(b c) d)", &mut env).unwrap();
        assert_eq!(
            res2,
            Value::from_slice(&[
                Value::Sym(Symbol::new("A")),
                Value::Sym(Symbol::new("B")),
                Value::Sym(Symbol::new("C")),
                Value::Sym(Symbol::new("D")),
            ])
        );

        // Unquote-splicing nil
        let res3 = eval_str("`(a ,@nil d)", &mut env).unwrap();
        assert_eq!(
            res3,
            Value::from_slice(&[
                Value::Sym(Symbol::new("A")),
                Value::Sym(Symbol::new("D")),
            ])
        );

        // Quasiquote with dotted pair
        let res4 = eval_str("(setq val 42) `(code . ,val)", &mut env).unwrap();
        assert_eq!(res4, Value::cons(Value::Sym(Symbol::new("CODE")), Value::Int(42)));
    }

    #[test]
    fn test_recursion_and_mutual_recursion() {
        std::thread::Builder::new()
            .stack_size(4 * 1024 * 1024)
            .spawn(|| {
                let mut env = create_default_env();

                // Factorial recursion
                let fact_code = r#"
                    (defun fact (n)
                        (if (<= n 1)
                            1
                            (* n (fact (1- n)))))
                    (fact 6)
                "#;
                assert_eq!(eval_str(fact_code, &mut env).unwrap(), Value::Int(720));

                // Mutual recursion
                let mutual_code = r#"
                    (defun is-even (n)
                        (if (zerop n)
                            t
                            (is-odd (1- n))))
                    (defun is-odd (n)
                        (if (zerop n)
                            nil
                            (is-even (1- n))))
                    (list (is-even 10) (is-odd 10) (is-even 7) (is-odd 7))
                "#;
                let expected = Value::from_slice(&[Value::T, Value::Nil, Value::Nil, Value::T]);
                assert_eq!(eval_str(mutual_code, &mut env).unwrap(), expected);

                // Deep 2000-level recursion
                let deep_code = r#"
                    (defun test-recursion (n)
                        (if (> n 0)
                            (test-recursion (1- n))
                            n
                        )
                    )
                    (test-recursion 2000)
                "#;
                assert_eq!(eval_str(deep_code, &mut env).unwrap(), Value::Int(0));
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn test_recursion_depth_limit_stack_overflow() {
        std::thread::Builder::new()
            .stack_size(4 * 1024 * 1024)
            .spawn(|| {
                let mut env = create_default_env();
                let inf_code = r#"
                    (defun inf-loop () (inf-loop))
                    (inf-loop)
                "#;
                let res = eval_str(inf_code, &mut env);
                assert!(matches!(res, Err(LispError::StackOverflow)));
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn test_setq_global_scoping_in_functions() {
        let mut env = create_default_env();

        // 'loc' is local; 'glob' is undeclared so it must be global
        let code = r#"
            (defun test-scope (x / loc)
                (setq loc x)
                (setq glob x)
                loc
            )
            (test-scope 999)
        "#;
        assert_eq!(eval_str(code, &mut env).unwrap(), Value::Int(999));
        // glob should exist in top-level env
        assert_eq!(eval_str("glob", &mut env).unwrap(), Value::Int(999));
        // loc should NOT exist (nil)
        assert_eq!(eval_str("loc", &mut env).unwrap(), Value::Nil);
    }

    #[test]
    fn test_error_handling_and_custom_error_function() {
        let mut env = create_default_env();

        let code = r#"
            (setq err-result nil)
            (defun *error* (msg)
                (setq err-result (strcat "Intercepted: " msg))
            )
            (/ 1 0)
        "#;
        let res = eval_str(code, &mut env);
        assert!(res.is_err());
        // Verify *error* was invoked and captured the error message
        assert_eq!(
            eval_str("err-result", &mut env).unwrap(),
            Value::Str("Intercepted: divide by zero".into())
        );

        // Verify explicit (error "Custom failure")
        let code2 = r#"
            (error "Custom failure")
        "#;
        let res2 = eval_str(code2, &mut env);
        assert!(res2.is_err());
        assert_eq!(
            eval_str("err-result", &mut env).unwrap(),
            Value::Str("Intercepted: Custom failure".into())
        );
    }

    /// The usual `(defun c:x (/ *error* old) ...)`: the handler runs with the command's
    /// locals still there, once, and the outer one is left alone.
    #[test]
    fn a_local_error_handler_is_called() {
        let mut env = create_default_env();
        let code = r#"
            (setq log nil restored nil)
            (defun *error* (msg) (setq log (cons (strcat "global " msg) log)))
            (defun inner (/ x) (/ 1 0))
            (defun cmd (/ *error* old)
              (setq old 42)
              (defun *error* (msg) (setq log (cons msg log) restored old))
              (inner))
        "#;
        eval_str(code, &mut env).unwrap();
        assert!(eval_str("(cmd)", &mut env).is_err());
        assert!(get_last_error_diagnostic().is_some());
        let mut value = |code: &str| format!("{}", eval_str(code, &mut env).unwrap());
        assert_eq!(value("log"), r#"("divide by zero")"#);
        assert_eq!(value("restored"), "42");
        assert_eq!(value("old"), "nil");
        // Outside the command the global one is back.
        assert!(eval_str("(inner)", &mut env).is_err());
        assert_eq!(
            format!("{}", eval_str("(car log)", &mut env).unwrap()),
            r#""global divide by zero""#
        );
    }

    /// What a script reads from a caught error is worded as the reference words it.
    #[test]
    fn caught_errors_read_like_the_reference() {
        let mut env = create_default_env();
        eval_str(
            r#"(defun msg (f a / r)
                 (setq r (vl-catch-all-apply f a))
                 (if (vl-catch-all-error-p r) (vl-catch-all-error-message r) r))"#,
            &mut env,
        )
        .unwrap();
        for (call, want) in [
            (r#"(msg '+ '(1 "a"))"#, r#"bad argument type: numberp: "a""#),
            (r#"(msg 'strlen '(1))"#, "bad argument type: stringp 1"),
            (r#"(msg 'itoa '(1.5))"#, "bad argument type: fixnump: 1.5"),
            (r#"(msg 'length '(1))"#, "bad argument type: listp 1"),
            (r#"(msg 'vl-symbol-name '(1))"#, "bad argument type: symbolp 1"),
            (r#"(msg '/ '(1 0))"#, "divide by zero"),
            (r#"(msg 'abs nil)"#, "too few arguments"),
            (r#"(msg 'abs '(1 2))"#, "too many arguments"),
            (r#"(msg 'nosuchfn nil)"#, "no function definition: NOSUCHFN"),
            (r#"(msg 'exit nil)"#, "quit / exit abort"),
            (r#"(msg 'sqrt '(-1))"#, "function undefined for argument: -1"),
            (r#"(msg 1 nil)"#, "bad function: 1"),
            (r#"(msg 'gcd '(1.5 2))"#, "bad argument type: fixnump: 1.5"),
        ] {
            assert_eq!(eval_str(call, &mut env).unwrap(), Value::Str(want.into()), "{call}");
        }
    }

    /// Calls the reference refuses: list functions on atoms and dotted tails, user functions
    /// with the wrong number of arguments. nil still reads as the empty list.
    #[test]
    fn list_functions_and_user_calls_refuse_like_the_reference() {
        let mut env = create_default_env();
        eval_str(
            r#"(defun msg (f a / r)
                 (setq r (vl-catch-all-apply f a))
                 (if (vl-catch-all-error-p r) (vl-catch-all-error-message r) r))
               (defun two (a b) (list a b))"#,
            &mut env,
        )
        .unwrap();
        for (call, want) in [
            (r#"(msg 'car '("a"))"#, r#""bad argument type: consp \"a\"""#),
            (r#"(msg 'cadr '((1 . 2)))"#, r#""bad argument type: consp 2""#),
            (r#"(msg 'nth '(1 (1 . 2)))"#, r#""bad list: 2""#),
            (r#"(msg 'nth '(0 nil))"#, r#""bad argument type: consp nil""#),
            (r#"(msg 'nth '(-1 (1 2)))"#, r#""bad argument value: non-negative: -1""#),
            (r#"(msg 'last '("a"))"#, r#""bad argument type: listp \"a\"""#),
            (r#"(msg 'assoc '(1 ((2 . 3) 4 (1 . 5))))"#, r#""bad association list: (4 (1 . 5))""#),
            (r#"(msg 'member '(1 (2 . 3)))"#, r#""bad argument type: consp 3""#),
            (r#"(msg 'close '(nil))"#, r#""bad argument type: streamp nil""#),
            (r#"(msg 'two '(1))"#, r#""too few arguments""#),
            (r#"(msg 'two '(1 2 3))"#, r#""too many arguments""#),
            (r#"(msg '(lambda (x) x) nil)"#, r#""too few arguments""#),
            ("(car nil)", "nil"),
            ("(caddr '(1 2))", "nil"),
            ("(assoc 1 '((2 . 3) (1 . 5)))", "(1 . 5)"),
            ("(member 1 nil)", "nil"),
            ("(two 1 2)", "(1 2)"),
        ] {
            assert_eq!(eval_str(call, &mut env).unwrap().to_string(), want, "{call}");
        }
    }

    /// String and reader edge cases worded and answered as the reference does.
    #[test]
    fn string_edges_match_the_reference() {
        let mut env = create_default_env();
        eval_str(
            r#"(defun msg (f a / r)
                 (setq r (vl-catch-all-apply f a))
                 (if (vl-catch-all-error-p r) (vl-catch-all-error-message r) r))"#,
            &mut env,
        )
        .unwrap();
        for (call, want) in [
            (r#"(strlen "ab" "cd")"#, "4"),
            ("(strlen)", "0"),
            (r#"(msg 'substr '("hello" 0))"#, r#""bad argument value: positive 0""#),
            (r#"(msg 'substr '("hello" 2 -1))"#, r#""bad argument value: non-negative: -1""#),
            (r#"(substr "hello" 2 100)"#, r#""ello""#),
            (r#"(vl-string-search "" "abc")"#, "3"),
            (r#"(msg 'vl-string-search '("c" "abc" 5))"#, r#""bad argument value: string position out of range 5""#),
            (r#"(vl-string-search "a" "abca" 1)"#, "3"),
            (r#"(vl-string-subst "x" "" "abc")"#, r#""abcx""#),
            (r#"(vl-filename-extension "abc")"#, "nil"),
            (r#"(vl-filename-extension "c:/x/y.dwg")"#, r#"".dwg""#),
            (r#"(msg 'read '("("))"#, r#""malformed list on input""#),
            (r#"(msg 'read '(")"))"#, r#""extra right paren on input""#),
            (r#"(msg 'read (list (chr 34)))"#, r#""malformed string on input""#),
            (r#"(read "")"#, "nil"),
            (r#"(read "(1 . 2)")"#, "(1 . 2)"),
            ("(chr 0)", r#""""#),
            ("(vl-list->string '(0 65))", r#""A""#),
            (r#"(atof "1e500")"#, "0.0"),
            ("(vl-symbolp nil)", "nil"),
            ("(vl-symbolp 'a)", "T"),
            (r#"(xstrcase "abc")"#, r#""ABC""#),
        ] {
            let got = eval_str(call, &mut env).unwrap().to_string().replace("Evaluation error: ", "");
            assert_eq!(got, want, "{call}");
        }
    }

    /// strlen counts characters, the same units substr and vl-string-search
    /// take, so a name with an accented letter keeps its last characters.
    #[test]
    fn strlen_counts_characters_not_bytes() {
        let mut env = create_default_env();
        for (call, want) in [
            ("(strlen (chr 233))", "1"),
            (r#"(strlen "\U+20AC")"#, "1"),
            (r#"(strlen "Kat-ş.dwg" "é")"#, "10"),
            (
                r#"(substr "Kat-ş.dwg" 1 (- (strlen "Kat-ş.dwg") 4))"#,
                r#""Kat-ş""#,
            ),
            (r#"(substr "Kat-ş" (strlen "Kat-ş"))"#, r#""ş""#),
        ] {
            assert_eq!(
                eval_str(call, &mut env).unwrap().to_string(),
                want,
                "{call}"
            );
        }
    }

    /// atoms-family, setcfg/getcfg, vl-propagate, vlax-ldata-test and the compiled-application
    /// queries answer as in the reference.
    #[test]
    fn symbol_and_config_queries_match_the_reference() {
        let mut env = create_default_env();
        eval_str("(setq zz-nil nil zz-five 5) (defun c:zzq () 1)", &mut env).unwrap();
        for (call, want) in [
            (r#"(atoms-family 1 '("CAR" "NOSUCHFN_X" "pi"))"#, r#"("CAR" nil "PI")"#),
            (r#"(atoms-family 0 '("CAR" "ZZ-NIL" "C:ZZQ"))"#, "(CAR nil C:ZZQ)"),
            ("(type (car (atoms-family 1)))", "STR"),
            ("(type (car (atoms-family 0)))", "SYM"),
            (r#"(and (member "ZZ-FIVE" (atoms-family 1)) T)"#, "T"),
            (r#"(setcfg "appdata/test/k" "v")"#, r#""v""#),
            (r#"(getcfg "AppData/Test/K")"#, r#""v""#),
            (r#"(getcfg "AppData/Test/Missing")"#, r#""""#),
            (r#"(setcfg "Other/K" "v")"#, "nil"),
            (r#"(getcfg "AppData")"#, "nil"),
            ("(vl-propagate 'zz-five)", "5"),
            ("(vl-propagate 'zz-unbound)", "nil"),
            ("(vlax-ldata-test '(1 \"a\" 2.5 (1 . 2)))", "T"),
            ("(vlax-ldata-test nil)", "T"),
            (r#"(vl-vlx-loaded-p "nosuch")"#, "nil"),
            ("(vl-list-loaded-vlx)", "nil"),
        ] {
            assert_eq!(eval_str(call, &mut env).unwrap().to_string(), want, "{call}");
        }
        for call in [
            "(atoms-family 1 '(CAR))",
            r#"(atoms-family 1 "CAR")"#,
            r#"(setcfg "AppData/x" 5)"#,
            "(vl-propagate nil)",
            "(vl-vlx-loaded-p 5)",
        ] {
            assert!(eval_str(call, &mut env).is_err(), "{call}");
        }
    }

    #[test]
    fn a_caught_error_is_not_the_handlers() {
        let mut env = create_default_env();
        let code = r#"
            (setq log nil)
            (defun cmd (/ *error*)
              (defun *error* (msg) (setq log (cons msg log)))
              (vl-catch-all-apply '(lambda () (/ 1 0)) nil)
              (vl-catch-all-apply 'bad '(1))
              "done")
            (defun bad (a / *error*)
              (defun *error* (msg) (setq log (cons "bad" log)))
              (/ a 0))
        "#;
        eval_str(code, &mut env).unwrap();
        assert_eq!(eval_str("(cmd)", &mut env).unwrap(), Value::Str("done".into()));
        assert!(eval_str("log", &mut env).unwrap().is_nil());
    }

    #[test]
    fn exit_calls_the_handler() {
        let mut env = create_default_env();
        let code = r#"
            (defun cmd (/ *error*)
              (defun *error* (msg) (setq said msg))
              (exit))
            (cmd)
        "#;
        assert_eq!(eval_str(code, &mut env), Err(LispError::UserExit));
        assert_eq!(
            eval_str("said", &mut env).unwrap(),
            Value::Str("quit / exit abort".into())
        );
    }

    #[test]
    fn test_exit_and_quit() {
        let mut env = create_default_env();
        let res1 = eval_str("(exit)", &mut env);
        assert_eq!(res1, Err(LispError::UserExit));
        let res2 = eval_str("(quit)", &mut env);
        assert_eq!(res2, Err(LispError::UserExit));
    }

    #[test]
    fn test_error_diagnostic_captures_defun_and_call_stack() {
        let mut env = create_default_env();
        let code = r#"
            (defun my-helper (x / y)
                (setq y (+ x 10))
                (* y 2)
            )
            (defun c:mycmd ()
                (my-helper "bad-arg")
            )
            (c:mycmd)
        "#;
        let res = eval_str(code, &mut env);
        assert!(res.is_err());

        let diag = get_last_error_diagnostic().expect("Expected last error diagnostic");
        assert_eq!(diag.primitive.as_deref(), Some("+"));
        assert_eq!(diag.failing_expr.as_deref(), Some("(+ X 10)"));
        assert_eq!(diag.frames.len(), 2);
        assert_eq!(diag.frames[0].func_name, "MY-HELPER");
        assert_eq!(diag.frames[0].call_expr, "(MY-HELPER \"bad-arg\")");
        assert!(
            diag.frames[0]
                .defun_source
                .contains("(DEFUN MY-HELPER (X / Y) (SETQ Y (+ X 10)) (* Y 2))"),
            "Unexpected defun_source: {}",
            diag.frames[0].defun_source
        );
        assert_eq!(diag.frames[1].func_name, "C:MYCMD");
        assert_eq!(diag.frames[1].call_expr, "(C:MYCMD)");

        let full = diag.format_full();
        assert!(full.contains("Type error in +: expected number, got \"bad-arg\""), "Full: {full}");
        assert!(full.contains("; in expression: (+ X 10)"), "Full: {full}");
        assert!(full.contains("; in function:   (MY-HELPER \"bad-arg\")"), "Full: {full}");
        assert!(full.contains("; definition:    (DEFUN MY-HELPER (X / Y) (SETQ Y (+ X 10)) (* Y 2))"), "Full: {full}");
        assert!(full.contains("; called from:   (C:MYCMD)"), "Full: {full}");
    }

    #[test]
    fn an_error_names_the_file_and_the_line() {
        let dir = std::env::temp_dir().join(format!("ocs-lisp-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = |name: &str| dir.join(name).to_string_lossy().replace('\\', "/");
        let (inner, outer) = (path("inner.lsp"), path("outer.lsp"));
        let mut env = create_default_env();
        let mut report = |code: &str| {
            assert!(eval_str(code, &mut env).is_err(), "{code}");
            let diag = get_last_error_diagnostic().unwrap();
            (diag.format_cmdline(), diag.format_full())
        };
        // While the file loads, also from another file.
        std::fs::write(&inner, "(setq a 1)\n\n(progn\n  (+ a \"x\"))\n").unwrap();
        std::fs::write(&outer, format!("(setq b 1)\n(load \"{inner}\")\n")).unwrap();
        for file in [&inner, &outer] {
            let (line, full) = report(&format!("(load \"{file}\")"));
            assert!(line.ends_with("[(+ A \"x\")] (inner.lsp, line 4)"), "{line}");
            assert!(full.contains(&format!("; at:            {inner}, line 4")), "{full}");
        }
        // An unknown function, and a parenthesis too few.
        std::fs::write(&inner, "(setq a 1)\n(no-such-function a)\n").unwrap();
        let (line, _) = report(&format!("(load \"{inner}\")"));
        assert!(line.ends_with("(inner.lsp, line 2)"), "{line}");
        std::fs::write(&inner, "(setq a 1)\n(setq b (+ a 1)\n").unwrap();
        let (line, _) = report(&format!("(load \"{inner}\")"));
        assert!(line.ends_with("(inner.lsp)"), "{line}");
        // Later, when a function of the file is called from a typed line.
        std::fs::write(&inner, "(defun c:later ()\n  (car 5))\n").unwrap();
        let (line, _) = report(&format!("(load \"{inner}\") (c:later)"));
        assert!(line.starts_with("in C:LATER: ") && line.ends_with("(inner.lsp, line 2)"), "{line}");
        // A typed line has no place to name.
        assert!(!report("(+ 1 \"x\")").0.contains("line"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_trace_untrace_and_vl_bt() {
        let mut env = create_default_env();
        let code = r#"
            (defun double-val (n) (* n 2))
            (trace double-val)
            (setq r1 (double-val 21))
            (untrace double-val)
            (setq r2 (double-val 5))
            (defun inner-bt () (vl-bt))
            (defun outer-bt () (inner-bt))
            (setq bt-frames (outer-bt))
        "#;
        eval_str(code, &mut env).unwrap();
        assert_eq!(eval_str("r1", &mut env).unwrap(), Value::Int(42));
        assert_eq!(eval_str("r2", &mut env).unwrap(), Value::Int(10));
        let bt = eval_str("bt-frames", &mut env).unwrap();
        let bt_vec = bt.to_vec().expect("bt-frames should be a list");
        assert_eq!(bt_vec.len(), 2);
        assert_eq!(bt_vec[0], Value::Str("(INNER-BT)".into()));
        assert_eq!(bt_vec[1], Value::Str("(OUTER-BT)".into()));
    }

    #[test]
    fn test_sexpr_breakpoints_and_stepping() {
        use std::sync::{Arc, Mutex};

        let mut env = create_default_env();
        let code = "(defun c:test (/ a b)\n  (setq a (+ 10 (* 2 3)))\n  (setq b (* a 5))\n)";
        eval_str(code, &mut env).unwrap();

        // 1. Test StepInto through nested S-expressions inside (setq a (+ 10 (* 2 3)))
        let visited_into: Arc<Mutex<Vec<(u32, u32, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let visited_clone = visited_into.clone();
        set_debug_breakpoints(vec![]);
        set_debug_step_mode(DebugStepMode::StepInto);
        set_debug_pause_callback(Some(Arc::new(move |info| {
            visited_clone.lock().unwrap().push((
                info.span.start_line,
                info.span.start_col,
                info.expr_preview.clone(),
            ));
            DebugResumeAction::StepInto
        })));

        let res = eval_str_unspanned("(c:test)", &mut env).unwrap();
        assert_eq!(res, Value::Int(80));

        set_debug_pause_callback(None);
        set_debug_step_mode(DebugStepMode::None);

        let steps = visited_into.lock().unwrap().clone();
        assert_eq!(
            steps,
            vec![
                (2, 3, "(SETQ A (+ 10 (* 2 3)))".to_string()),
                (2, 11, "(+ 10 (* 2 3))".to_string()),
                (2, 17, "(* 2 3)".to_string()),
                (2, 17, "(* 2 3) => 6".to_string()),
                (2, 11, "(+ 10 (* 2 3)) => 16".to_string()),
                (2, 3, "(SETQ A (+ 10 (* 2 3))) => 16".to_string()),
                (3, 3, "(SETQ B (* A 5))".to_string()),
                (3, 11, "(* A 5)".to_string()),
                (3, 11, "(* A 5) => 80".to_string()),
                (3, 3, "(SETQ B (* A 5)) => 80".to_string()),
            ]
        );

        // 2. Test StepOver skips inner (+ 10 (* 2 3)) and (* 2 3) and pauses at sibling (setq b (* a 5))
        let visited_over: Arc<Mutex<Vec<(u32, u32, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let visited_over_clone = visited_over.clone();
        set_debug_breakpoints(vec![]);
        set_debug_step_mode(DebugStepMode::StepInto);
        set_debug_pause_callback(Some(Arc::new(move |info| {
            visited_over_clone.lock().unwrap().push((
                info.span.start_line,
                info.span.start_col,
                info.expr_preview.clone(),
            ));
            DebugResumeAction::StepOver
        })));

        let res2 = eval_str_unspanned("(c:test)", &mut env).unwrap();
        assert_eq!(res2, Value::Int(80));

        set_debug_pause_callback(None);
        set_debug_step_mode(DebugStepMode::None);

        let over_steps = visited_over.lock().unwrap().clone();
        assert_eq!(
            over_steps,
            vec![
                (2, 3, "(SETQ A (+ 10 (* 2 3)))".to_string()),
                (3, 3, "(SETQ B (* A 5))".to_string()),
            ]
        );

        // 3. Test ParenBreakpoint on inner (* 2 3) at line 2, col 17
        let hit_bp: Arc<Mutex<Vec<(u32, u32, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let hit_bp_clone = hit_bp.clone();
        set_debug_breakpoints(vec![(2, 17)]);
        set_debug_step_mode(DebugStepMode::None);
        set_debug_pause_callback(Some(Arc::new(move |info| {
            hit_bp_clone.lock().unwrap().push((
                info.span.start_line,
                info.span.start_col,
                info.expr_preview.clone(),
            ));
            DebugResumeAction::Continue
        })));

        let res3 = eval_str_unspanned("(c:test)", &mut env).unwrap();
        assert_eq!(res3, Value::Int(80));

        set_debug_pause_callback(None);
        set_debug_breakpoints(vec![]);

        let bp_hits = hit_bp.lock().unwrap().clone();
        assert_eq!(bp_hits, vec![(2, 17, "(* 2 3)".to_string())]);
    }

    #[test]
    fn test_recursion_depth_bypasses_raise_stack_overflow() {
        for case in [
            "(defun f () (apply 'f nil)) (f)",
            "(defun f (x) (mapcar 'f '(1))) (f 1)",
            "(setq x '(eval x)) (eval x)",
            "(setq a 'b b 'a) (apply 'a nil)",
        ] {
            let mut env = create_default_env();
            let res = eval_str_unspanned(case, &mut env);
            assert!(
                matches!(res, Err(LispError::StackOverflow)),
                "expected StackOverflow for `{case}`, got {res:?}"
            );
        }

        // `vl-catch-all-apply` recurses safely up to MAX_CALL_DEPTH and catches StackOverflow
        // rather than overflowing the OS stack.
        {
            let mut env = create_default_env();
            let res = eval_str_unspanned("(defun f () (vl-catch-all-apply 'f nil)) (f)", &mut env);
            assert!(
                matches!(res, Ok(ast::Value::CatchError(_)) | Err(LispError::StackOverflow)),
                "expected caught StackOverflow, got {res:?}"
            );
        }

        // Deeply nested quasiquote AST
        let mut expr = ast::Value::Int(1);
        for _ in 0..700 {
            expr = ast::Value::cons(expr, ast::Value::Nil);
        }
        let qq_expr = ast::Value::from_slice(&[
            ast::Value::Sym(ast::Symbol::new("QUASIQUOTE")),
            expr,
        ]);
        let mut env = create_default_env();
        let qq_res = eval::eval(&qq_expr, &mut env);
        assert!(
            matches!(qq_res, Err(LispError::StackOverflow)),
            "expected StackOverflow for deep quasiquote, got {qq_res:?}"
        );
    }

    #[test]
    fn test_root_command_hook_can_borrow_env_mutably() {
        let mut env = create_default_env();
        let env_for_hook = Rc::clone(&env);
        env.borrow_mut().command_hook = Some(std::sync::Arc::new(move |cmd_name| {
            let _ = cmd_name;
            let mut guard = env_for_hook.borrow_mut();
            guard.set_local(ast::Symbol::new("HOOK_RAN"), ast::Value::T);
        }));
        eval_str_unspanned("(defun c:reenter () 42)", &mut env).unwrap();
        assert_eq!(eval_str_unspanned("HOOK_RAN", &mut env).unwrap(), ast::Value::T);
    }

    #[test]
    fn test_setenv_rejects_invalid_names_and_preserves_valid_values() {
        let mut env = create_default_env();
        assert!(eval_str_unspanned("(setenv \"\" \"1\")", &mut env).is_err());
        assert!(eval_str_unspanned("(setenv \"A=B\" \"1\")", &mut env).is_err());
        assert!(eval::apply(
            &ast::Value::Sym(ast::Symbol::new("SETENV")),
            &[ast::Value::Str("A\0B".into()), ast::Value::Str("1".into())],
            &mut env
        )
        .is_err());
        assert_eq!(
            eval_str_unspanned("(progn (setenv \"OCS_GROUP1_TEST\" \"ok\") (getenv \"OCS_GROUP1_TEST\"))", &mut env).unwrap(),
            ast::Value::Str("ok".into())
        );
    }

    #[test]
    fn test_unclosed_file_handle_closes_on_drop() {
        let tmp = std::env::temp_dir().join("ocs_lisp_group1_unclosed_file_test.txt");
        let _ = std::fs::remove_file(&tmp);
        let path_escaped = tmp.to_string_lossy().replace('\\', "/");
        {
            let mut env = create_default_env();
            eval_str_unspanned(&format!("(setq f (open \"{path_escaped}\" \"w\")) (write-line \"hi\" f)"), &mut env).unwrap();
            // Intentionally drop `env` without calling `(close f)`.
        }
        // Dropping `env` closes the file descriptor so removing the file succeeds even on Windows.
        std::fs::remove_file(&tmp).expect("unclosed file handle should close on drop");
    }

    #[test]
    fn test_long_list_equality_ldata_and_drop_without_stack_overflow() {
        let mut a = ast::Value::Nil;
        let mut b = ast::Value::Nil;
        for i in 0..60_000 {
            a = ast::Value::cons(ast::Value::Int(i), a);
            b = ast::Value::cons(ast::Value::Int(i), b);
        }
        assert_eq!(a, b);
        let mut env = create_default_env();
        env.borrow_mut().set_local(ast::Symbol::new("LA"), a);
        env.borrow_mut().set_local(ast::Symbol::new("LB"), b);
        assert_eq!(eval_str_unspanned("(= LA LB)", &mut env).unwrap(), ast::Value::T);
        assert_eq!(eval_str_unspanned("(equal LA LB)", &mut env).unwrap(), ast::Value::T);
        assert_eq!(eval_str_unspanned("(equal LA LB 0.0)", &mut env).unwrap(), ast::Value::T);
        assert_eq!(eval_str_unspanned("(vlax-ldata-test LA)", &mut env).unwrap(), ast::Value::T);
    }

    #[test]
    fn test_cyclic_safearray_value_eq_does_not_recurse_infinitely() {
        use std::cell::RefCell;
        let sa = Rc::new(ast::SafeArray {
            vt: 12,
            bounds: vec![(0, 0)],
            items: RefCell::new(vec![ast::Value::Nil]),
        });
        let sa_val = ast::Value::SafeArray(Rc::clone(&sa));
        sa.items.borrow_mut()[0] = sa_val.clone();
        assert_eq!(sa_val, sa_val);
        // Break cycle so the test does not leak allocations.
        sa.items.borrow_mut()[0] = ast::Value::Nil;
    }

    #[test]
    fn test_c_command_hooks_track_defun_defun_q_and_setq_nil() {
        use std::sync::{Arc, Mutex};

        let mut env = create_default_env();
        let events: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        {
            let mut guard = env.borrow_mut();
            let ev_reg = Arc::clone(&events);
            guard.command_hook = Some(Arc::new(move |cmd| {
                ev_reg.lock().unwrap().push(format!("+{cmd}"));
            }));
            let ev_unreg = Arc::clone(&events);
            guard.unregister_command_hook = Some(Arc::new(move |cmd| {
                ev_unreg.lock().unwrap().push(format!("-{cmd}"));
            }));
        }

        eval_str_unspanned("(defun c:line () 1)", &mut env).unwrap();
        eval_str_unspanned("(setq c:line nil)", &mut env).unwrap();
        eval_str_unspanned("(defun-q c:line () 2)", &mut env).unwrap();
        eval_str_unspanned("(set 'c:line 42)", &mut env).unwrap();
        eval_str_unspanned("(setq c:line (lambda () 3))", &mut env).unwrap();
        eval_str_unspanned("(defun inner (/ c:line) (setq c:line nil))", &mut env).unwrap();
        eval_str_unspanned("(inner)", &mut env).unwrap();
        eval_str_unspanned("(setq c:line '(1 2))", &mut env).unwrap();

        let recorded = events.lock().unwrap().clone();
        assert_eq!(
            recorded,
            vec!["+LINE", "-LINE", "+LINE", "-LINE", "+LINE", "-LINE"]
        );
    }

    #[test]
    fn group6_core_autolisp_parity_fixes() {
        use std::sync::{Arc, Mutex};
        let mut env = create_default_env();
        let hook_cmds: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let hook_cmds_c = hook_cmds.clone();
        env.borrow_mut().command_hook = Some(Arc::new(move |name| {
            hook_cmds_c.lock().unwrap().push(name.to_string());
        }));

        // H-06: OPEN returns nil on missing file
        assert_eq!(
            eval_str(r#"(open "Z:/nonexistent_dir_for_ocs_test/missing_file.txt" "r")"#, &mut env).unwrap(),
            Value::Nil
        );

        // H-07: Unicode char count and Unicode scalars
        assert_eq!(eval_str(r#"(strlen "αβ")"#, &mut env).unwrap(), Value::Int(2));
        assert_eq!(
            eval_str(r#"(vl-string->list "AΩ")"#, &mut env).unwrap().to_string(),
            "(65 937)"
        );
        assert_eq!(
            eval_str(r#"(vl-list->string '(0 65 937))"#, &mut env).unwrap(),
            Value::Str("AΩ".into())
        );

        // H-08: inf / infinity / nan lex as Sym
        assert_eq!(eval_str("(type 'inf)", &mut env).unwrap(), Value::Sym(Symbol::new("SYM")));
        assert_eq!(eval_str("(type 'infinity)", &mut env).unwrap(), Value::Sym(Symbol::new("SYM")));
        assert_eq!(eval_str("(type 'nan)", &mut env).unwrap(), Value::Sym(Symbol::new("SYM")));
        assert_eq!(eval_str("(setq inf 7)", &mut env).unwrap(), Value::Int(7));

        // H-09: local nil *error* suppresses outer handler; StackOverflow invokes *error*
        eval_str(
            r#"
            (setq glog nil)
            (defun *error* (msg) (setq glog (cons msg glog)))
            (defun quiet (/ *error*) (/ 1 0))
            "#,
            &mut env,
        )
        .unwrap();
        assert!(eval_str("(quiet)", &mut env).is_err());
        assert_eq!(eval_str("glog", &mut env).unwrap(), Value::Nil);

        eval_str("(defun infrec (x) (infrec (+ x 1)))", &mut env).unwrap();
        assert!(matches!(
            eval_str("(infrec 0)", &mut env),
            Err(LispError::StackOverflow)
        ));
        assert_ne!(
            eval_str("glog", &mut env).unwrap(),
            Value::Nil,
            "StackOverflow should run *error*"
        );
        eval_str("(setq *error* nil)", &mut env).unwrap();

        // H-10: wcmatch leading ~ over comma list, comma in [...], backquote in [...]
        assert_eq!(eval_str(r#"(wcmatch "AB" "~*A*,*B*")"#, &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str(r#"(wcmatch "XY" "~*A*,*B*")"#, &mut env).unwrap(), Value::T);
        assert_eq!(eval_str(r#"(wcmatch "," "[a,b]")"#, &mut env).unwrap(), Value::T);
        assert_eq!(eval_str(r#"(wcmatch "]" "[`]a]")"#, &mut env).unwrap(), Value::T);

        // H-11: exact = /= ZEROP
        assert_eq!(eval_str("(= 1.0 (+ 1.0 1e-13))", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(/= 1.0 (+ 1.0 1e-13))", &mut env).unwrap(), Value::T);
        assert_eq!(eval_str("(zerop 1e-13)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(zerop 0.0)", &mut env).unwrap(), Value::T);

        // H-12: i32 wrap per step
        assert_eq!(
            eval_str("(+ 2147483647 1 1.0)", &mut env).unwrap(),
            Value::Real(-2147483647.0)
        );

        // H-13: vl-file-systime 8-int local list, case-insensitive vl-directory-files, read-line raw bytes
        let tmp_dir = std::env::temp_dir().join(format!("ocs_lisp_g6_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let tmp_file = tmp_dir.join("Demo.lsp");
        std::fs::write(&tmp_file, b"abc\r\r\ncaf\xE9\n").unwrap();
        let sys_time = eval_str(
            &format!(r#"(vl-file-systime {:?})"#, tmp_file.to_string_lossy()),
            &mut env,
        )
        .unwrap()
        .to_vec()
        .unwrap();
        assert_eq!(sys_time.len(), 7);
        assert!(matches!(sys_time[0], Value::Int(y) if y >= 2020));
        if cfg!(windows) {
            let files = eval_str(
                &format!(r#"(vl-directory-files {:?} "*.LSP" 1)"#, tmp_dir.to_string_lossy()),
                &mut env,
            )
            .unwrap()
            .to_vec()
            .unwrap();
            assert_eq!(files, vec![Value::Str("Demo.lsp".into())]);
        }
        let lines = eval_str(
            &format!(
                r#"(progn (setq f (open {:?} "r") l1 (read-line f) l2 (read-line f) l3 (read-line f)) (close f) (list l1 l2 l3))"#,
                tmp_file.to_string_lossy()
            ),
            &mut env,
        )
        .unwrap()
        .to_vec()
        .unwrap();
        assert_eq!(
            lines,
            vec![
                Value::Str("abc\r".into()),
                Value::Str("caf\u{00E9}".into()),
                Value::Nil
            ]
        );
        let _ = std::fs::remove_dir_all(&tmp_dir);

        // M-01..M-12
        eval_str("(setq _bound_nil nil)", &mut env).unwrap();
        assert_eq!(eval_str("(boundp '_bound_nil)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(vl-symbol-name 't)", &mut env).unwrap(), Value::Str("T".into()));
        assert_eq!(eval_str("(vl-propagate 't)", &mut env).unwrap(), Value::T);
        assert_eq!(eval_str("(equal 1 2 1e30)", &mut env).unwrap(), Value::T);
        assert_eq!(
            eval_str("(equal (lambda (x) x) (lambda (x) (+ x 1)))", &mut env).unwrap(),
            Value::Nil
        );
        assert_eq!(eval_str("(repeat -1 1)", &mut env).unwrap(), Value::Nil);
        assert!(eval_str("(repeat 1.5 1)", &mut env).is_err());
        assert!(eval_str("(quote a b)", &mut env).is_err());
        eval_str("(defun-q c:dqtest () 42)", &mut env).unwrap();
        assert!(hook_cmds.lock().unwrap().iter().any(|c| c == "DQTEST"));
        assert!(eval_str("(defun-q bad_dq () 1 . 2)", &mut env).is_err());
        assert_eq!(eval_str("(rem 100 11 3)", &mut env).unwrap(), Value::Int(1));
        assert_eq!(eval_str("(rem 10)", &mut env).unwrap(), Value::Int(10));
        assert_eq!(eval_str(r#"(read "; comment only\n")"#, &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(chr -1)", &mut env).unwrap(), Value::Str(String::new()));
        assert_eq!(eval_str(r#"(princ "x" nil)"#, &mut env).unwrap(), Value::Str("x".into()));
        assert_eq!(eval_str(r#"(write-line "x" nil)"#, &mut env).unwrap(), Value::Str("x".into()));
        assert_eq!(eval_str("(write-char 65 nil)", &mut env).unwrap(), Value::Int(65));
        assert!(eval_str(r#"(princ "x" 99)"#, &mut env).is_err());
        assert!(eval_str("(vl-position 1 5)", &mut env).is_err());
        assert!(eval_str("(vl-member-if 'numberp 5)", &mut env).is_err());
        assert!(eval_str("(vl-every 'numberp 5)", &mut env).is_err());
        assert!(eval_str("(vl-some 'numberp 5)", &mut env).is_err());
        assert_eq!(eval_str("(atoms-family 1 nil)", &mut env).unwrap(), Value::Nil);
        assert!(eval_str(r#"(atoms-family 1 '("CAR" . "PI"))"#, &mut env).is_err());
    }

    /// Guard against changing negative `repeat` counts into an error:
    /// although reference documentation says the count must be a positive integer,
    /// verified real CAD runtime behavior returns `nil` and skips the body for
    /// zero and negative integer counts (while still rejecting real counts).
    #[test]
    fn repeat_negative_count_returns_nil_without_running_body() {
        let mut env = create_default_env();
        eval_str("(setq ran nil)", &mut env).unwrap();
        assert_eq!(eval_str("(repeat 0 (setq ran T) 42)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(repeat -1 (setq ran T) 42)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("(repeat -100 (setq ran T) 42)", &mut env).unwrap(), Value::Nil);
        assert_eq!(eval_str("ran", &mut env).unwrap(), Value::Nil);
        assert!(eval_str("(repeat 1.5 (setq ran T))", &mut env).is_err());
        assert_eq!(eval_str("ran", &mut env).unwrap(), Value::Nil);
    }

    #[test]
    fn buffered_writer_flushes_on_eval_return_and_before_open() {
        let mut env = create_default_env();
        let path = std::env::temp_dir().join(format!(
            "opencad_lisp_unclosed_write_{}.txt",
            std::process::id()
        ));
        let path_str = path.to_string_lossy().replace('\\', "\\\\");

        // 1. Write without calling (close f) while keeping `f` alive in global env.
        //    Finishing top-level evaluation must flush buffered bytes to disk.
        let write_code = format!(
            r#"(setq f (open "{path_str}" "w"))
               (write-line "line-one" f)
               (princ "part-two" f)"#
        );
        eval_str(&write_code, &mut env).unwrap();
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(on_disk.contains("line-one"), "expected line-one on disk, got: {on_disk:?}");
        assert!(on_disk.contains("part-two"), "expected part-two on disk, got: {on_disk:?}");

        // 2. Write more without closing and read it back via (open path "r") inside
        //    the same evaluation before eval_str returns.
        let readback_code = format!(
            r#"(write-line "-done" f)
               (setq r (open "{path_str}" "r"))
               (setq l1 (read-line r))
               (setq l2 (read-line r))
               (close r)
               (close f)
               (list l1 l2)"#
        );
        let res = eval_str(&readback_code, &mut env).unwrap();
        let items = res.to_vec().unwrap();
        assert_eq!(items, vec![Value::Str("line-one".into()), Value::Str("part-two-done".into())]);

        let _ = std::fs::remove_file(&path);
    }
}
