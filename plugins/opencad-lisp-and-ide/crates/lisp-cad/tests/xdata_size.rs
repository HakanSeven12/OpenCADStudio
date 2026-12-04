use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

/// `xdsize` and `xdroom` count the bytes the way the reference does.
#[test]
fn xdata_size_and_room() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    run(r#"(regapp "XdA") (regapp "XdB")
           (setq e (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))"#)
        .unwrap();
    for (code, want) in [
        (r#"(xdsize '(-3 ("XdA")))"#, "0"),
        (r#"(xdsize '(-3 ("XdA" (1000 . ""))))"#, "6"),
        (r#"(xdsize '(-3 ("XdA" (1000 . "a"))))"#, "8"),
        (r#"(xdsize '(("XdA" (1000 . "ab")) ("XdB" (1000 . "ab"))))"#, "20"),
        (r#"(xdsize '(-3 ("XdA" (1070 . 1) (1071 . 2) (1040 . 1.0) (1010 1.0 2.0 3.0))))"#, "48"),
        (r#"(xdsize '(-3 ("XdA" (1002 . "{") (1002 . "}") (1004 . "0A0B"))))"#, "13"),
        (r#"(xdsize '(-3 ("NotRegistered" (1000 . "a"))))"#, "nil"),
        ("(xdroom e)", "16383"),
        (r#"(progn (entmod (append (entget e) '((-3 ("XdA" (1000 . "hello")))))) (xdroom e))"#, "16367"),
    ] {
        assert_eq!(run(code).unwrap_or_else(|e| panic!("{code}: {e}")), want, "{code}");
    }
    for bad in [
        "(xdsize nil)",
        "(xdsize '(1 2))",
        r#"(xdsize '((-3 ("XdA"))))"#,
        r#"(xdsize '(-3 ("XdA" (1000 . 5))))"#,
        r#"(xdsize '(-3 ("XdA" (999 . "x"))))"#,
        r#"(xdroom "x")"#,
    ] {
        assert!(run(bad).is_err(), "{bad}");
    }
}

/// `entget` reads application names as wildcard patterns, in the entity's order.
#[test]
fn entget_takes_application_patterns() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    run(r#"(regapp "XdA") (regapp "XdB")
           (setq e (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)
                               (-3 ("XdA" (1000 . "a")) ("XdB" (1000 . "b"))))))
           (defun apps (l) (mapcar 'car (cdr (assoc -3 (entget e l)))))"#)
        .unwrap();
    for (code, want) in [
        (r#"(apps '("xd*"))"#, r#"("XdA" "XdB")"#),
        (r#"(apps '("?dB"))"#, r#"("XdB")"#),
        (r#"(apps '("XDB,nope"))"#, r#"("XdB")"#),
        (r#"(apps '("nope"))"#, "nil"),
    ] {
        assert_eq!(run(code).unwrap_or_else(|e| panic!("{code}: {e}")), want, "{code}");
    }
}

/// `defun-q` keeps the function as a list that can be read, changed and appended.
#[test]
fn defun_q_functions_are_lists() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    for (code, want) in [
        ("(defun-q zzq (a) (* a 2))", "ZZQ"),
        ("(zzq 4)", "8"),
        ("(type zzq)", "LIST"),
        ("zzq", "((A) (* A 2))"),
        ("(defun-q-list-ref 'zzq)", "((A) (* A 2))"),
        ("(defun-q-list-set 'zzq '((a) (+ a 100)))", "ZZQ"),
        ("(list (zzq 1) (defun-q-list-ref 'zzq))", "(101 ((A) (+ A 100)))"),
        ("(defun-q-list-ref 'car)", "nil"),
        // The s::startup pattern: append the body of one function to another.
        ("(defun-q s1 () (setq r1 1))", "S1"),
        ("(defun-q s2 () (setq r2 2))", "S2"),
        ("(setq s1 (append s1 (cdr s2)))", "(nil (SETQ R1 1) (SETQ R2 2))"),
        ("(progn (s1) (list r1 r2))", "(1 2)"),
        ("(defun-q loc (/ x) (setq x 5) x)", "LOC"),
        ("(loc)", "5"),
        ("(apply 'zzq '(2))", "102"),
        ("(mapcar 'zzq '(1 2))", "(101 102)"),
    ] {
        assert_eq!(run(code).unwrap_or_else(|e| panic!("{code}: {e}")), want, "{code}");
    }
}
