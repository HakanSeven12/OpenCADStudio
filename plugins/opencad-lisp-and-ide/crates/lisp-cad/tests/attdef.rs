use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, get_entity_bbox, DxfValue, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn attribute_definition_properties() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    run(r#"(setq o (vlax-ename->vla-object (entmakex
        '((0 . "ATTDEF") (8 . "0") (10 1.0 2.0 0.0) (40 . 2.5) (1 . "v") (2 . "TAG") (3 . "Ask") (70 . 0) (72 . 0) (74 . 0)))))"#)
        .unwrap();
    for (code, want) in [
        ("(vla-get-ObjectName o)", "\"AcDbAttributeDefinition\""),
        ("(list (vla-get-TagString o) (vla-get-PromptString o) (vla-get-TextString o))", "(\"TAG\" \"Ask\" \"v\")"),
        ("(= :vlax-false (vla-get-LockPosition o))", "T"),
        ("(progn (vla-put-LockPosition o :vlax-true) (= :vlax-true (vla-get-LockPosition o)))", "T"),
        ("(progn (vla-put-Preset o :vlax-true) (vla-put-Constant o :vlax-true) (vla-put-Constant o :vlax-false) (cdr (assoc 70 (entget (vlax-vla-object->ename o)))))", "8"),
        // The text starts at its insertion point when it gets its first justification.
        ("(progn (vla-put-Alignment o 10) (list (vla-get-Alignment o) (equal (vla-get-TextAlignmentPoint o) '(1.0 2.0 0.0))))", "(10 T)"),
        ("(progn (vla-put-Layer o \"A\") (vla-get-Layer o))", "\"A\""),
        ("(vlax-property-available-p o 'LockPosition T)", "T"),
        ("(vlax-property-available-p o 'Radius)", "nil"),
    ] {
        assert_eq!(run(code).unwrap_or_else(|e| panic!("{code}: {e}")), want, "{code}");
    }
    for bad in [
        r#"(vla-put-TagString o "A B")"#,
        r#"(vla-put-Height o 0)"#,
        r#"(vla-put-Alignment o 15)"#,
        r#"(vla-put-StyleName o "NONE")"#,
    ] {
        assert!(run(bad).is_err(), "{bad}");
    }
}

#[test]
fn left_text_is_where_its_insertion_point_is() {
    let text = |etype: &str, h: i64| {
        get_entity_bbox(&[
            (0, DxfValue::Str(etype.into())),
            (10, DxfValue::Point([5.0, 6.0, 0.0])),
            (40, DxfValue::Real(2.5)),
            (72, DxfValue::Int(h)),
            (if etype == "TEXT" { 74 } else { 73 }, DxfValue::Int(8)),
            (11, DxfValue::Point([0.0, 0.0, 0.0])),
        ])
    };
    for etype in ["TEXT", "ATTRIB", "ATTDEF"] {
        assert_eq!(text(etype, 0), Some([5.0, 6.0, 5.0, 6.0]), "{etype}");
        assert_eq!(text(etype, 1), Some([0.0, 0.0, 5.0, 6.0]), "{etype}");
    }
}
