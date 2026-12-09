use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn minsert_is_named_and_its_spacings_read_and_write() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    run(r#"(setq o (vlax-ename->vla-object (entmakex '((0 . "INSERT") (8 . "0") (2 . "MYBLOCK") (10 1.0 2.0 0.0) (70 . 2) (71 . 3) (44 . 1.5) (45 . 2.5)))))"#)
        .unwrap();

    assert_eq!(run("(vla-get-ObjectName o)").unwrap(), "\"AcDbMInsertBlock\"");
    assert_eq!(run("(vla-get-ColumnSpacing o)").unwrap(), "1.5");
    assert_eq!(run("(vla-get-RowSpacing o)").unwrap(), "2.5");

    run("(vla-put-ColumnSpacing o 4.0)").unwrap();
    run("(vla-put-RowSpacing o 5.0)").unwrap();
    assert_eq!(run("(vla-get-ColumnSpacing o)").unwrap(), "4.0");
    assert_eq!(run("(vla-get-RowSpacing o)").unwrap(), "5.0");
}
