use std::sync::{Arc, Mutex};

use lisp_cad::{register_cad_builtins, MockCadBridge};
use lisp_core::{create_default_env, eval_str, Value};

fn make_env() -> std::rc::Rc<std::cell::RefCell<lisp_core::Env>> {
    let env = create_default_env();
    let bridge = Arc::new(Mutex::new(MockCadBridge::new()));
    register_cad_builtins(&mut env.borrow_mut(), bridge);
    env
}

#[test]
fn tier1_visual_lisp_and_reactors() {
    let mut env = make_env();

    // vlax-2d-point
    let res = eval_str(
        "(let ((p (vlax-2d-point 3.5 4.5))) (vlax-safearray->list (vlax-variant-value p)))",
        &mut env,
    )
    .unwrap();
    assert_eq!(res.to_vec().unwrap(), vec![Value::Real(3.5), Value::Real(4.5)]);

    let res2 = eval_str(
        "(vlax-safearray->list (vlax-variant-value (vlax-2d-point '(1.0 2.0 9.0))))",
        &mut env,
    )
    .unwrap();
    assert_eq!(res2.to_vec().unwrap(), vec![Value::Real(1.0), Value::Real(2.0)]);

    // vl-load-reactors, vl-exit-with-error, vl-exit-with-value
    assert_eq!(eval_str("(vl-load-reactors)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vl-exit-with-value 42)", &mut env).unwrap(), Value::Int(42));
    let err = eval_str(
        r#"(let ((e (vl-catch-all-apply 'vl-exit-with-error '("boom-msg"))))
             (if (vl-catch-all-error-p e) (vl-catch-all-error-message e)))"#,
        &mut env,
    )
    .unwrap();
    assert!(err.to_string().contains("boom-msg"));

    // vl-load-all
    let path = std::env::temp_dir().join(format!("ocs_vl_load_all_{}.lsp", std::process::id()));
    std::fs::write(&path, "(setq *loaded_all_val* 777)\n").unwrap();
    let p_str = path.to_string_lossy().replace('\\', "\\\\");
    eval_str(&format!(r#"(vl-load-all "{p_str}")"#), &mut env).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(eval_str("*loaded_all_val*", &mut env).unwrap(), Value::Int(777));

    // vlr-beep-reaction, vlr-trace-reaction, vlr-notification, vlr-set-notification
    assert_eq!(eval_str("(vlr-beep-reaction)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(vlr-trace-reaction "ev" '(1 2))"#, &mut env).unwrap(), Value::Nil);
    let notif = eval_str(
        r#"(progn
             (setq r (vlr-command-reactor "d" nil))
             (setq before (vlr-notification r))
             (vlr-set-notification r 'all-documents)
             (setq after (vlr-notification r))
             (vlr-remove r)
             (list before after))"#,
        &mut env,
    )
    .unwrap();
    let pair = notif.to_vec().unwrap();
    assert_eq!(pair[0].to_string(), "ACTIVE-DOCUMENT-ONLY");
    assert_eq!(pair[1].to_string(), "ALL-DOCUMENTS");
}

#[test]
fn tier1_cad_viewport_and_property_api() {
    let mut env = make_env();

    // vports & setview
    let vp = eval_str("(vports)", &mut env).unwrap();
    assert!(!vp.to_vec().unwrap().is_empty());
    let sv = eval_str(
        r#"(setview '((0 . "VIEW") (2 . "V1") (40 . 100.0) (10 0.0 0.0) (11 0.0 0.0 1.0) (12 0.0 0.0 0.0)))"#,
        &mut env,
    )
    .unwrap();
    assert!(!sv.is_nil());

    // getcname
    assert_eq!(eval_str(r#"(getcname "_LINE")"#, &mut env).unwrap(), Value::Str("LINE".into()));
    assert_eq!(eval_str(r#"(getcname "LINE")"#, &mut env).unwrap(), Value::Str("_LINE".into()));
    assert_eq!(eval_str(r#"(getcname "")"#, &mut env).unwrap(), Value::Nil);

    // findtrustedfile
    let path = std::env::temp_dir().join(format!("ocs_trusted_{}.txt", std::process::id()));
    std::fs::write(&path, "ok").unwrap();
    let p_str = path.to_string_lossy().replace('\\', "\\\\");
    let found = eval_str(&format!(r#"(findtrustedfile "{p_str}")"#), &mut env).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(matches!(found, Value::Str(s) if !s.is_empty()));

    // getpropertyvalue, setpropertyvalue, ispropertyreadonly, dumpallproperties, vlax-dump-object
    eval_str(
        r#"(setq ln (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0))))
           (setq vobj (vlax-ename->vla-object ln))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(
        eval_str(r#"(getpropertyvalue ln "Layer")"#, &mut env).unwrap(),
        Value::Str("0".into())
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue ln "Length")"#, &mut env).unwrap(),
        Value::Real(10.0)
    );
    assert_eq!(
        eval_str(r#"(setpropertyvalue ln "Color" 3)"#, &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue ln "Color")"#, &mut env).unwrap(),
        Value::Int(3)
    );
    assert_eq!(
        eval_str(r#"(ispropertyreadonly ln "Length")"#, &mut env).unwrap(),
        Value::T
    );
    assert_eq!(
        eval_str(r#"(ispropertyreadonly ln "Color")"#, &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(eval_str("(vlax-dump-object vobj T)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(dumpallproperties ln)", &mut env).unwrap(), Value::Nil);
}

#[test]
fn tier2_and_tier3_compatibility_builtins() {
    let mut env = make_env();

    // vlax-add-cmd / vlax-remove-cmd
    let res = eval_str(
        r#"(progn
             (defun _my_cmd_fn () 99)
             (setq added (vlax-add-cmd "MY_TEST_CMD" '_my_cmd_fn))
             (setq val (c:my_test_cmd))
             (setq removed (vlax-remove-cmd "MY_TEST_CMD"))
             (list added val removed))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(
        res.to_vec().unwrap(),
        vec![Value::Str("MY_TEST_CMD".into()), Value::Int(99), Value::T]
    );

    // vl-acad-defun / vl-acad-undefun / namespace stubs
    assert_eq!(
        eval_str(
            "(progn (defun _exp_fn () 1) (vl-acad-defun '_exp_fn) (vl-acad-undefun '_exp_fn))",
            &mut env
        )
        .unwrap(),
        Value::T
    );
    assert_eq!(eval_str("(vl-doc-export '_s)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(vl-doc-import "app" '_s)"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vl-arx-import)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(vl-unload-vlx "none")"#, &mut env).unwrap(), Value::Nil);

    // vlax-typeinfo-available-p, product keys, menugroup, help
    assert_eq!(
        eval_str("(vlax-typeinfo-available-p (vlax-get-acad-object))", &mut env).unwrap(),
        Value::T
    );
    assert_eq!(eval_str("(vlax-typeinfo-available-p 123)", &mut env).unwrap(), Value::Nil);
    assert!(matches!(eval_str("(vlax-product-key)", &mut env).unwrap(), Value::Str(s) if !s.is_empty()));
    assert!(matches!(eval_str("(vlax-machine-product-key)", &mut env).unwrap(), Value::Str(s) if !s.is_empty()));
    assert!(matches!(eval_str("(vlax-user-product-key)", &mut env).unwrap(), Value::Str(s) if !s.is_empty()));
    assert_eq!(eval_str(r#"(menugroup "ACAD")"#, &mut env).unwrap(), Value::Str("ACAD".into()));
    assert_eq!(eval_str(r#"(menugroup "UNKNOWN_GRP")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(
        eval_str(r#"(setfunhelp "C:FOO" "h.chm" "t")"#, &mut env).unwrap(),
        Value::Str("C:FOO".into())
    );
    assert_eq!(eval_str("(help)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(acad_helpdlg "h.chm" "t")"#, &mut env).unwrap(), Value::Nil);

    // Tier 3 legacy stubs
    assert_eq!(eval_str("(alloc 1024)", &mut env).unwrap(), Value::Int(1024));
    assert_eq!(eval_str("(expand 2)", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(mem)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vmon)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(ads)", &mut env).unwrap(), Value::Nil);
    assert_eq!(
        eval_str(r#"(arxload "missing.arx" "fb")"#, &mut env).unwrap(),
        Value::Str("fb".into())
    );
    assert_eq!(
        eval_str(r#"(arxunload "missing.arx" "fb2")"#, &mut env).unwrap(),
        Value::Str("fb2".into())
    );
    assert_eq!(eval_str(r#"(vl-vbaload "none.dvb")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(vl-vbarun "none")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(
        eval_str(r#"(vlax-import-type-library :tlb-filename "none.tlb")"#, &mut env).unwrap(),
        Value::Nil
    );
}
