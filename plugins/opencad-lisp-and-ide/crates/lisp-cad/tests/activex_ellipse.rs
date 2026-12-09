use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn ellipse_center_and_radii_are_readable_and_writable() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    run(r#"(setq o (vlax-ename->vla-object (entmakex '((0 . "ELLIPSE") (8 . "0") (10 3.0 4.0 0.0) (11 10.0 0.0 0.0) (40 . 0.5) (41 . 0.0) (42 . 6.283185307179586)))))"#)
        .unwrap();

    assert_eq!(run("(vla-get-Center o)").unwrap(), "(3.0 4.0 0.0)");
    assert_eq!(run("(vla-get-MajorRadius o)").unwrap(), "10.0");
    assert_eq!(run("(vla-get-MinorRadius o)").unwrap(), "5.0");

    run("(vla-put-Center o '(6 8 0))").unwrap();
    assert_eq!(run("(vla-get-Center o)").unwrap(), "(6.0 8.0 0.0)");

    run("(vla-put-MajorRadius o 20.0)").unwrap();
    assert_eq!(run("(vla-get-MajorRadius o)").unwrap(), "20.0");
    assert_eq!(run("(vla-get-MinorRadius o)").unwrap(), "10.0");

    run("(vla-put-MinorRadius o 5.0)").unwrap();
    assert_eq!(run("(vla-get-MinorRadius o)").unwrap(), "5.0");
}
