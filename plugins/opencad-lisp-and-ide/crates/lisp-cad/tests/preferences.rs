use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn drafting_preferences_start_at_the_defaults_and_keep_what_is_set() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());
    run(r#"(setq app (vla-get-Application (vlax-ename->vla-object (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))))
             d (vla-get-Drafting (vla-get-Preferences app)))"#)
        .unwrap();
    for (code, want) in [
        ("(vla-get-ObjectName d)", "\"IAcadPreferencesDrafting\""),
        ("(vla-get-ObjectName (vla-get-Preferences app))", "\"IAcadPreferences\""),
        ("(list (vla-get-AutoSnapMarkerColor d) (vla-get-AutoSnapMarkerSize d) (vla-get-AutoSnapApertureSize d))", "(2 5 10)"),
        ("(list (= :vlax-true (vla-get-AutoSnapMarker d)) (= :vlax-false (vla-get-AutoSnapAperture d)))", "(T T)"),
        ("(progn (vla-put-AutoSnapMarkerSize d 9) (vla-put-AutoSnapMagnet d :vlax-false) (list (vla-get-AutoSnapMarkerSize d) (vla-get-AutoSnapMagnet d)))", "(9 :vlax-false)"),
        ("(vlax-property-available-p d 'AutoSnapMarkerColor T)", "T"),
        ("(vlax-property-available-p app 'Preferences)", "T"),
        ("(vlax-property-available-p d 'Radius)", "nil"),
    ] {
        assert_eq!(run(code).unwrap_or_else(|e| panic!("{code}: {e}")), want, "{code}");
    }
    for bad in [
        "(vla-put-AutoSnapMarkerSize d 0)",
        "(vla-put-AutoSnapMarker d 1)",
        "(vla-get-Radius d)",
    ] {
        assert!(run(bad).is_err(), "{bad}");
    }
}
