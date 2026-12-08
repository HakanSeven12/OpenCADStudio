use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn shape_and_tolerance_insertion_points_read_and_write() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    for (etype, body) in [
        ("SHAPE", r#"(2 . "Standard") (40 . 2.5) (50 . 0.0) (70 . 0)"#),
        ("TOLERANCE", r#"(3 . "Standard") (1 . "%%v") (40 . 2.5) (50 . 0.0)"#),
    ] {
        run(&format!(
            r#"(setq o (vlax-ename->vla-object (entmakex '((0 . "{etype}") (8 . "0") (10 1.0 2.0 0.0) {body}))))"#
        ))
        .unwrap();
        assert_eq!(run("(vla-get-InsertionPoint o)").unwrap(), "(1.0 2.0 0.0)", "{etype}");
        run("(vla-put-InsertionPoint o '(7 8 0))").unwrap();
        assert_eq!(run("(vla-get-InsertionPoint o)").unwrap(), "(7.0 8.0 0.0)", "{etype}");
    }
}
