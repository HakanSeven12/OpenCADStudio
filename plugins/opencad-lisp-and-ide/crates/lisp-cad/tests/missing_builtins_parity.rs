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

    // vl-load-reactors, vl-exit-with-error, vl-exit-with-value (must actually unwind!)
    assert_eq!(eval_str("(vl-load-reactors)", &mut env).unwrap(), Value::Nil);
    assert_eq!(
        eval_str(
            "(progn (setq _ran_after nil) (vl-exit-with-value 42) (setq _ran_after T) 99)",
            &mut env
        )
        .unwrap(),
        Value::Int(42)
    );
    assert_eq!(eval_str("_ran_after", &mut env).unwrap(), Value::Nil);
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

    // vlr-beep-reaction, vlr-trace-reaction, vlr-notification, vlr-set-notification (cross-scope!)
    assert_eq!(eval_str("(vlr-beep-reaction)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(vlr-trace-reaction "ev" '(1 2))"#, &mut env).unwrap(), Value::Nil);
    lisp_cad::reactors::set_scope(501);
    eval_str(
        r#"(progn
             (setq _r_hits 0)
             (defun _on_cmd (r d) (setq _r_hits (1+ _r_hits)))
             (setq _r_local (vlr-command-reactor "loc" '((:vlr-commandEnded . _on_cmd))))
             (setq _r_all (vlr-command-reactor "all" '((:vlr-commandEnded . _on_cmd))))
             (vlr-set-notification _r_all 'all-documents))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(eval_str("(vlr-notification _r_local)", &mut env).unwrap().to_string(), "ACTIVE-DOCUMENT-ONLY");
    assert_eq!(eval_str("(vlr-notification _r_all)", &mut env).unwrap().to_string(), "ALL-DOCUMENTS");

    // In a different document scope (502), only the 'all-documents reactor should fire!
    lisp_cad::reactors::set_scope(502);
    assert!(lisp_cad::reactors::wants(":VLR-COMMANDENDED"));
    lisp_cad::reactors::fire_editor(&mut env, ":VLR-COMMANDENDED", Value::Nil);
    assert_eq!(eval_str("_r_hits", &mut env).unwrap(), Value::Int(1));

    lisp_cad::reactors::drop_scope(501);
    lisp_cad::reactors::drop_scope(502);
    lisp_cad::reactors::set_scope(0);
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

    // getpropertyvalue (plain LISP points + /X sub-path), setpropertyvalue (/X), ispropertyreadonly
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
        eval_str(r#"(getpropertyvalue ln "StartPoint")"#, &mut env).unwrap().to_vec().unwrap(),
        vec![Value::Real(0.0), Value::Real(0.0), Value::Real(0.0)]
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue ln "EndPoint/X")"#, &mut env).unwrap(),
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
        eval_str(r#"(setpropertyvalue ln "EndPoint/X" 25.0)"#, &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue ln "EndPoint/X")"#, &mut env).unwrap(),
        Value::Real(25.0)
    );
    assert_eq!(
        eval_str(r#"(ispropertyreadonly ln "Length")"#, &mut env).unwrap(),
        Value::T
    );
    assert_eq!(
        eval_str(r#"(ispropertyreadonly ln "Color")"#, &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str(r#"(ispropertyreadonly ln "EndPoint/X")"#, &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(eval_str("(vlax-dump-object vobj T)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(dumpallproperties ln)", &mut env).unwrap(), Value::Nil);

    // Released VLA object: vlax-typeinfo-available-p returns nil and vlax-dump-object errors,
    // while Ename-based getpropertyvalue still works without reviving the released VLA wrapper.
    eval_str("(vlax-release-object vobj)", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-typeinfo-available-p vobj)", &mut env).unwrap(), Value::Nil);
    assert!(eval_str("(vlax-dump-object vobj)", &mut env).is_err());
    assert!(eval_str(r#"(getpropertyvalue vobj "Layer")"#, &mut env).is_err());
    assert_eq!(
        eval_str(r#"(getpropertyvalue ln "Layer")"#, &mut env).unwrap(),
        Value::Str("0".into())
    );
    assert_eq!(eval_str("(vlax-object-released-p vobj)", &mut env).unwrap(), Value::T);

    // Scalar property with index or /X axis fails cleanly instead of returning a bogus value.
    assert!(eval_str(r#"(getpropertyvalue ln "Layer" 0)"#, &mut env).is_err());
    assert!(eval_str(r#"(ispropertyreadonly ln "Layer/X")"#, &mut env).is_err());
    assert_eq!(eval_str(r#"(getcname "bad cmd")"#, &mut env).unwrap(), Value::Nil);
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

    // vl-acad-defun / vl-acad-undefun
    assert_eq!(
        eval_str(
            "(progn (defun _exp_fn () 1) (vl-acad-defun '_exp_fn) (vl-acad-undefun '_exp_fn))",
            &mut env
        )
        .unwrap(),
        Value::T
    );

    // Unsupported VLX / ARX / VBA / COM TLB / external help functions error explicitly
    for code in [
        "(vl-doc-export '_s)",
        r#"(vl-doc-import "app" '_s)"#,
        "(vl-arx-import)",
        r#"(vl-unload-vlx "none")"#,
        r#"(vl-vbaload "none.dvb")"#,
        r#"(vl-vbarun "none")"#,
        r#"(vlax-import-type-library :tlb-filename "none.tlb")"#,
        "(help)",
        r#"(acad_helpdlg "h.chm" "t")"#,
        r#"(arxload "missing.arx")"#,
        r#"(arxunload "missing.arx")"#,
    ] {
        let err = eval_str(code, &mut env).expect_err(&format!("expected error for {code}"));
        assert!(
            err.to_string().contains("not supported in OpenCAD Studio"),
            "unexpected error for {code}: {err}"
        );
    }

    // vlax-typeinfo-available-p, product keys, menugroup, setfunhelp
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
    assert_eq!(
        eval_str(r#"(setfunhelp "NOT_A_CMD" "h.chm" "t")"#, &mut env).unwrap(),
        Value::Nil
    );

    // Deprecated memory functions & arxload/arxunload onfailure fallback
    let _prev = eval_str("(alloc 1024)", &mut env).unwrap();
    assert_eq!(eval_str("(alloc 2048)", &mut env).unwrap(), Value::Int(1024));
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
}

#[test]
fn regression_checks_for_audit_findings() {
    let mut env = make_env();

    // 1. vl-exit-with-value unwinding through a defun with local *error* must NOT call *error*.
    let res = eval_str(
        r#"(progn
             (setq _local_err_called nil)
             (defun _with_local_err (/ *error*)
               (defun *error* (m) (setq _local_err_called m))
               (vl-exit-with-value 321)
               999)
             (_with_local_err))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(res, Value::Int(321));
    assert_eq!(eval_str("_local_err_called", &mut env).unwrap(), Value::Nil);

    // 2. Object reactor set to 'all-documents must NOT fire across scopes on unrelated handles.
    lisp_cad::reactors::set_scope(601);
    eval_str(
        r#"(progn
             (setq _obj_hits 0)
             (defun _on_mod (o r p) (setq _obj_hits (1+ _obj_hits)))
             (setq _ln (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0))))
             (setq _vo (vlax-ename->vla-object _ln))
             (setq _orx (vlr-object-reactor (list _vo) "o" '((:vlr-modified . _on_mod))))
             (vlr-set-notification _orx 'all-documents))"#,
        &mut env,
    )
    .unwrap();
    let handle = match eval_str("_ln", &mut env).unwrap() {
        Value::Ename(h) => h,
        other => panic!("expected Ename, got {other}"),
    };
    lisp_cad::reactors::set_scope(602);
    lisp_cad::reactors::fire_object(&mut env, handle, ":VLR-MODIFIED", Value::Nil);
    assert_eq!(eval_str("_obj_hits", &mut env).unwrap(), Value::Int(0));
    assert!(lisp_cad::reactors::watched_owners(":VLR-MODIFIED").is_empty());

    // 3. Reactor handles must NOT pass vlax-typeinfo-available-p or vlax-dump-object.
    assert_eq!(eval_str("(vlax-typeinfo-available-p _orx)", &mut env).unwrap(), Value::Nil);
    assert!(eval_str("(vlax-dump-object _orx)", &mut env).is_err());

    lisp_cad::reactors::drop_scope(601);
    lisp_cad::reactors::drop_scope(602);
    lisp_cad::reactors::set_scope(0);

    // 4. setpropertyvalue with optional 4th index arg updates the indexed component.
    eval_str(r#"(setpropertyvalue _ln "EndPoint" 99.0 1)"#, &mut env).unwrap();
    assert_eq!(
        eval_str(r#"(getpropertyvalue _ln "EndPoint/Y")"#, &mut env).unwrap(),
        Value::Real(99.0)
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue _ln "EndPoint/X")"#, &mut env).unwrap(),
        Value::Real(5.0)
    );

    // 5. vl-exit-with-error requires a string argument; vlax-remove-cmd doesn't pollute env.
    assert!(eval_str("(vl-exit-with-error 123)", &mut env).is_err());
    assert_eq!(eval_str(r#"(vlax-remove-cmd "NEVER_EXISTED_CMD")"#, &mut env).unwrap(), Value::Nil);
    assert!(env.borrow().get(&lisp_core::Symbol::new("C:NEVER_EXISTED_CMD")).is_none());

    // 6. setview combines group 10 (center offset) + group 12 (target) instead of overwriting,
    //    and validates optional viewport id.
    let env2 = create_default_env();
    let bridge2 = Arc::new(Mutex::new(MockCadBridge::new()));
    register_cad_builtins(&mut env2.borrow_mut(), bridge2.clone());
    let mut env2 = env2;
    eval_str(
        r#"(setview '((0 . "VIEW") (2 . "V1") (40 . 100.0) (10 50.0 75.0) (11 0.0 0.0 1.0) (12 0.0 0.0 0.0)))"#,
        &mut env2,
    )
    .unwrap();
    let cmds = bridge2.lock().unwrap().executed_commands.clone();
    assert!(
        cmds.iter().any(|c| c == "ZOOM CENTER 50 75 0 100"),
        "expected ZOOM CENTER 50 75 0 100, got: {cmds:?}"
    );
    assert!(eval_str(r#"(setview '((0 . "VIEW")) "bad-id")"#, &mut env2).is_err());

    // 7. vports defaults model-space viewport id to 2 (matching standard CVPORT).
    let vp_id = eval_str("(caar (vports))", &mut env2).unwrap();
    assert_eq!(vp_id, Value::Int(2));

    // 8. vlax-add-cmd rejects a symbol bound to a non-callable value; setfunhelp accepts 1-arg clear.
    eval_str("(setq _not_a_fn 42)", &mut env2).unwrap();
    assert!(eval_str(r#"(vlax-add-cmd "BAD_CMD" '_not_a_fn)"#, &mut env2).is_err());
    assert_eq!(
        eval_str(r#"(setfunhelp "C:FOO")"#, &mut env2).unwrap(),
        Value::Str("C:FOO".into())
    );

    // 9. Reactor callback calling vl-exit-with-value must not record a reactor error.
    lisp_cad::reactors::set_scope(701);
    eval_str(
        r#"(progn
             (defun _rx_exit (r d) (vl-exit-with-value 123))
             (vlr-command-reactor "ex" '((:vlr-commandEnded . _rx_exit))))"#,
        &mut env2,
    )
    .unwrap();
    let errs = lisp_cad::reactors::fire_editor(&mut env2, ":VLR-COMMANDENDED", Value::Nil);
    assert!(errs.is_empty(), "expected no reactor error on vl-exit-with-value, got: {errs:?}");
    lisp_cad::reactors::drop_scope(701);
    lisp_cad::reactors::set_scope(0);
}

#[test]
fn completeness_checks_for_properties_vertices_setview_and_cmd_aliases() {
    let mut env = make_env();

    // 1. vlax-add-cmd with local-name + integer cmd-flags registers both C:<GLOBAL> and C:<LOCAL>,
    //    and vlax-remove-cmd removes both cleanly.
    let res = eval_str(
        r#"(progn
             (defun _loc_cmd_fn () 515)
             (setq g (vlax-add-cmd "GLOB_CMD" '_loc_cmd_fn "LOC_ALIAS_CMD" 1))
             (setq v1 (c:glob_cmd))
             (setq v2 (c:loc_alias_cmd))
             (setq r (vlax-remove-cmd "GLOB_CMD"))
             (list g v1 v2 r (boundp 'c:glob_cmd) (boundp 'c:loc_alias_cmd)))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(
        res.to_vec().unwrap(),
        vec![
            Value::Str("GLOB_CMD".into()),
            Value::Int(515),
            Value::Int(515),
            Value::T,
            Value::Nil,
            Value::Nil,
        ]
    );
    assert!(eval_str(r#"(vlax-add-cmd "G2" '_loc_cmd_fn 123)"#, &mut env).is_err());
    assert!(eval_str(r#"(vlax-add-cmd "G2" '_loc_cmd_fn "L2" "bad-flag")"#, &mut env).is_err());

    // 2. Common entity properties: LinetypeScale, Lineweight, Thickness, Visible, Normal.
    eval_str(
        r#"(setq ln (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0))))
           (setq vo (vlax-ename->vla-object ln))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(eval_str(r#"(getpropertyvalue ln "LinetypeScale")"#, &mut env).unwrap(), Value::Real(1.0));
    eval_str(r#"(setpropertyvalue ln "LinetypeScale" 2.5)"#, &mut env).unwrap();
    assert_eq!(eval_str(r#"(getpropertyvalue ln "LinetypeScale")"#, &mut env).unwrap(), Value::Real(2.5));

    assert_eq!(eval_str(r#"(getpropertyvalue ln "Lineweight")"#, &mut env).unwrap(), Value::Int(-1));
    eval_str(r#"(setpropertyvalue ln "Lineweight" 35)"#, &mut env).unwrap();
    assert_eq!(eval_str(r#"(getpropertyvalue ln "Lineweight")"#, &mut env).unwrap(), Value::Int(35));

    assert_eq!(eval_str(r#"(getpropertyvalue ln "Thickness")"#, &mut env).unwrap(), Value::Real(0.0));
    eval_str(r#"(setpropertyvalue ln "Thickness" 4.0)"#, &mut env).unwrap();
    assert_eq!(eval_str(r#"(getpropertyvalue ln "Thickness")"#, &mut env).unwrap(), Value::Real(4.0));

    assert_eq!(eval_str(r#"(getpropertyvalue ln "Visible")"#, &mut env).unwrap(), Value::Int(1));
    eval_str(r#"(setpropertyvalue ln "Visible" 0)"#, &mut env).unwrap();
    assert_eq!(eval_str(r#"(getpropertyvalue ln "Visible")"#, &mut env).unwrap(), Value::Int(0));
    eval_str(r#"(vla-put-Visible vo :vlax-true)"#, &mut env).unwrap();
    assert_eq!(eval_str(r#"(getpropertyvalue ln "Visible")"#, &mut env).unwrap(), Value::Int(1));

    assert_eq!(
        eval_str(r#"(getpropertyvalue ln "Normal")"#, &mut env).unwrap().to_vec().unwrap(),
        vec![Value::Real(0.0), Value::Real(0.0), Value::Real(1.0)]
    );
    assert_eq!(
        eval_str(r#"(vlax-property-available-p vo 'LinetypeScale T)"#, &mut env).unwrap(),
        Value::T
    );

    // 3. 4-arg getpropertyvalue and 5-arg setpropertyvalue on LWPOLYLINE "Vertices" collection,
    //    plus expanded vlax-dump-object property/method output.
    eval_str(
        r#"(setq pl (entmakex '((0 . "LWPOLYLINE") (100 . "AcDbEntity") (100 . "AcDbPolyline")
                                (90 . 2) (70 . 0) (38 . 5.0)
                                (10 1.0 2.0) (40 . 0.0) (41 . 0.0) (42 . 0.25)
                                (10 10.0 20.0) (40 . 0.5) (41 . 1.0) (42 . 0.0))))
           (setq pl_vo (vlax-ename->vla-object pl))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(
        eval_str(r#"(getpropertyvalue pl "Vertices" 0 "Position")"#, &mut env).unwrap().to_vec().unwrap(),
        vec![Value::Real(1.0), Value::Real(2.0), Value::Real(5.0)]
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue pl "Vertices" 1 "Position/X")"#, &mut env).unwrap(),
        Value::Real(10.0)
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue pl "Vertices" 0 "Bulge")"#, &mut env).unwrap(),
        Value::Real(0.25)
    );
    eval_str(r#"(setpropertyvalue pl "Vertices" 1 "Position/X" 42.0)"#, &mut env).unwrap();
    eval_str(r#"(setpropertyvalue pl "Vertices" 0 "Bulge" 0.5)"#, &mut env).unwrap();
    eval_str(r#"(setpropertyvalue pl "Vertices" 1 "EndWidth" 3.25)"#, &mut env).unwrap();
    assert_eq!(
        eval_str(r#"(getpropertyvalue pl "Vertices" 1 "Position/X")"#, &mut env).unwrap(),
        Value::Real(42.0)
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue pl "Vertices" 0 "Bulge")"#, &mut env).unwrap(),
        Value::Real(0.5)
    );
    assert_eq!(
        eval_str(r#"(getpropertyvalue pl "Vertices" 1 "EndWidth")"#, &mut env).unwrap(),
        Value::Real(3.25)
    );

    // Capture vlax-dump-object output on LWPOLYLINE to verify specialized properties & methods appear.
    let captured = Arc::new(Mutex::new(String::new()));
    let cap_clone = captured.clone();
    lisp_core::set_output_sink(Some(Box::new(move |s: &str| {
        cap_clone.lock().unwrap().push_str(s);
    })));
    assert_eq!(eval_str("(vlax-dump-object pl_vo T)", &mut env).unwrap(), Value::T);
    lisp_core::set_output_sink(None);
    let dump_text = captured.lock().unwrap().clone();
    assert!(dump_text.contains("Elevation"), "missing Elevation in dump: {dump_text}");
    assert!(dump_text.contains("LinetypeScale"), "missing LinetypeScale in dump: {dump_text}");
    assert!(dump_text.contains("GetBulge"), "missing GetBulge method in dump: {dump_text}");

    // 4. setview returns nil for alists without view definition groups and on Paper Space sheet (CVPORT 1).
    assert_eq!(eval_str(r#"(setview '((0 . "LINE") (8 . "0")))"#, &mut env).unwrap(), Value::Nil);
    eval_str(r#"(setvar "TILEMODE" 0) (setvar "CVPORT" 1)"#, &mut env).unwrap();
    assert_eq!(
        eval_str(
            r#"(setview '((0 . "VIEW") (40 . 50.0) (10 0.0 0.0) (12 0.0 0.0 0.0)))"#,
            &mut env
        )
        .unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str(
            r#"(setview '((0 . "VIEW") (40 . 50.0) (10 0.0 0.0) (12 0.0 0.0 0.0)) 1)"#,
            &mut env
        )
        .unwrap(),
        Value::Nil
    );
}

#[test]
fn autoload_autoarxload_arx_boole_and_boundp_parity() {
    let mut env = make_env();

    // autoload registers lazy C:<cmd> stubs that load the file on first call and invoke the command.
    let tmp = std::env::temp_dir().join(format!(
        "ocs_autoload_test_{}.lsp",
        std::process::id()
    ));
    std::fs::write(&tmp, "(defun c:AUTOTEST () 42)\n").unwrap();
    let escaped = tmp.to_string_lossy().replace('\\', "\\\\");
    assert_eq!(
        eval_str(&format!(r#"(autoload "{escaped}" '("AUTOTEST"))"#), &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(eval_str("(boundp 'c:AUTOTEST)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(c:AUTOTEST)", &mut env).unwrap(), Value::Int(42));
    // Subsequent call runs the loaded definition directly.
    assert_eq!(eval_str("(c:AUTOTEST)", &mut env).unwrap(), Value::Int(42));
    // A file without the command: an error each time, and the stub stays.
    eval_str(&format!(r#"(autoload "{escaped}" '("AUTOMISSING"))"#), &mut env).unwrap();
    for _ in 0..2 {
        let err = eval_str("(c:AUTOMISSING)", &mut env).unwrap_err();
        assert!(err.to_string().contains("did not define"), "{err}");
    }
    let _ = std::fs::remove_file(&tmp);

    // autoarxload errors explicitly because native ARX modules are unsupported.
    let err = eval_str(r#"(autoarxload "sample.arx" '("CMD"))"#, &mut env).unwrap_err();
    assert!(
        err.to_string().contains("not supported in OpenCAD Studio"),
        "unexpected error: {err}"
    );

    // arx rejects arguments.
    assert_eq!(eval_str("(arx)", &mut env).unwrap(), Value::Nil);
    assert!(eval_str("(arx 1)", &mut env).is_err());

    // boole rejects opcodes outside 0..=15.
    assert!(eval_str("(boole -1 5 3)", &mut env).is_err());
    assert!(eval_str("(boole 16 5 3)", &mut env).is_err());

    // boundp accepts symbols, T, nil, and returns nil for non-symbols.
    assert_eq!(eval_str("(boundp nil)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(boundp 'T)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(boundp 123)", &mut env).unwrap(), Value::Nil);

    // command-s rejects PAUSE ("\\").
    assert!(eval_str(r#"(command-s "LINE" pause)"#, &mut env).is_err());
    assert!(eval_str(r#"(command-s "LINE" "\\")"#, &mut env).is_err());

    // defun-q-list-set rejects non-list definitions.
    assert!(eval_str("(defun-q-list-set 'myfn 123)", &mut env).is_err());

    // entmake 0-arg reset returns nil; entlast and exit reject extra args; entget rejects non-list applist.
    assert_eq!(eval_str("(entmake)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(entmake nil)", &mut env).unwrap(), Value::Nil);
    assert!(eval_str("(entlast 1)", &mut env).is_err());
    assert!(eval_str("(exit 1)", &mut env).is_err());
    assert!(eval_str("(quit 1)", &mut env).is_err());
    eval_str(r#"(entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))"#, &mut env).unwrap();
    assert!(eval_str("(entget (entlast) 123)", &mut env).is_err());

    // get* prompt functions and grtext reject invalid arg counts/types.
    assert!(eval_str("(getint 123)", &mut env).is_err());
    assert!(eval_str("(getreal 123)", &mut env).is_err());
    assert!(eval_str("(getkword 123)", &mut env).is_err());
    assert!(eval_str("(getangle 123)", &mut env).is_err());
    assert!(eval_str("(getorient 123)", &mut env).is_err());
    assert!(eval_str("(getdist 123)", &mut env).is_err());
    assert!(eval_str("(getpoint 123)", &mut env).is_err());
    assert!(eval_str("(getcorner '(0 0) 123)", &mut env).is_err());
    assert!(eval_str("(getstring 1.5)", &mut env).is_err());
    assert!(eval_str("(getstring 'spaces \"Text: \")", &mut env).is_ok());
    assert!(eval_str(r#"(grtext "bad" "hi")"#, &mut env).is_err());
    assert!(eval_str("(initget '(1 2))", &mut env).is_err());
    assert_eq!(eval_str(r#"(regapp "")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(regapp "bad*name")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(regapp " leading")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(regapp "trailing ")"#, &mut env).unwrap(), Value::Nil);

    // snvalid validates optional flag is integer (or nil).
    assert_eq!(eval_str(r#"(snvalid "xref|layer" 1)"#, &mut env).unwrap(), Value::T);
    assert_eq!(eval_str(r#"(snvalid "xref|layer" 0)"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(snvalid "xref|layer" nil)"#, &mut env).unwrap(), Value::Nil);
    assert!(eval_str(r#"(snvalid "xref|layer" "bad")"#, &mut env).is_err());
    assert!(eval_str(r#"(snvalid "xref|layer" 1.5)"#, &mut env).is_err());

    // ssnamex and sssetfirst validate pickset arguments.
    assert!(eval_str("(ssnamex nil)", &mut env).is_err());
    assert!(eval_str("(sssetfirst 123)", &mut env).is_err());
    assert!(eval_str(r#"(sssetfirst nil "bad")"#, &mut env).is_err());
    assert_eq!(eval_str("(sssetfirst nil nil)", &mut env).unwrap(), Value::from_slice(&[Value::Nil, Value::Nil]));

    // ver rejects extra arguments; tablet reports explicit unsupported error; write-line requires string.
    assert!(eval_str("(ver 1)", &mut env).is_err());
    assert!(eval_str("(tablet 0)", &mut env).is_err());
    assert!(eval_str("(write-line 123)", &mut env).is_err());
    assert!(eval_str("(write-line nil)", &mut env).is_err());
}

#[test]
fn vl_builtins_parity_validation() {
    let mut env = make_env();

    // 0-arg vl-* builtins reject extra arguments.
    assert!(eval_str("(vl-bt 1)", &mut env).is_err());
    assert!(eval_str("(vl-load-com 1)", &mut env).is_err());
    assert!(eval_str("(vl-load-reactors 1)", &mut env).is_err());
    assert!(eval_str("(vl-version 1)", &mut env).is_err());

    // vl-directory-files validates directories arg is integer or nil, and handles < 0 / > 0.
    assert!(eval_str(r#"(vl-directory-files "." nil "bad")"#, &mut env).is_err());
    assert!(eval_str(r#"(vl-directory-files "." nil 1.5)"#, &mut env).is_err());
    assert!(eval_str(r#"(vl-directory-files "." nil nil)"#, &mut env).is_ok());

    // vl-file-size returns 0 for directories (cross-platform).
    let tmp = std::env::temp_dir();
    let tmp_str = tmp.to_string_lossy().replace('\\', "/");
    assert_eq!(
        eval_str(&format!(r#"(vl-file-size "{tmp_str}")"#), &mut env).unwrap(),
        Value::Int(0)
    );

    // vl-filename-* handle trailing separators and both '/' and '\' consistently cross-platform.
    assert_eq!(eval_str(r#"(vl-filename-base "C:/dir/")"#, &mut env).unwrap(), Value::Str(String::new()));
    assert_eq!(eval_str(r#"(vl-filename-base "/usr/local/")"#, &mut env).unwrap(), Value::Str(String::new()));
    assert_eq!(eval_str(r#"(vl-filename-base "C:\\dir\\part.dwg")"#, &mut env).unwrap(), Value::Str("part".into()));
    assert_eq!(eval_str(r#"(vl-filename-base "/home/user/part.dwg")"#, &mut env).unwrap(), Value::Str("part".into()));

    assert_eq!(eval_str(r#"(vl-filename-directory "C:/dir/")"#, &mut env).unwrap(), Value::Str("C:/dir".into()));
    assert_eq!(eval_str(r#"(vl-filename-directory "/usr/local/")"#, &mut env).unwrap(), Value::Str("/usr/local".into()));
    assert_eq!(eval_str(r#"(vl-filename-directory "/foo.dwg")"#, &mut env).unwrap(), Value::Str("/".into()));
    assert_eq!(eval_str(r#"(vl-filename-directory "/")"#, &mut env).unwrap(), Value::Str("/".into()));
    assert_eq!(eval_str(r#"(vl-filename-directory "C:\\foo.dwg")"#, &mut env).unwrap(), Value::Str("C:\\".into()));
    assert_eq!(eval_str(r#"(vl-filename-directory "C:\\")"#, &mut env).unwrap(), Value::Str("C:\\".into()));
    assert_eq!(eval_str(r#"(vl-filename-directory "C:/")"#, &mut env).unwrap(), Value::Str("C:/".into()));
    assert_eq!(eval_str(r#"(vl-filename-directory "foo.dwg")"#, &mut env).unwrap(), Value::Str(String::new()));

    assert_eq!(eval_str(r#"(vl-filename-extension "C:/dir.v1/")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(vl-filename-extension "/opt/dir.v1/")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(vl-filename-extension "C:\\dir\\part.dwg")"#, &mut env).unwrap(), Value::Str(".dwg".into()));
    assert_eq!(eval_str(r#"(vl-filename-extension "/home/user/.bashrc")"#, &mut env).unwrap(), Value::Nil);
}

#[test]
fn vlax_builtins_parity_validation() {
    let mut env = make_env();

    // vlax-curve-getArea returns nil for unbounded RAY and XLINE entities.
    eval_str(r#"(entmake '((0 . "RAY") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vlax-curve-getArea (entlast))", &mut env).unwrap(), Value::Nil);
    eval_str(r#"(entmake '((0 . "XLINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vlax-curve-getArea (entlast))", &mut env).unwrap(), Value::Nil);

    // vlax-ldata-* accept vla-object/ename dicts and optional private flag.
    eval_str(r#"(entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0)))"#, &mut env).unwrap();
    eval_str("(setq _e (entlast) _obj (vlax-ename->vla-object _e))", &mut env).unwrap();
    assert_eq!(eval_str(r#"(vlax-ldata-put _obj "k1" 42 t)"#, &mut env).unwrap(), Value::Int(42));
    assert_eq!(eval_str(r#"(vlax-ldata-get _e "k1" 0 t)"#, &mut env).unwrap(), Value::Int(42));
    assert_eq!(eval_str(r#"(vlax-ldata-get _obj "missing" 99 t)"#, &mut env).unwrap(), Value::Int(99));
    assert_eq!(
        eval_str(r#"(cdr (assoc "k1" (vlax-ldata-list _obj t)))"#, &mut env).unwrap(),
        Value::Int(42)
    );
    assert_eq!(eval_str(r#"(vlax-ldata-delete _obj "k1" t)"#, &mut env).unwrap(), Value::T);
    assert_eq!(eval_str(r#"(vlax-ldata-get _obj "k1")"#, &mut env).unwrap(), Value::Nil);

    // vlax-read-enabled-p rejects non-object arguments (matching vlax-write-enabled-p).
    assert!(eval_str("(vlax-read-enabled-p 123)", &mut env).is_err());
    assert!(eval_str("(vlax-read-enabled-p nil)", &mut env).is_err());
    assert_eq!(eval_str("(vlax-read-enabled-p _obj)", &mut env).unwrap(), Value::T);
}

#[test]
fn vlr_and_acet_parity_validation() {
    let mut env = make_env();

    // vlr-* constructors and owner/persistence functions validate argument types and arity.
    assert!(eval_str("(vlr-command-reactor nil 123)", &mut env).is_err());
    assert!(eval_str("(vlr-object-reactor 123 nil nil)", &mut env).is_err());
    eval_str("(setq _r (vlr-command-reactor nil nil))", &mut env).unwrap();
    assert!(eval_str("(vlr-owner-remove _r 123)", &mut env).is_err());
    assert!(eval_str("(vlr-pers-release 123)", &mut env).is_err());
    assert!(eval_str("(vlr-pers-list 123)", &mut env).is_err());
    assert!(eval_str("(vlr-pers-list _r _r)", &mut env).is_err());
    assert_eq!(eval_str("(vlr-pers-list _r)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(vlr-pers-list)", &mut env).unwrap(), Value::Nil);

    // acet-str-format collapses escaped %% to literal %.
    assert_eq!(
        eval_str(r#"(acet-str-format "100%% of %1" 50)"#, &mut env).unwrap(),
        Value::Str("100% of 50".into())
    );

    // acet-ui-message validates message, caption, and flags types.
    assert!(eval_str("(acet-ui-message 123)", &mut env).is_err());
    assert!(eval_str(r#"(acet-ui-message "hi" 123)"#, &mut env).is_err());
    assert!(eval_str(r#"(acet-ui-message "hi" "cap" "bad")"#, &mut env).is_err());
    assert!(eval_str(r#"(acet-ui-message "hi" nil 0)"#, &mut env).is_ok());
}

#[test]
fn activex_submodules_parity_validation() {
    let mut env = make_env();

    // activex_color: SetNames and SetColorBookColor require strings.
    eval_str(r#"(setq _col (vla-GetInterfaceObject (vlax-get-acad-object) "AcCmColor"))"#, &mut env).unwrap();
    assert!(eval_str(r#"(vla-SetNames _col 123 "Book")"#, &mut env).is_err());
    assert!(eval_str(r#"(vla-SetNames _col "Red" 123)"#, &mut env).is_err());
    assert!(eval_str(r#"(vla-SetColorBookColor _col 123 "Red")"#, &mut env).is_err());
    assert!(eval_str(r#"(vla-SetColorBookColor _col "Book" 123)"#, &mut env).is_err());
    assert!(eval_str(r#"(vla-SetNames _col "Red" "Book")"#, &mut env).is_ok());
    assert!(eval_str(r#"(vla-SetColorBookColor _col "Book" "Red")"#, &mut env).is_ok());

    // activex_hatch: HatchStyle validates 0..=2.
    eval_str(
        r#"(setq _doc (vla-get-ActiveDocument (vlax-get-acad-object))
                 _ms (vla-get-ModelSpace _doc)
                 _h (vla-AddHatch _ms 1 "SOLID" :vlax-false))"#,
        &mut env,
    )
    .unwrap();
    assert!(eval_str("(vla-put-HatchStyle _h 3)", &mut env).is_err());
    assert!(eval_str("(vla-put-HatchStyle _h -1)", &mut env).is_err());
}

#[test]
fn activex_core_validation_and_reflection() {
    let mut env = make_env();
    eval_str(
        r#"(setq _app (vlax-get-acad-object)
                 _doc (vla-get-ActiveDocument _app)
                 _ms  (vla-get-ModelSpace _doc))"#,
        &mut env,
    )
    .unwrap();

    // Section 1: ActiveLayer rejects non-string/non-layer; Layer.Color requires 1..=255.
    assert!(eval_str("(vla-put-ActiveLayer _doc 123)", &mut env).is_err());
    eval_str(r#"(setq _lay (vla-Add (vla-get-Layers _doc) "Walls"))"#, &mut env).unwrap();
    assert!(eval_str("(vla-put-Color _lay 0)", &mut env).is_err());
    assert!(eval_str("(vla-put-Color _lay 256)", &mut env).is_err());
    assert!(eval_str("(vla-put-Color _lay 1.5)", &mut env).is_err());
    assert!(eval_str("(vla-put-Color _lay 7)", &mut env).is_ok());

    // Section 2: Entity Color (0..=256), positive Radius/Diameter/Height/LinetypeScale/ScaleFactor,
    // and POLYLINE Closed property.
    eval_str(r#"(setq _c (vla-AddCircle _ms '(0.0 0.0 0.0) 5.0))"#, &mut env).unwrap();
    assert!(eval_str("(vla-put-Color _c -1)", &mut env).is_err());
    assert!(eval_str("(vla-put-Color _c 257)", &mut env).is_err());
    assert!(eval_str("(vla-put-Color _c 256)", &mut env).is_ok());
    assert!(eval_str("(vla-put-Radius _c 0.0)", &mut env).is_err());
    assert!(eval_str("(vla-put-Radius _c -2.0)", &mut env).is_err());
    assert!(eval_str("(vla-put-Diameter _c 0.0)", &mut env).is_err());
    assert!(eval_str("(vla-put-LinetypeScale _c 0.0)", &mut env).is_err());
    eval_str(r#"(setq _t (vla-AddText _ms "Hi" '(0.0 0.0 0.0) 2.5))"#, &mut env).unwrap();
    assert!(eval_str("(vla-put-Height _t 0.0)", &mut env).is_err());
    assert!(eval_str("(vla-put-ScaleFactor _t -1.0)", &mut env).is_err());

    eval_str(r#"(setq _pl3 (vla-Add3DPoly _ms '(0.0 0.0 0.0 10.0 0.0 0.0 10.0 10.0 0.0)))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vlax-property-available-p _pl3 'Closed T)", &mut env).unwrap(), Value::T);
    eval_str("(vla-put-Closed _pl3 :vlax-true)", &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-Closed _pl3)", &mut env).unwrap().to_string(), ":vlax-true");

    // Section 3: Document & Space invoke validation.
    assert!(eval_str("(vla-StartUndoMark _doc 1)", &mut env).is_err());
    assert!(eval_str("(vla-EndUndoMark _doc 1)", &mut env).is_err());
    assert!(eval_str("(vla-Regen _doc 2)", &mut env).is_err());
    assert!(eval_str("(vla-Regen _doc 0 1)", &mut env).is_err());
    assert!(eval_str("(vla-Regen _doc 1)", &mut env).is_ok());
    assert!(eval_str(r#"(vla-HandleToObject _doc "1" "2")"#, &mut env).is_err());
    assert!(eval_str("(vla-Add (vla-get-Layers _doc) 123)", &mut env).is_err());
    assert!(eval_str("(vla-AddCircle _ms '(0.0 0.0 0.0) 0.0)", &mut env).is_err());
    assert!(eval_str("(vla-AddArc _ms '(0.0 0.0 0.0) -1.0 0.0 1.0)", &mut env).is_err());
    assert!(eval_str("(vla-AddText _ms 123 '(0.0 0.0 0.0) 2.5)", &mut env).is_err());
    assert!(eval_str(r#"(vla-AddText _ms "ok" '(0.0 0.0 0.0) 0.0)"#, &mut env).is_err());
    assert!(eval_str(r#"(vla-AddMText _ms '(0.0 0.0 0.0) -5.0 "ok")"#, &mut env).is_err());
    assert!(eval_str("(vla-AddMText _ms '(0.0 0.0 0.0) 10.0 123)", &mut env).is_err());
    assert!(eval_str("(vla-InsertBlock _ms '(0.0 0.0 0.0) 123)", &mut env).is_err());
    assert!(eval_str(r#"(vla-InsertBlock _ms '(0.0 0.0 0.0) "B" 0.0 1.0 1.0 0.0)"#, &mut env).is_err());
    assert!(eval_str(r#"(vla-InsertBlock _ms '(0.0 0.0 0.0) "B" 1 1 1 0 99)"#, &mut env).is_err());

    // Section 4: Entity invoke arity & positive ScaleEntity.
    assert!(eval_str("(vla-Update _c 1)", &mut env).is_err());
    assert!(eval_str("(vla-Highlight _c)", &mut env).is_err());
    assert!(eval_str(r#"(vla-Highlight _c "bad")"#, &mut env).is_err());
    assert!(eval_str("(vla-Highlight _c :vlax-true)", &mut env).is_ok());
    assert!(eval_str("(vla-Copy _c 1)", &mut env).is_err());
    assert!(eval_str("(vla-Delete _c 1)", &mut env).is_err());
    assert!(eval_str("(vla-ScaleEntity _c '(0.0 0.0 0.0) 0.0)", &mut env).is_err());
    assert!(eval_str("(vla-ScaleEntity _c '(0.0 0.0 0.0) -2.0)", &mut env).is_err());

    // Section 5: Reflection includes HandleToObject, TrueColor, Utility methods, etc.
    assert_eq!(eval_str("(vlax-method-applicable-p _doc 'HandleToObject)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-method-applicable-p _doc 'ObjectIdToObject)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(vlax-property-available-p _doc 'ActiveLayout T)", &mut env).unwrap(), Value::T);
    assert_eq!(
        eval_str("(vlax-method-applicable-p (vla-get-Utility _doc) 'PolarPoint)", &mut env).unwrap(),
        Value::T
    );
}

#[test]
fn activex_core_added_document_utility_and_geometry() {
    let mut env = make_env();
    eval_str(
        r#"(setq _app  (vlax-get-acad-object)
                 _doc  (vla-get-ActiveDocument _app)
                 _util (vla-get-Utility _doc)
                 _ms   (vla-get-ModelSpace _doc))"#,
        &mut env,
    )
    .unwrap();

    // Document: ActiveLayout, SendCommand, PurgeAll, Save (fails without file path).
    assert_eq!(
        eval_str("(vla-get-Name (vla-get-ActiveLayout _doc))", &mut env).unwrap(),
        Value::Str("Model".into())
    );
    assert!(eval_str(r#"(vla-put-ActiveLayout _doc "Model")"#, &mut env).is_ok());
    assert!(eval_str(r#"(vla-SendCommand _doc "REGEN ")"#, &mut env).is_ok());
    assert!(eval_str("(vla-PurgeAll _doc)", &mut env).is_ok());
    assert!(eval_str("(vla-Save _doc)", &mut env).is_err());

    // Utility: Prompt, PolarPoint, AngleFromXAxis, Distance.
    assert!(eval_str(r#"(vla-Prompt _util "hello\n")"#, &mut env).is_ok());
    assert_eq!(
        eval_str("(vlax-safearray->list (vla-PolarPoint _util '(1.0 2.0 3.0) 0.0 5.0))", &mut env)
            .unwrap()
            .to_string(),
        "(6.0 2.0 3.0)"
    );
    let ang = match eval_str("(vla-AngleFromXAxis _util '(0.0 0.0 0.0) '(0.0 5.0 0.0))", &mut env).unwrap() {
        Value::Real(r) => r,
        other => panic!("expected real, got {other}"),
    };
    assert!((ang - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert_eq!(
        eval_str("(vla-Distance _util '(0.0 0.0 0.0) '(3.0 4.0 0.0))", &mut env).unwrap(),
        Value::Real(5.0)
    );

    // Space Add* + new properties: LINE, ELLIPSE, RAY, XLINE, SOLID, 3DFACE, POLYLINE, SPLINE, ATTDEF, LEADER.
    eval_str(r#"(setq _ln (vla-AddLine _ms '(0.0 0.0 0.0) '(3.0 4.0 0.0)))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-Delta _ln)", &mut env).unwrap().to_string(), "(3.0 4.0 0.0)");
    let ln_ang = match eval_str("(vla-get-Angle _ln)", &mut env).unwrap() {
        Value::Real(r) => r,
        other => panic!("expected real, got {other}"),
    };
    assert!((ln_ang - 4.0_f64.atan2(3.0)).abs() < 1e-9);

    eval_str(r#"(setq _el (vla-AddEllipse _ms '(0.0 0.0 0.0) '(10.0 0.0 0.0) 0.5))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-RadiusRatio _el)", &mut env).unwrap(), Value::Real(0.5));
    eval_str("(vla-put-RadiusRatio _el 0.25)", &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-RadiusRatio _el)", &mut env).unwrap(), Value::Real(0.25));
    assert!(eval_str("(vla-put-RadiusRatio _el 1.5)", &mut env).is_err());

    eval_str(r#"(setq _ray (vla-AddRay _ms '(1.0 2.0 0.0) '(4.0 2.0 0.0)))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-DirectionVector _ray)", &mut env).unwrap().to_string(), "(1.0 0.0 0.0)");
    assert_eq!(eval_str("(vla-get-SecondPoint _ray)", &mut env).unwrap().to_string(), "(2.0 2.0 0.0)");
    eval_str("(vla-put-SecondPoint _ray '(1.0 10.0 0.0))", &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-DirectionVector _ray)", &mut env).unwrap().to_string(), "(0.0 1.0 0.0)");

    assert!(eval_str("(vla-AddXline _ms '(0.0 0.0 0.0) '(1.0 1.0 0.0))", &mut env).is_ok());
    assert!(eval_str("(vla-AddSolid _ms '(0 0 0) '(1 0 0) '(0 1 0) '(1 1 0))", &mut env).is_ok());
    assert!(eval_str("(vla-Add3DFace _ms '(0 0 0) '(1 0 0) '(1 1 0))", &mut env).is_ok());
    assert!(eval_str("(vla-AddPolyline _ms '(0.0 0.0 0.0 5.0 0.0 0.0 5.0 5.0 0.0))", &mut env).is_ok());

    eval_str(r#"(setq _sp (vla-AddSpline _ms '(0.0 0.0 0.0 5.0 5.0 0.0 10.0 0.0 0.0) '(1.0 0.0 0.0) '(1.0 0.0 0.0)))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-Degree _sp)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(vla-get-NumberOfFitPoints _sp)", &mut env).unwrap(), Value::Int(3));
    assert_eq!(eval_str("(vla-get-Closed _sp)", &mut env).unwrap().to_string(), ":vlax-false");

    assert!(eval_str(r#"(vla-AddAttribute _ms 2.5 0 "Enter tag:" '(0 0 0) "TAG1" "VAL1")"#, &mut env).is_ok());
    assert!(eval_str("(vla-AddLeader _ms '(0.0 0.0 0.0 5.0 5.0 0.0) nil 2)", &mut env).is_ok());

    // Entity methods: ArrayRectangular, ArrayPolar, Rotate3D, Mirror3D, Offset, IntersectWith.
    eval_str(r#"(setq _l1 (vla-AddLine _ms '(0.0 0.0 0.0) '(10.0 0.0 0.0)))"#, &mut env).unwrap();
    assert_eq!(
        eval_str("(length (vlax-safearray->list (vla-ArrayRectangular _l1 2 3 1 5.0 10.0 0.0)))", &mut env).unwrap(),
        Value::Int(5)
    );
    assert_eq!(
        eval_str("(length (vlax-safearray->list (vla-ArrayPolar _l1 4 6.283185307179586 '(0.0 0.0 0.0))))", &mut env).unwrap(),
        Value::Int(3)
    );
    let as_real = |v: &Value| match v {
        Value::Real(r) => *r,
        Value::Int(i) => *i as f64,
        other => panic!("expected number, got {other}"),
    };
    eval_str("(vla-Rotate3D _l1 '(0.0 0.0 0.0) '(0.0 0.0 1.0) 1.5707963267948966)", &mut env).unwrap();
    let ep = eval_str("(vla-get-EndPoint _l1)", &mut env).unwrap().to_vec().unwrap();
    assert!(as_real(&ep[0]).abs() < 1e-6);
    assert!((as_real(&ep[1]) - 10.0).abs() < 1e-6);

    eval_str(r#"(setq _m3 (vla-Mirror3D _l1 '(5.0 0.0 0.0) '(5.0 1.0 0.0) '(5.0 0.0 1.0)))"#, &mut env).unwrap();
    let mp = eval_str("(vla-get-StartPoint _m3)", &mut env).unwrap().to_vec().unwrap();
    assert!((as_real(&mp[0]) - 10.0).abs() < 1e-6);

    // Offset LINE & CIRCLE
    eval_str(r#"(setq _lo (vla-AddLine _ms '(0.0 0.0 0.0) '(10.0 0.0 0.0)))"#, &mut env).unwrap();
    eval_str(r#"(setq _off (car (vlax-safearray->list (vla-Offset _lo 2.0))))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-StartPoint _off)", &mut env).unwrap().to_string(), "(0.0 -2.0 0.0)");

    eval_str(r#"(setq _ci (vla-AddCircle _ms '(0.0 0.0 0.0) 5.0))"#, &mut env).unwrap();
    eval_str(r#"(setq _cio (car (vlax-safearray->list (vla-Offset _ci 3.0))))"#, &mut env).unwrap();
    assert_eq!(eval_str("(vla-get-Radius _cio)", &mut env).unwrap(), Value::Real(8.0));

    // IntersectWith: LINE-LINE (crossing & extended) and LINE-CIRCLE.
    eval_str(r#"(setq _lx (vla-AddLine _ms '(0.0 0.0 0.0) '(10.0 0.0 0.0))
                      _ly (vla-AddLine _ms '(5.0 -5.0 0.0) '(5.0 5.0 0.0))
                      _ls (vla-AddLine _ms '(5.0 2.0 0.0) '(5.0 6.0 0.0)))"#, &mut env).unwrap();
    assert_eq!(
        eval_str("(vlax-safearray->list (vla-IntersectWith _lx _ly 0))", &mut env).unwrap().to_string(),
        "(5.0 0.0 0.0)"
    );
    assert_eq!(
        eval_str("(vlax-safearray->list (vla-IntersectWith _lx _ls 0))", &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str("(vlax-safearray->list (vla-IntersectWith _lx _ls 2))", &mut env).unwrap().to_string(),
        "(5.0 0.0 0.0)"
    );
    let lc = eval_str("(vlax-safearray->list (vla-IntersectWith _lx _ci 1))", &mut env).unwrap().to_vec().unwrap();
    assert_eq!(lc.len(), 6);

    // Veteran audit regressions:
    // 1. AddAttribute rejects out-of-range mode flags.
    assert!(eval_str(r#"(vla-AddAttribute _ms 2.5 -1 "P" '(0 0 0) "T" "V")"#, &mut env).is_err());
    assert!(eval_str(r#"(vla-AddAttribute _ms 2.5 64 "P" '(0 0 0) "T" "V")"#, &mut env).is_err());
    // 2. ArrayRectangular / ArrayPolar reject excessive copy counts.
    assert!(eval_str("(vla-ArrayRectangular _lx 1000 1000 1 1.0 1.0 0.0)", &mut env).is_err());
    assert!(eval_str("(vla-ArrayPolar _lx 200000 6.283185307 '(0.0 0.0 0.0))", &mut env).is_err());
    // 3. IntersectWith rejects released VLA objects.
    eval_str(r#"(setq _tmp (vla-AddLine _ms '(0 0 0) '(1 1 0))) (vlax-release-object _tmp)"#, &mut env).unwrap();
    assert!(eval_str("(vla-IntersectWith _lx _tmp 0)", &mut env).is_err());
    // 4. IntersectWith on open LWPOLYLINE does not extend interior segments.
    eval_str(
        r#"(setq _pl (vla-AddLightWeightPolyline _ms '(0.0 0.0 10.0 0.0 10.0 10.0 20.0 10.0))
                 _probe (vla-AddLine _ms '(9.0 15.0 0.0) '(11.0 15.0 0.0)))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(
        eval_str("(vlax-safearray->list (vla-IntersectWith _pl _probe 1))", &mut env).unwrap(),
        Value::Nil
    );
}

#[test]
fn activex_geometry_follows_direction_height_and_plane() {
    let mut env = make_env();
    let real = |code: &str, env: &mut _| match eval_str(code, env).unwrap() {
        Value::Real(r) => r,
        other => panic!("{code}: {other}"),
    };
    eval_str("(setq _ms (vla-get-ModelSpace (vla-get-ActiveDocument (vlax-get-acad-object))))", &mut env).unwrap();

    // A positive distance goes to the right: a counterclockwise square gets larger.
    eval_str(
        r#"(setq _sq (vla-AddLightWeightPolyline _ms '(0.0 0.0 10.0 0.0 10.0 10.0 0.0 10.0)))
           (vla-put-Closed _sq :vlax-true)
           (setq _big (car (vlax-safearray->list (vla-Offset _sq 1.0)))
                 _small (car (vlax-safearray->list (vla-Offset _sq -1.0))))"#,
        &mut env,
    )
    .unwrap();
    assert!((real("(vla-get-Area _big)", &mut env) - 144.0).abs() < 1e-9);
    assert!((real("(vla-get-Area _small)", &mut env) - 64.0).abs() < 1e-9);
    assert!(eval_str("(vla-Offset _sq -6.0)", &mut env).is_err(), "nothing is left of the square");

    // The angle of an ellipse is seen from its center, the parameter is not.
    eval_str("(setq _el (vla-AddEllipse _ms '(0.0 0.0 0.0) '(10.0 0.0 0.0) 0.5))", &mut env).unwrap();
    assert!((real("(vla-get-EndAngle _el)", &mut env) - std::f64::consts::TAU).abs() < 1e-9);
    eval_str("(vla-put-EndAngle _el (/ pi 4.0))", &mut env).unwrap();
    assert!((real("(vla-get-EndAngle _el)", &mut env) - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
    assert!((real("(vla-get-EndParameter _el)", &mut env) - 2.0_f64.atan()).abs() < 1e-9);

    // Lines that pass over each other do not meet.
    eval_str(
        r#"(setq _a (vla-AddLine _ms '(0.0 0.0 0.0) '(10.0 0.0 0.0))
                 _b (vla-AddLine _ms '(5.0 -5.0 3.0) '(5.0 5.0 3.0)))"#,
        &mut env,
    )
    .unwrap();
    assert_eq!(eval_str("(vlax-safearray->list (vla-IntersectWith _a _b 0))", &mut env).unwrap(), Value::Nil);

    // Planar OCS entities turn out of their plane via group 210, preserving radius;
    // unsupported entities (like HATCH) are still refused cleanly.
    eval_str("(setq _c (vla-AddCircle _ms '(5.0 0.0 0.0) 2.0))", &mut env).unwrap();
    eval_str("(vla-Rotate3D _c '(0.0 0.0 0.0) '(0.0 0.0 1.0) pi)", &mut env).unwrap();
    assert!((real("(vla-get-Radius _c)", &mut env) - 2.0).abs() < 1e-9);
    // Rotate circle 90 deg about Y axis: normal (0,0,1) -> (1,0,0), radius stays 2.0.
    eval_str("(vla-Rotate3D _c '(0.0 0.0 0.0) '(0.0 1.0 0.0) (/ pi 2.0))", &mut env).unwrap();
    assert!((real("(vla-get-Radius _c)", &mut env) - 2.0).abs() < 1e-9);
    assert!((real("(car (vla-get-Normal _c))", &mut env) - 1.0).abs() < 1e-9);
    assert!(real("(caddr (vla-get-Normal _c))", &mut env).abs() < 1e-9);
    // Rotating an already-tilted circle 90 deg about Z must also rotate its normal (1,0,0) -> (0,1,0).
    eval_str("(vla-Rotate3D _c '(0.0 0.0 0.0) '(0.0 0.0 1.0) (/ pi 2.0))", &mut env).unwrap();
    assert!(real("(car (vla-get-Normal _c))", &mut env).abs() < 1e-9);
    assert!((real("(cadr (vla-get-Normal _c))", &mut env) - 1.0).abs() < 1e-9);

    // Mirror3D across Z=0 plane flips normal (0,0,1) -> (0,0,-1) and keeps radius.
    eval_str("(setq _c2 (vla-AddCircle _ms '(3.0 4.0 2.0) 5.0))", &mut env).unwrap();
    eval_str("(setq _c2m (vla-Mirror3D _c2 '(0.0 0.0 0.0) '(1.0 0.0 0.0) '(0.0 1.0 0.0)))", &mut env).unwrap();
    assert!((real("(vla-get-Radius _c2m)", &mut env) - 5.0).abs() < 1e-9);
    assert!((real("(caddr (vla-get-Normal _c2m))", &mut env) + 1.0).abs() < 1e-9);

    // Unsupported planar entity (HATCH) still refuses out-of-plane Rotate3D/Mirror3D.
    eval_str(r#"(setq _ht (vla-AddHatch _ms 1 "SOLID" :vlax-false))"#, &mut env).unwrap();
    assert!(eval_str("(vla-Rotate3D _ht '(0.0 0.0 0.0) '(0.0 1.0 0.0) 0.5)", &mut env).is_err());
    assert!(eval_str("(vla-Mirror3D _ht '(0.0 0.0 0.0) '(1.0 0.0 1.0) '(0.0 1.0 0.0))", &mut env).is_err());

    eval_str("(vla-Rotate3D _a '(0.0 0.0 0.0) '(0.0 1.0 0.0) (/ pi -2.0))", &mut env).unwrap();
    assert!((real("(caddr (vla-get-EndPoint _a))", &mut env) - 10.0).abs() < 1e-9);
}

#[test]
fn activex_bulged_polyline_offset_and_3d_ocs_transforms() {
    let mut env = make_env();
    let real = |code: &str, env: &mut _| match eval_str(code, env).unwrap() {
        Value::Real(r) => r,
        Value::Int(i) => i as f64,
        other => panic!("expected number from {code}, got {other}"),
    };
    eval_str("(setq _ms (vla-get-ModelSpace (vla-get-ActiveDocument (vlax-get-acad-object))))", &mut env).unwrap();

    // 1. Closed CCW stadium (two straight sides of length 10 + two semicircles of radius 5, bulge = 1.0).
    // Original area = 10*10 + pi*5^2. Outward offset +1 => R=6, area = 10*12 + pi*6^2.
    // Inward offset -1 => R=4, area = 10*8 + pi*4^2.
    eval_str(
        r#"(setq _stad (vla-AddLightWeightPolyline _ms '(0.0 0.0 10.0 0.0 10.0 10.0 0.0 10.0)))
           (vla-put-Closed _stad :vlax-true)
           (vla-SetBulge _stad 1 1.0)
           (vla-SetBulge _stad 3 1.0)
           (setq _stad_out (car (vlax-safearray->list (vla-Offset _stad 1.0)))
                 _stad_in  (car (vlax-safearray->list (vla-Offset _stad -1.0))))"#,
        &mut env,
    )
    .unwrap();
    let expected_out = 10.0 * 12.0 + std::f64::consts::PI * 36.0;
    let expected_in = 10.0 * 8.0 + std::f64::consts::PI * 16.0;
    assert!((real("(vla-get-Area _stad_out)", &mut env) - expected_out).abs() < 1e-6);
    assert!((real("(vla-get-Area _stad_in)", &mut env) - expected_in).abs() < 1e-6);
    assert!((real("(vla-GetBulge _stad_out 1)", &mut env) - 1.0).abs() < 1e-6);
    assert!((real("(vla-GetBulge _stad_in 3)", &mut env) - 1.0).abs() < 1e-6);
    // Collapsing the radius (<= 0) is rejected cleanly.
    assert!(eval_str("(vla-Offset _stad -5.0)", &mut env).is_err());

    // 2. Open polyline with line + 90-deg CCW arc (bulge = tan(pi/8)) + line.
    eval_str(
        r#"(setq _arcpl (vla-AddLightWeightPolyline _ms '(0.0 0.0 10.0 0.0 15.0 5.0 15.0 15.0)))
           (vla-SetBulge _arcpl 1 0.41421356237309503)
           (setq _arcpl_out (car (vlax-safearray->list (vla-Offset _arcpl 2.0))))"#,
        &mut env,
    )
    .unwrap();
    // Start of line 0 shifts right (down) by 2 to (0, -2); end of line 2 shifts right (+X) by 2 to (17, 15).
    assert!((real("(cadr (vla-get-StartPoint _arcpl_out))", &mut env) + 2.0).abs() < 1e-6);
    assert!((real("(car (vla-get-EndPoint _arcpl_out))", &mut env) - 17.0).abs() < 1e-6);
    assert!((real("(vla-GetBulge _arcpl_out 1)", &mut env) - 0.41421356237309503).abs() < 1e-6);

    // 3. Out-of-plane Rotate3D on LWPOLYLINE (90 deg about X axis: normal (0,0,1) -> (0,-1,0)).
    eval_str(
        r#"(setq _pl (vla-AddLightWeightPolyline _ms '(0.0 0.0 10.0 0.0 10.0 5.0)))
           (vla-Rotate3D _pl '(0.0 0.0 0.0) '(1.0 0.0 0.0) (/ pi 2.0))"#,
        &mut env,
    )
    .unwrap();
    assert!((real("(cadr (vla-get-Normal _pl))", &mut env) + 1.0).abs() < 1e-9);
    assert!(real("(caddr (vla-get-Normal _pl))", &mut env).abs() < 1e-9);

    // 4. Out-of-plane Mirror3D on ARC across Z=0 plane: normal -> (0,0,-1), arc length preserved.
    eval_str(
        r#"(setq _arc (vla-AddArc _ms '(0.0 0.0 3.0) 4.0 0.0 (/ pi 2.0)))
           (setq _arcm (vla-Mirror3D _arc '(0.0 0.0 0.0) '(1.0 0.0 0.0) '(0.0 1.0 0.0)))"#,
        &mut env,
    )
    .unwrap();
    assert!((real("(vla-get-Radius _arcm)", &mut env) - 4.0).abs() < 1e-9);
    assert!((real("(caddr (vla-get-Normal _arcm))", &mut env) + 1.0).abs() < 1e-9);
    assert!((real("(vla-get-TotalAngle _arcm)", &mut env) - std::f64::consts::FRAC_PI_2).abs() < 1e-9);

    // A polygon mesh has its points in space, with no plane to turn by.
    eval_str(
        r#"(setq _mesh (entmakex '((0 . "POLYLINE") (66 . 1) (10 0.0 0.0 0.0) (70 . 16) (71 . 2) (72 . 2))))
           (foreach p '((0.0 0.0 0.0) (4.0 0.0 1.0) (0.0 4.0 2.0) (4.0 4.0 3.0))
             (entmake (list '(0 . "VERTEX") (cons 10 p) '(70 . 64))))
           (entmake '((0 . "SEQEND")))
           (vla-Rotate3D (vlax-ename->vla-object _mesh) '(0.0 0.0 0.0) '(1.0 0.0 0.0) (/ pi 2.0))
           (setq _corner (cdr (assoc 10 (entget (entnext (entnext (entnext (entnext _mesh))))))))"#,
        &mut env,
    )
    .unwrap();
    for (axis, want) in [("car", 4.0), ("cadr", -3.0), ("caddr", 4.0)] {
        assert!((real(&format!("({axis} _corner)"), &mut env) - want).abs() < 1e-9, "{axis}");
    }

    // 5. Out-of-plane Rotate3D on ELLIPSE (90 deg about X axis: normal -> (0,-1,0), major axis unchanged along X).
    eval_str(
        r#"(setq _el3 (vla-AddEllipse _ms '(0.0 0.0 0.0) '(10.0 0.0 0.0) 0.5))
           (vla-Rotate3D _el3 '(0.0 0.0 0.0) '(1.0 0.0 0.0) (/ pi 2.0))"#,
        &mut env,
    )
    .unwrap();
    assert!((real("(cadr (vla-get-Normal _el3))", &mut env) + 1.0).abs() < 1e-9);
    assert!((real("(car (vla-get-MajorAxis _el3))", &mut env) - 10.0).abs() < 1e-9);
}

#[test]
fn missing_standard_builtins_and_acet_utilities() {
    let mut env = make_env();

    // SafeArray bounds: 1-D and 2-D, plus out-of-range dimension errors.
    eval_str("(setq _sa1 (vlax-make-safearray vlax-vbDouble '(2 . 5)))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-safearray-get-l-bound _sa1 1)", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(vlax-safearray-get-u-bound _sa1 1)", &mut env).unwrap(), Value::Int(5));
    assert!(eval_str("(vlax-safearray-get-l-bound _sa1 0)", &mut env).is_err());
    assert!(eval_str("(vlax-safearray-get-u-bound _sa1 2)", &mut env).is_err());
    eval_str("(setq _sa2 (vlax-make-safearray vlax-vbLong '(0 . 1) '(10 . 12)))", &mut env).unwrap();
    assert_eq!(eval_str("(vlax-safearray-get-l-bound _sa2 2)", &mut env).unwrap(), Value::Int(10));
    assert_eq!(eval_str("(vlax-safearray-get-u-bound _sa2 2)", &mut env).unwrap(), Value::Int(12));

    // Product keys, vl-bt-off, vl-get-resource, *push/pop-error-using-command*, initcommandversion.
    assert!(matches!(eval_str("(vlax-product-key)", &mut env).unwrap(), Value::Str(s) if s.contains("OpenCADStudio")));
    assert!(matches!(eval_str("(vlax-machine-product-key)", &mut env).unwrap(), Value::Str(s) if s.contains("OpenCADStudio")));
    assert!(matches!(eval_str("(vlax-user-product-key)", &mut env).unwrap(), Value::Str(s) if s.contains("OpenCADStudio")));
    assert_eq!(eval_str("(vl-bt-off)", &mut env).unwrap(), Value::Nil);
    assert!(eval_str("(vl-bt-off 1)", &mut env).is_err());
    assert_eq!(eval_str(r#"(vl-get-resource "missing.txt")"#, &mut env).unwrap(), Value::Nil);
    assert!(eval_str("(vl-get-resource 123)", &mut env).is_err());
    assert_eq!(eval_str("(*push-error-using-command*)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(*pop-error-using-command*)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(initcommandversion)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(initcommandversion 2)", &mut env).unwrap(), Value::T);
    assert!(eval_str("(initcommandversion 3)", &mut env).is_err());

    // acet-str-* utilities.
    assert_eq!(
        eval_str(r#"(acet-str-replace "foo" "bar" "Foo foo FOO" T)"#, &mut env).unwrap(),
        Value::Str("bar bar bar".into())
    );
    assert_eq!(
        eval_str(r#"(acet-str-replace "a" "X" "banana" nil nil 2)"#, &mut env).unwrap(),
        Value::Str("bXnXna".into())
    );
    assert_eq!(
        eval_str(r#"(acet-str-to-list "," "a,b,c")"#, &mut env).unwrap().to_string(),
        r#"("a" "b" "c")"#
    );
    assert_eq!(eval_str(r#"(acet-str-to-list "," "")"#, &mut env).unwrap(), Value::Nil);
    // A count of 0 is all of them; reg-exp T evaluates POSIX-BRE / Emacs-style regexes.
    assert_eq!(
        eval_str(r#"(acet-str-replace "a" "X" "banana" nil nil 0)"#, &mut env).unwrap(),
        Value::Str("bXnXnX".into())
    );
    assert_eq!(
        eval_str(r#"(acet-str-replace "a." "X" "banana" nil T)"#, &mut env).unwrap(),
        Value::Str("bXXa".into())
    );
    assert_eq!(
        eval_str(r#"(acet-str-lr-trim " []" " [hello] ")"#, &mut env).unwrap(),
        Value::Str("hello".into())
    );
    assert_eq!(
        eval_str(r#"(acet-str-space-trim "  hi \t\n")"#, &mut env).unwrap(),
        Value::Str("hi".into())
    );

    // acet-list-* utilities.
    assert_eq!(
        eval_str("(acet-list-remove-duplicates '(1 2 1 3 2))", &mut env).unwrap().to_string(),
        "(1 2 3)"
    );
    assert_eq!(
        eval_str("(acet-list-remove-duplicates '(1.0 1.001 2.0) 0.01)", &mut env).unwrap().to_string(),
        "(1.0 2.0)"
    );
    assert_eq!(
        eval_str("(acet-list-remove-nth 1 '(a b c))", &mut env).unwrap().to_string(),
        "(A C)"
    );
    assert_eq!(
        eval_str("(acet-list-put-nth 'x '(a b c) 1)", &mut env).unwrap().to_string(),
        "(A X C)"
    );
    assert_eq!(
        eval_str("(acet-list-m-assoc 10 '((10 0 0) (40 . 5) (10 1 2)))", &mut env).unwrap().to_string(),
        "((10 0 0) (10 1 2))"
    );
    assert_eq!(
        eval_str("(acet-list-assoc-put '(8 . \"W\") '((0 . \"LINE\") (8 . \"0\")))", &mut env).unwrap().to_string(),
        r#"((0 . "LINE") (8 . "W"))"#
    );
    assert_eq!(
        eval_str("(acet-list-assoc-remove 62 '((0 . \"LINE\") (62 . 1) (8 . \"0\")))", &mut env).unwrap().to_string(),
        r#"((0 . "LINE") (8 . "0"))"#
    );

    // acet-geom-* utilities.
    assert_eq!(eval_str("(acet-geom-midpoint '(0 0 0) '(10 4 2))", &mut env).unwrap().to_string(), "(5.0 2.0 1.0)");
    assert_eq!(eval_str("(acet-geom-vector-add '(1 2) '(3 4))", &mut env).unwrap().to_string(), "(4.0 6.0)");
    assert_eq!(eval_str("(acet-geom-vector-scale '(2 3) 2.0)", &mut env).unwrap().to_string(), "(4.0 6.0 0.0)");
    assert_eq!(eval_str("(acet-geom-mid-point '(0 0) '(10 4 2))", &mut env).unwrap().to_string(), "(5.0 2.0)");
    assert_eq!(eval_str("(acet-geom-vector-scale '(2 3 4) 2.0)", &mut env).unwrap().to_string(), "(4.0 6.0 8.0)");
    assert_eq!(eval_str("(acet-geom-delta-vector '(1 2 3) '(4 6 9))", &mut env).unwrap().to_string(), "(3.0 4.0 6.0)");
    assert_eq!(eval_str("(acet-geom-unit-vector '(0 0 0) '(3 4 0))", &mut env).unwrap().to_string(), "(0.6 0.8 0.0)");
    assert_eq!(eval_str("(acet-geom-cross-product '(1 0 0) '(0 1 0))", &mut env).unwrap().to_string(), "(0.0 0.0 1.0)");
    assert_eq!(eval_str("(acet-geom-z-axis)", &mut env).unwrap().to_string(), "(0.0 0.0 1.0)");
    assert_eq!(
        eval_str("(acet-geom-list-extents '((0 5) (10 -2) (3 8)))", &mut env).unwrap().to_string(),
        "((0.0 -2.0) (10.0 8.0))"
    );
    assert_eq!(
        eval_str("(acet-geom-point-inside '(5 5) '((0 0) (10 0) (10 10) (0 10)) 0.001)", &mut env).unwrap(),
        Value::T
    );
    assert_eq!(
        eval_str("(acet-geom-point-inside '(15 5) '((0 0) (10 0) (10 10) (0 10)) 0.001)", &mut env).unwrap(),
        Value::Nil
    );

    // Scripts give a length beyond the outline here: it does not widen it.
    assert_eq!(
        eval_str("(acet-geom-point-inside '(15 5) '((0 0) (10 0) (10 10) (0 10)) 1000.0)", &mut env).unwrap(),
        Value::Nil
    );
    assert_eq!(
        eval_str("(acet-geom-list-extents '((0 5 1) (10 -2)))", &mut env).unwrap().to_string(),
        "((0.0 -2.0) (10.0 5.0))"
    );

    // acet-file-backup copies beside the file, and its partner takes the copy away.
    let dir = std::env::temp_dir().join(format!("acet-backup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.txt");
    let copy = dir.join("notes.txt_bak");
    std::fs::write(&file, "kept").unwrap();
    let path = file.to_string_lossy().replace('\\', "/");
    assert_eq!(eval_str(&format!("(acet-file-backup \"{path}\")"), &mut env).unwrap(), Value::Nil);
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "kept");
    eval_str("(acet-file-backup-delete)", &mut env).unwrap();
    assert!(!copy.exists() && file.exists());
    let mut read_only = std::fs::metadata(&file).unwrap().permissions();
    read_only.set_readonly(true);
    std::fs::set_permissions(&file, read_only).unwrap();
    assert_eq!(eval_str(&format!("(acet-file-remove \"{path}\")"), &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(&format!("(acet-file-remove \"{path}\" T)"), &mut env).unwrap(), Value::T);
    assert!(!file.exists());
    std::fs::remove_dir_all(&dir).unwrap();

    // acet-ss-to-list / acet-list-to-ss, acet-ui-progress / status, acet-file-cwd.
    eval_str(r#"(entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0)))
                (setq _e1 (entlast))
                (entmake '((0 . "CIRCLE") (10 0.0 0.0 0.0) (40 . 2.0)))
                (setq _e2 (entlast))"#, &mut env).unwrap();
    eval_str("(setq _ss (acet-list-to-ss (list _e1 _e2)))", &mut env).unwrap();
    assert_eq!(eval_str("(sslength _ss)", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(length (acet-ss-to-list _ss))", &mut env).unwrap(), Value::Int(2));
    assert_eq!(eval_str("(acet-ss-to-list nil)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(acet-list-to-ss nil)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(acet-ui-progress "Working" 10)"#, &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(acet-ui-progress 5)", &mut env).unwrap(), Value::T);
    assert_eq!(eval_str("(acet-ui-progress)", &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str(r#"(acet-ui-status "Ready" "Title")"#, &mut env).unwrap(), Value::Nil);
    assert_eq!(eval_str("(acet-ui-status)", &mut env).unwrap(), Value::Nil);
    assert!(matches!(eval_str("(acet-file-cwd)", &mut env).unwrap(), Value::Str(s) if !s.is_empty()));
}
