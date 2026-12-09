use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn face_coordinates_read_and_write() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    run(r#"(setq o (vlax-ename->vla-object (entmakex '((0 . "3DFACE") (8 . "0") (10 1.0 2.0 0.0) (11 3.0 4.0 0.0) (12 5.0 6.0 0.0) (13 7.0 8.0 0.0)))))"#)
        .unwrap();

    assert_eq!(
        run("(vla-get-Coordinates o)").unwrap(),
        "(1.0 2.0 0.0 3.0 4.0 0.0 5.0 6.0 0.0 7.0 8.0 0.0)"
    );

    run("(vla-put-Coordinates o '(11 22 0 33 44 0 55 66 0 77 88 0))").unwrap();
    assert_eq!(
        run("(vla-get-Coordinates o)").unwrap(),
        "(11.0 22.0 0.0 33.0 44.0 0.0 55.0 66.0 0.0 77.0 88.0 0.0)"
    );

    assert!(run("(vla-put-Coordinates o '(1 2 3))").is_err());
}
