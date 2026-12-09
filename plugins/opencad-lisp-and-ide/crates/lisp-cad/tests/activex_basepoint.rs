use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn ray_and_xline_base_point_reads_and_writes() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    for (etype, direction) in [("RAY", "1.0 0.0 0.0"), ("XLINE", "0.0 1.0 0.0")] {
        run(&format!(
            r#"(setq o (vlax-ename->vla-object (entmakex '((0 . "{etype}") (8 . "0") (10 1.0 2.0 0.0) (11 {direction})))))"#
        ))
        .unwrap();
        assert_eq!(run("(vla-get-BasePoint o)").unwrap(), "(1.0 2.0 0.0)", "{etype}");
        run("(vla-put-BasePoint o '(5 6 0))").unwrap();
        assert_eq!(run("(vla-get-BasePoint o)").unwrap(), "(5.0 6.0 0.0)", "{etype}");
    }
}
