use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

const PLINE: &str = r#"(setq o (vlax-ename->vla-object (entmakex
    '((0 . "LWPOLYLINE") (8 . "0") (90 . 3) (70 . 0)
      (10 0.0 0.0) (40 . 0.2) (41 . 0.4) (42 . 1.0)
      (10 10.0 0.0) (42 . -0.5)
      (10 20.0 0.0)))))"#;

#[test]
fn bulge_and_width_of_each_vertex() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    run(PLINE).unwrap();
    for (code, want) in [
        // The index may be a real, as routines pass a curve parameter.
        (
            "(list (vla-GetBulge o 0) (vla-GetBulge o 1.0) (vla-GetBulge o 2))",
            "(1.0 -0.5 0.0)",
        ),
        ("(progn (vla-SetBulge o 1 0.25) (vla-GetBulge o 1))", "0.25"),
        (
            "(progn (vla-GetWidth o 0 'sw 'ew) (list sw ew))",
            "(0.2 0.4)",
        ),
        (
            "(progn (vla-SetWidth o 1 0.5 0.6) (vla-GetWidth o 1 'sw 'ew) (list sw ew))",
            "(0.5 0.6)",
        ),
        ("(vlax-method-applicable-p o 'GetBulge)", "T"),
        ("(vlax-property-available-p o 'ConstantWidth T)", "T"),
    ] {
        assert_eq!(
            run(code).unwrap_or_else(|e| panic!("{code}: {e}")),
            want,
            "{code}"
        );
    }
    for bad in [
        "(vla-GetBulge o 3)",
        "(vla-GetBulge o 0.5)",
        "(vla-SetWidth o 0 -1.0 0.0)",
    ] {
        assert!(run(bad).is_err(), "{bad}");
    }
}

// Reference: ConstantWidth fails while the widths differ; setting it gives every
// segment that width; one vertex width set afterwards drops it again.
#[test]
fn constant_width() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    run(PLINE).unwrap();
    assert!(run("(vla-get-ConstantWidth o)").is_err());
    for (code, want) in [
        (
            "(progn (vla-put-ConstantWidth o 0.25) (vla-get-ConstantWidth o))",
            "0.25",
        ),
        (
            "(cdr (assoc 43 (entget (vlax-vla-object->ename o))))",
            "0.25",
        ),
        (
            "(progn (vla-GetWidth o 2 'sw 'ew) (list sw ew))",
            "(0.25 0.25)",
        ),
        (
            "(progn (vla-SetWidth o 0 0.1 0.2) (assoc 43 (entget (vlax-vla-object->ename o))))",
            "nil",
        ),
        (
            "(progn (vla-GetWidth o 1 'sw 'ew) (list sw ew))",
            "(0.25 0.25)",
        ),
    ] {
        assert_eq!(
            run(code).unwrap_or_else(|e| panic!("{code}: {e}")),
            want,
            "{code}"
        );
    }
    assert!(run("(vla-get-ConstantWidth o)").is_err());
}

#[test]
fn add_dim_arc_in_model_space() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    run(PLINE).unwrap();
    run("(setq ms (vla-get-ModelSpace (vla-get-Document o)))").unwrap();
    let code = "(progn (setq d (vla-AddDimArc ms (vlax-3d-point 0 0 0) (vlax-3d-point 10 0 0) \
                (vlax-3d-point 0 10 0) (vlax-3d-point 9 9 0))) \
                (setq l (entget (vlax-vla-object->ename d))) \
                (mapcar '(lambda (c) (cdr (assoc c l))) '(0 10 13 14 15)))";
    assert_eq!(
        run(code).unwrap(),
        "(\"ARC_DIMENSION\" (9.0 9.0 0.0) (10.0 0.0 0.0) (0.0 10.0 0.0) (0.0 0.0 0.0))"
    );
    assert_eq!(
        run("(vlax-method-applicable-p ms 'AddDimArc)").unwrap(),
        "T"
    );
    assert!(run("(vla-AddDimArc ms (vlax-3d-point 0 0 0))").is_err());
}
