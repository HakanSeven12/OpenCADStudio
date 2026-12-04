use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn a_local_that_repeats_an_argument_keeps_its_value() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    for (code, want) in [
        ("(defun f (a b / c a) (list a b c))", "F"),
        ("(f 1 2)", "(1 2 nil)"),
        // It is still local: the global keeps its value.
        (
            "(progn (setq a 99) (defun g (a / a) (setq a (1+ a)) a) (list (g 5) a))",
            "(6 99)",
        ),
    ] {
        assert_eq!(
            run(code).unwrap_or_else(|e| panic!("{code}: {e}")),
            want,
            "{code}"
        );
    }
}

#[test]
fn catch_all_apply_without_an_argument_list() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    for (code, want) in [
        ("(vl-catch-all-apply (function (lambda nil 42)))", "42"),
        ("(vl-catch-all-error-p (vl-catch-all-apply (function (lambda nil (/ 1 0)))))", "T"),
        ("(vl-catch-all-error-p (vl-catch-all-apply (function (lambda nil (no-such-function)))))", "T"),
        ("(vl-catch-all-apply '+ '(1 2))", "3"),
    ] {
        assert_eq!(run(code).unwrap_or_else(|e| panic!("{code}: {e}")), want, "{code}");
    }
    assert!(run("(vl-catch-all-apply)").is_err());
}

#[test]
fn built_in_symbols_keep_their_lower_case_names() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    for (code, want) in [
        (":vlax-true", ":vlax-true"),
        ("(list :vlax-true :vlax-false :vlax-null)", "(:vlax-true :vlax-false :vlax-null)"),
        ("(eq :vlax-true ':VLAX-TRUE)", "T"),
        ("(vl-symbol-name ':vlax-false)", "\":vlax-false\""),
        ("(vl-princ-to-string (read \":VLAX-TRUE\"))", "\":vlax-true\""),
        ("(vl-symbol-name 'variant)", "\"variant\""),
        ("(list 'safearray 'abc (type 1))", "(safearray ABC INT)"),
    ] {
        assert_eq!(run(code).unwrap_or_else(|e| panic!("{code}: {e}")), want, "{code}");
    }
}
