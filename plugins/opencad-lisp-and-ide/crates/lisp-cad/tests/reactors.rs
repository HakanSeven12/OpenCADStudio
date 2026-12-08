use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, reactors, MockCadBridge};
use lisp_core::{eval_str, Env, Value};

fn env() -> Rc<RefCell<Env>> {
    create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())))
}

fn run(env: &mut Rc<RefCell<Env>>, code: &str) -> String {
    eval_str(code, env)
        .map(|v| v.to_string())
        .unwrap_or_else(|e| panic!("{code}: {e}"))
}

#[test]
fn reactors_are_listed_by_type_and_keep_their_data() {
    let mut env = env();
    run(
        &mut env,
        r#"(setq a (vlr-command-reactor "tag-a" '((:vlr-commandEnded . on-end))))"#,
    );
    run(
        &mut env,
        r#"(setq b (vlr-miscellaneous-reactor "tag-b" '((:vlr-pickfirstModified . on-pick))))"#,
    );
    run(&mut env, r#"(setq c (vlr-command-reactor nil nil))"#);
    for (code, want) in [
        ("(vlr-type a)", ":VLR-COMMAND-REACTOR"),
        ("(vlr-data a)", "\"tag-a\""),
        ("(type a)", "VLA-OBJECT"),
        ("(mapcar 'car (vlr-reactors))", "(:VLR-COMMAND-REACTOR :VLR-MISCELLANEOUS-REACTOR)"),
        ("(length (cdr (assoc :vlr-command-reactor (vlr-reactors :vlr-command-reactor))))", "2"),
        ("(vlr-reactors :vlr-object-reactor)", "nil"),
        ("(equal (vlr-reactions a) '((:vlr-commandEnded . on-end)))", "T"),
        ("(vlr-added-p b)", "T"),
        // A removed reactor is still listed (it can be added again) but no longer added.
        ("(progn (vlr-remove b) (list (vlr-added-p b) (length (vlr-reactors))))", "(nil 2)"),
        ("(progn (vlr-add b) (vlr-added-p b))", "T"),
        ("(progn (vlr-data-set a '(1 2)) (vlr-data a))", "(1 2)"),
        ("(progn (vlr-reaction-set a :vlr-commandWillStart 'on-start) (length (vlr-reactions a)))", "2"),
        ("(progn (vlr-remove-all :vlr-command-reactor) (list (vlr-added-p a) (vlr-added-p c) (vlr-added-p b)))", "(nil nil T)"),
        ("(length (vlr-types))", "19"),
        ("(vlr-reaction-names :vlr-lisp-reactor)", "(:VLR-LISPWILLSTART :VLR-LISPENDED :VLR-LISPCANCELLED)"),
        ("(vlr-pers a)", "nil"),
        ("(list (eq :vlr-modified ':vlr-modified) (eq :vlr-sysVarChanged ':vlr-sysVarChanged))", "(T T)"),
        ("(vlr-current-reaction-name)", "nil"),
    ] {
        assert_eq!(run(&mut env, code), want, "{code}");
    }
    for bad in [
        "(vlr-data 5)",
        "(vlr-command-reactor nil)",
        "(vlr-command-reactor nil '(5))",
        "(vlr-reactors :vlr-nothing-reactor)",
        "(vlr-object-reactor '(\"x\") nil nil)",
    ] {
        assert!(eval_str(bad, &mut env).is_err(), "{bad} should fail");
    }
}

#[test]
fn editor_events_run_the_callbacks_of_added_reactors() {
    let mut env = env();
    run(
        &mut env,
        r#"(progn
            (setq log nil)
            (defun on-start (r args) (setq log (cons (list (vlr-current-reaction-name) (vlr-data r) args) log)))
            (defun on-bad (r args) (/ 1 0))
            (setq one (vlr-command-reactor "one" '((:vlr-commandWillStart . on-start))))
            (setq bad (vlr-command-reactor "bad" '((:vlr-commandWillStart . on-bad))))
            (setq off (vlr-command-reactor "off" '((:vlr-commandWillStart . on-start))))
            (vlr-remove off))"#,
    );
    let errors = reactors::fire_editor(
        &mut env,
        ":vlr-commandWillStart",
        Value::from_slice(&[Value::Str("LINE".into())]),
    );
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains(":VLR-COMMANDWILLSTART"), "{errors:?}");
    assert_eq!(
        run(&mut env, "log"),
        r#"((:VLR-COMMANDWILLSTART "one" ("LINE")))"#
    );
    // Events no reactor waits for, and events of other scopes, run nothing.
    assert!(reactors::fire_editor(&mut env, ":vlr-commandEnded", Value::Nil).is_empty());
    assert!(reactors::wants(":vlr-commandWillStart"));
    reactors::set_scope(7);
    assert!(!reactors::wants(":vlr-commandWillStart"));
    assert_eq!(run(&mut env, "(vlr-reactors)"), "nil");
    reactors::fire_editor(&mut env, ":vlr-commandWillStart", Value::Nil);
    assert_eq!(run(&mut env, "(length log)"), "1");
    reactors::set_scope(0);
    reactors::drop_scope(0);
    assert_eq!(run(&mut env, "(vlr-reactors)"), "nil");
}

#[test]
fn object_reactors_follow_their_owners() {
    let mut env = env();
    run(
        &mut env,
        r#"(progn
            (setq p (vlax-ename->vla-object (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))))
            (setq q (vlax-ename->vla-object (entmakex '((0 . "LINE") (10 0.0 1.0 0.0) (11 1.0 1.0 0.0)))))
            (setq seen nil)
            (defun moved (owner r args) (setq seen (cons (list (vlax-vla-object->ename owner) (vlr-data r)) seen)))
            (setq r (vlr-object-reactor (list p) "box" '((:vlr-modified . moved)))))"#,
    );
    let handle = |name: &str, env: &mut Rc<RefCell<Env>>| match eval_str(name, env).unwrap() {
        Value::VlaObject(h) => h,
        other => panic!("{other}"),
    };
    let (p, q) = (handle("p", &mut env), handle("q", &mut env));
    assert_eq!(reactors::watched_owners(":vlr-modified"), vec![p]);
    assert!(reactors::fire_object(&mut env, q, ":vlr-modified", Value::Nil).is_empty());
    assert_eq!(run(&mut env, "(length seen)"), "0");
    reactors::fire_object(&mut env, p, ":vlr-modified", Value::Nil);
    assert_eq!(
        run(
            &mut env,
            "(list (equal (caar seen) (vlax-vla-object->ename p)) (cadar seen))"
        ),
        "(T \"box\")"
    );

    assert_eq!(
        run(
            &mut env,
            "(progn (vlr-owner-add r q) (vlr-owner-add r q) (length (vlr-owners r)))"
        ),
        "2"
    );
    assert_eq!(
        run(
            &mut env,
            "(progn (vlr-owner-remove r p) (equal (vlr-owners r) (list q)))"
        ),
        "T"
    );
    assert_eq!(reactors::watched_owners(":vlr-modified"), vec![q]);
    reactors::fire_object(&mut env, p, ":vlr-modified", Value::Nil);
    assert_eq!(run(&mut env, "(length seen)"), "1");
    run(&mut env, "(vlr-remove r)");
    assert!(reactors::watched_owners(":vlr-modified").is_empty());
}

/// A command reactor callback always gets (reactor (list "NAME")), as in other CAD
/// programs, with "" when the host does not know the name: a callback that calls
/// (strcase (car args)) must not fail with "expected string, got nil".
#[test]
fn command_events_always_hand_the_callback_a_command_name() {
    let mut env = env();
    run(
        &mut env,
        r#"(progn
            (setq log nil)
            (defun on-end (r args) (setq log (cons (strcase (car args)) log)))
            (vlr-command-reactor nil '((:vlr-commandEnded . on-end) (:vlr-commandWillStart . on-end))))"#,
    );
    let none = reactors::fire_editor(&mut env, ":vlr-commandEnded", Value::Nil);
    let named = reactors::fire_editor(
        &mut env,
        ":vlr-commandEnded",
        Value::from_slice(&[Value::Str("line".into())]),
    );
    let started = reactors::fire_editor(&mut env, ":vlr-commandWillStart", Value::Nil);
    assert!(none.is_empty(), "{none:?}");
    assert!(named.is_empty(), "{named:?}");
    assert!(started.is_empty(), "{started:?}");
    assert_eq!(run(&mut env, "(reverse log)"), r#"("" "LINE" "")"#);
}
