//! Variables have dynamic scope: a function sees the locals of whoever called it.

use lisp_core::{create_default_env, eval_str};

/// Each case runs in a fresh session; the value of its last expression counts.
fn check(cases: &[(&str, &str)]) {
    for (code, want) in cases {
        let mut env = create_default_env();
        let got = match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        assert_eq!(got, *want, "{code}");
    }
}

#[test]
fn a_called_function_sees_its_callers_locals() {
    check(&[
        ("(defun g () v) (defun h (/ v) (setq v 5) (g)) (h)", "5"),
        // Arguments as well, and through a function that binds nothing itself.
        ("(defun g () v) (defun m () (g)) (defun h (v) (m)) (h 7)", "7"),
        // The nearest caller that binds the name counts, not the global value.
        ("(setq v 1) (defun g () v) (defun m (/ v) (setq v 3) (g)) (defun h (/ v) (setq v 2) (m)) (h)", "3"),
        ("(defun g () v) (defun h (/ v) (setq v 5) (mapcar '(lambda (x) (+ x (g))) '(1 2))) (h)", "(6 7)"),
        ("(defun g () v) (defun h (/ v) (setq v 5) (vl-catch-all-apply 'g nil)) (h)", "5"),
    ]);
}

#[test]
fn setq_in_a_called_function_changes_the_callers_local() {
    check(&[
        ("(setq v 1) (defun g () (setq v 9)) (defun h (/ v) (g) v) (list (h) v)", "(9 1)"),
        ("(defun g () (setq v 9)) (defun h (/ v) (g)) (h) v", "nil"),
    ]);
}

#[test]
fn locals_are_gone_after_the_call() {
    check(&[
        ("(defun h (/ v) (setq v 5) v) (h) v", "nil"),
        ("(setq v 1) (defun h (/ v) (setq v 5) (car 3)) (vl-catch-all-apply 'h nil) v", "1"),
        // A function handed out of the call that made it keeps none of that call's locals.
        ("(defun mk (v) (lambda () v)) (setq v 1 f (mk 8)) (f)", "1"),
    ]);
}

#[test]
fn defun_binds_its_name_the_way_setq_does() {
    check(&[
        // Not declared local: the function stays after the call.
        ("(defun h () (defun k () 4) nil) (h) (k)", "4"),
        ("(defun h (x) (defun k () 4) x) (h 1) (k)", "4"),
        // Declared local: gone after the call, and a function called from here finds it.
        ("(defun k () 1) (defun g () (k)) (defun h (/ k) (defun k () 4) (g)) (list (h) (k))", "(4 1)"),
    ]);
}

#[test]
fn a_loop_variable_is_local_to_its_loop() {
    check(&[
        ("(setq x 1) (foreach x '(5 6) x) x", "1"),
        ("(foreach x '(5 6) (setq last x)) (list x last)", "(nil 6)"),
        // A helper's loop leaves the caller's variable of that name alone.
        ("(defun g () (foreach x '(5 6) x)) (defun h (/ x) (setq x 2) (g) x) (h)", "2"),
        ("(defun g () x) (defun h (/ r) (foreach x '(5 6) (setq r (cons (g) r))) r) (h)", "(6 5)"),
        ("(setq x 1) (vl-catch-all-apply '(lambda () (foreach x '(5 6) (car 3)))) x", "1"),
    ]);
}

#[test]
fn local_error_handler_sees_the_locals_of_the_routine() {
    check(&[(
        "(defun fin (m) (setq seen (list v m)))
         (defun h (/ *error* v) (defun *error* (m) (fin m)) (setq v 5) (exit))
         (vl-catch-all-apply 'h nil)
         (defun w (/ *error* v) (defun *error* (m) (fin \"x\")) (setq v 6) (*error* 1)) (w) seen",
        "(6 \"x\")",
    )]);
}

#[test]
fn deep_recursion_reads_globals_and_outer_locals() {
    check(&[(
        "(setq step 1)
         (defun down (n) (if (> n 0) (+ step near (down (- n 1))) 0))
         (defun h (/ near) (setq near 2) (down 400)) (h)",
        "1200",
    )]);
}
