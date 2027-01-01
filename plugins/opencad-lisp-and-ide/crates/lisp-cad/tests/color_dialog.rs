use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, DialogResponse, DialogValue, MockCadBridge};
use lisp_core::eval_str;

fn answer(mock: &Mutex<MockCadBridge>, values: &[(&str, DialogValue)]) {
    let values: HashMap<String, DialogValue> = values
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    mock.lock().unwrap().mock_dialog_response =
        Some(serde_json::to_string(&DialogResponse::Submitted(values)).unwrap());
}

#[test]
fn colour_dialogs_give_what_was_chosen() {
    let mock = Arc::new(Mutex::new(MockCadBridge::new()));
    let mut env = create_cad_env(mock.clone());
    let mut run = |code: &str| {
        eval_str(code, &mut env)
            .map(|v| v.to_string())
            .unwrap_or_else(|e| panic!("{code}: {e}"))
    };

    // Cancel gives nil.
    assert_eq!(run("(acad_colordlg 3)"), "nil");
    assert_eq!(run("(acad_truecolordlg '(62 . 3))"), "nil");
    // The dialog starts from the given colour.
    let shown = mock.lock().unwrap().shown_dialogs.last().cloned().unwrap();
    assert!(shown.contains("\"default\":3.0"), "{shown}");

    answer(&mock, &[("index", DialogValue::Number(256.0))]);
    assert_eq!(run("(acad_colordlg 3)"), "256");
    // Without ByLayer/ByBlock the number stays in 1-255.
    assert_eq!(run("(acad_colordlg 3 nil)"), "255");

    answer(
        &mock,
        &[
            ("index", DialogValue::Number(5.0)),
            ("truecolor", DialogValue::Bool(false)),
        ],
    );
    assert_eq!(run("(acad_truecolordlg '(420 . 255))"), "((62 . 5))");

    // A true colour: this host has no colour table, so 62 is the number in the dialog.
    answer(
        &mock,
        &[
            ("index", DialogValue::Number(5.0)),
            ("truecolor", DialogValue::Bool(true)),
            ("rgb", DialogValue::Color([255, 128, 0])),
        ],
    );
    assert_eq!(
        run("(acad_truecolordlg nil nil)"),
        "((62 . 5) (420 . 16744448))"
    );
    let shown = mock.lock().unwrap().shown_dialogs.last().cloned().unwrap();
    assert!(shown.contains("\"min\":1.0"), "allowbylayer nil: {shown}");

    // The routine's own guard: a picker given (420 . n) found by vl-some.
    assert_eq!(
        run("(cdr (assoc 62 (acad_truecolordlg (vl-some (function (lambda (x) (assoc x '((420 . 65280))))) '(430 420 62)) nil)))"),
        "5"
    );

    // No COM objects: nil, so a routine's guarded calls fall through.
    assert_eq!(run("(vlax-create-object \"wscript.shell\")"), "nil");
    assert_eq!(run("(vlax-get-or-create-object \"x.y\")"), "nil");
    assert_eq!(
        run("(vl-catch-all-error-p (vl-catch-all-apply 'vlax-create-object '(1)))"),
        "T"
    );
    assert_eq!(
        run("(vl-catch-all-error-p (vl-catch-all-apply 'acad_truecolordlg '((8 . \"0\"))))"),
        "T"
    );
    // Color book pair (430 . "Book$Color") is accepted; non-string 430 value is rejected.
    assert_eq!(
        run("(acad_truecolordlg '(430 . \"RAL CLASSIC$RAL 1000\"))"),
        "((62 . 5) (420 . 16744448))"
    );
    assert_eq!(
        run("(vl-catch-all-error-p (vl-catch-all-apply 'acad_truecolordlg '((430 . 123))))"),
        "T"
    );
    // alert requires a string argument; start_list rejects operation codes outside 1..=3.
    assert_eq!(
        run("(vl-catch-all-error-p (vl-catch-all-apply 'alert '(123)))"),
        "T"
    );
    assert_eq!(
        run("(vl-catch-all-error-p (vl-catch-all-apply 'start_list '(\"k\" 4)))"),
        "T"
    );
}
