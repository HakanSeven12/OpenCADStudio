//! The DCL dialog functions: `load_dialog` to `start_dialog`, without the translator.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use lisp_cad::ui_types::{DialogActionResponse, DialogEvent};
use lisp_cad::{create_cad_env, DialogControl, DialogDef, DialogValue, MockCadBridge};
use lisp_core::{eval_str, Value};

const DCL: &str = r#"
demo : dialog {
  label = "Panels";
  : boxed_column {
    label = "Size";
    : edit_box { key = "w"; label = "&Width:"; value = "10"; edit_width = 8; }
    : toggle { key = "both"; label = "Both sides"; value = "1"; }
    : popup_list { key = "kind"; label = "Kind"; list = "one\ntwo\nthree"; }
  }
  : boxed_radio_column {
    label = "Side"; key = "side";
    : radio_button { key = "left"; label = "Left"; value = "1"; }
    : radio_button { key = "right"; label = "Right"; }
  }
  : row {
    : list_box { key = "names"; label = "Names"; height = 6; multiple_select = true; }
    : image { key = "pic"; width = 10; height = 4; color = 2; }
  }
  : slider { key = "pos"; min_value = 0; max_value = 50; value = "5"; }
  : button { key = "go"; label = "Go"; }
  : button { key = "off"; label = "Off"; is_enabled = false; }
  : text { key = "msg"; label = "ready"; }
  ok_cancel;
}
second : dialog { label = "Second"; : text { label = "hello"; } ok_only; }
one : dialog { label = "One"; : button { key = "accept"; label = "Done"; is_default = true; is_cancel = true; } }
"#;

struct Run {
    mock: Arc<Mutex<MockCadBridge>>,
    env: std::rc::Rc<std::cell::RefCell<lisp_core::Env>>,
    dir: std::path::PathBuf,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Run {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("dcl_runtime_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("demo.dcl"), DCL).unwrap();
        let mock = Arc::new(Mutex::new(MockCadBridge::new()));
        let env = create_cad_env(mock.clone());
        let mut run = Run { mock, env, dir };
        let file = run.dir.join("demo").to_string_lossy().replace('\\', "/");
        let id = run.eval(&format!("(setq id (load_dialog \"{file}\"))"));
        assert!(matches!(id, Value::Int(n) if n > 0), "{id}");
        run
    }
    fn eval(&mut self, code: &str) -> Value {
        eval_str(code, &mut self.env).unwrap()
    }
    fn event(&self, id: &str, action: &str, values: &[(&str, DialogValue)]) {
        let ev = DialogEvent {
            control_id: id.into(),
            action: action.into(),
            value: None,
            current_values: values.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
        };
        self.mock.lock().unwrap().mock_dialog_actions.push(serde_json::to_string(&ev).unwrap());
    }
    fn answers(&self) -> Vec<DialogActionResponse> {
        let m = self.mock.lock().unwrap();
        let a = m.dialog_answers.lock().unwrap();
        a.iter().map(|a| serde_json::from_str(a.as_ref().unwrap()).unwrap()).collect()
    }
    fn shown(&self, n: usize) -> DialogDef {
        serde_json::from_str(&self.mock.lock().unwrap().shown_dialogs[n]).unwrap()
    }
}

fn find<'a>(controls: &'a [DialogControl], id: &str) -> Option<&'a DialogControl> {
    controls.iter().find_map(|c| match c {
        DialogControl::Row { controls, .. }
        | DialogControl::Column { controls, .. }
        | DialogControl::Fields { controls, .. } => find(controls, id),
        c => (c.id() == Some(id)).then_some(c),
    })
}

fn control(def: &DialogDef, id: &str) -> DialogControl {
    def.rows.iter().find_map(|r| find(&r.controls, id)).unwrap_or_else(|| panic!("{id} in {def:?}")).clone()
}

fn updates(a: &DialogActionResponse) -> &HashMap<String, DialogValue> {
    match a {
        DialogActionResponse::UpdateValues(v) => v,
        other => panic!("{other:?}"),
    }
}

fn text(s: &str) -> DialogValue {
    DialogValue::Text(s.into())
}

fn choice(index: usize) -> DialogValue {
    DialogValue::Choice { index, text: String::new() }
}

#[test]
fn a_dialog_is_drawn_from_its_tiles() {
    let mut r = Run::new("drawn");
    assert_eq!(r.eval("(new_dialog \"nosuch\" id)"), Value::Nil);
    assert_eq!(r.eval("(new_dialog \"demo\" id)"), Value::T);
    r.eval(
        r#"(progn (set_tile "w" "25") (set_tile "kind" "2") (set_tile "side" "right")
             (start_list "names") (mapcar 'add_list '("a" "b" "c")) (end_list) (set_tile "names" "0 2")
             (start_image "pic") (fill_image 0 0 (dimx_tile "pic") (dimy_tile "pic") 1)
             (vector_image 1 2 3 4 5) (end_image))"#,
    );
    let tiles = r.eval(
        r#"(list (get_tile "w") (get_tile "left") (get_tile "right") (get_tile "side") (get_tile "pos")
             (get_tile "nosuch") (get_attr "w" "label") (dimx_tile "pic") (dimy_tile "pic"))"#,
    );
    assert_eq!(tiles.to_string(), r#"("25" "0" "1" "right" "5" nil "&Width:" 59 51)"#);
    assert_eq!(r.eval("(start_dialog)"), Value::Int(0), "cancelled by the host");

    let def = r.shown(0);
    assert_eq!((def.title.as_str(), def.submit_label.as_str(), def.cancel_label.as_str()), ("Panels", "OK", "Cancel"));
    assert!(def.validate_on_submit);
    assert!(matches!(control(&def, "w"), DialogControl::Text { label, default, .. } if label == "Width:" && default == "25"));
    assert!(matches!(control(&def, "both"), DialogControl::Checkbox { default: true, .. }));
    assert!(matches!(control(&def, "kind"), DialogControl::Choice { options, default_index: 2, .. } if options.len() == 3));
    assert!(matches!(control(&def, "side"), DialogControl::RadioGroup { options, default_index: 1, horizontal: false, .. }
        if options == ["Left", "Right"]));
    assert!(matches!(control(&def, "names"), DialogControl::ListBox { default_selected, multi_select: true, .. }
        if default_selected == [0, 2]));
    let DialogControl::Svg { svg, .. } = control(&def, "pic") else { panic!() };
    assert!(svg.contains("<rect x=\"0\" y=\"0\" width=\"60\" height=\"52\" fill=\"#ff0000\"/>"), "{svg}");
    assert!(svg.contains("<line x1=\"1\" y1=\"2\" x2=\"3\" y2=\"4\" stroke=\"#0000ff\""), "{svg}");
    assert!(matches!(control(&def, "pos"), DialogControl::Slider { default, max, .. } if default == 5.0 && max == 50.0));
    assert!(matches!(control(&def, "msg"), DialogControl::Label { text, .. } if text == "ready"));
    assert!(matches!(control(&def, "off"), DialogControl::Button { .. }));
    assert!(def.disabled.contains(&"off".to_string()), "disabled button opens in def.disabled");
}

#[test]
fn actions_read_and_change_the_tiles() {
    let mut r = Run::new("actions");
    r.eval(
        r#"(progn (new_dialog "demo" id)
             (setq log nil)
             (defun note () (setq log (cons (list $key $value $reason) log)))
             (action_tile "w" "(note)")
             (action_tile "both" "(note) (mode_tile \"w\" (if (= $value \"1\") 0 1))")
             (action_tile "go" "(note) (set_tile \"msg\" (strcat \"w=\" (get_tile \"w\"))) (set_tile \"pos\" \"7\")")
             (action_tile "accept" "(setq out (list (get_tile \"w\") (get_tile \"names\") (get_tile \"right\"))) (done_dialog)")
             (start_list "names") (mapcar 'add_list '("a" "b" "c")) (end_list))"#,
    );
    // The values of a group come inside it.
    let size = |w: &str, both: bool| {
        let map = [("w".to_string(), text(w)), ("both".to_string(), DialogValue::Bool(both)), ("kind".to_string(), choice(0))];
        ("#box1", DialogValue::Fields(map.into_iter().collect()))
    };
    r.event("w", "change", &[size("3", true)]);
    r.event("w", "change", &[size("33", true)]);
    r.event("go", "click", &[size("33", true)]);
    r.event("both", "toggle", &[size("33", false)]);
    let picked = DialogValue::MultiChoice { indices: vec![2, 0], texts: vec![] };
    let side = ("#box5", DialogValue::Fields([("side".to_string(), choice(1))].into_iter().collect()));
    r.event("accept", "submit", &[size("33", false), ("names", picked), side]);
    assert_eq!(r.eval("(start_dialog)"), Value::Int(1));
    assert_eq!(r.eval("(reverse log)").to_string(), r#"(("w" "33" 2) ("go" "" 1) ("both" "0" 1))"#);
    assert_eq!(r.eval("out").to_string(), r#"("33" "0 2" "1")"#);

    let a = r.answers();
    assert!(updates(&a[0]).is_empty() && updates(&a[1]).is_empty(), "typing changes nothing: {a:?}");
    assert_eq!(updates(&a[2]).get("msg"), Some(&text("w=33")));
    assert_eq!(updates(&a[2]).get("pos"), Some(&DialogValue::Number(7.0)));
    assert_eq!(updates(&a[2]).len(), 2);
    assert_eq!(updates(&a[3]).get("w:enabled"), Some(&DialogValue::Enabled(false)));
    assert!(matches!(a[4], DialogActionResponse::Submit));
    assert_eq!(r.eval("(start_dialog)"), Value::Int(0), "no dialog is open any more");
}

#[test]
fn the_status_says_how_the_dialog_ended() {
    let mut r = Run::new("status");
    // No action on accept: 1.
    r.eval("(new_dialog \"demo\" id)");
    r.event("accept", "submit", &[]);
    assert_eq!(r.eval("(start_dialog)"), Value::Int(1));
    // done_dialog's own number.
    r.eval(r#"(progn (new_dialog "demo" id) (action_tile "go" "(done_dialog 4)"))"#);
    r.event("go", "click", &[]);
    assert_eq!(r.eval("(start_dialog)"), Value::Int(4));
    // done_dialog without a number, from another button than OK.
    r.eval(r#"(progn (new_dialog "demo" id) (action_tile "go" "(done_dialog)"))"#);
    r.event("go", "click", &[]);
    assert_eq!(r.eval("(start_dialog)"), Value::Int(0));
    // The cancel button's action runs when the host closes the dialog.
    r.eval(r#"(progn (new_dialog "demo" id) (action_tile "cancel" "(setq gone T) (done_dialog 9)"))"#);
    assert_eq!(r.eval("(list (start_dialog) gone)").to_string(), "(9 T)");
    // One button that is both OK and Cancel is drawn once.
    r.eval(r#"(progn (new_dialog "one" id) (start_dialog))"#);
    let last = r.mock.lock().unwrap().shown_dialogs.len() - 1;
    let def = r.shown(last);
    assert_eq!((def.submit_label.as_str(), def.cancel_label.as_str()), ("Done", ""));
    // The action given to new_dialog is for the tiles without one.
    r.eval(r#"(progn (setq hit nil) (new_dialog "demo" id "(setq hit (cons $key hit))"))"#);
    r.event("go", "click", &[]);
    r.eval("(start_dialog)");
    assert_eq!(r.eval("hit").to_string(), r#"("cancel" "go")"#);
}

#[test]
fn a_picture_or_an_enabled_tile_draws_the_dialog_again() {
    let mut r = Run::new("again");
    r.eval(
        r#"(progn (new_dialog "demo" id)
             (action_tile "go" "(mode_tile \"off\" 0)")
             (action_tile "both" "(start_image \"pic\") (fill_image 0 0 5 5 3) (end_image)")
             (action_tile "kind" "(start_list \"names\") (add_list \"new\") (end_list)"))"#,
    );
    r.event("go", "click", &[]);
    r.event("both", "toggle", &[]);
    r.event("kind", "change", &[]);
    r.event("kind", "change", &[]);
    r.eval("(start_dialog)");
    let a = r.answers();
    let drawn = |n: usize| match &a[n] {
        DialogActionResponse::ReplaceDialog(d) => (**d).clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(updates(&a[0]).get("off:enabled"), Some(&DialogValue::Enabled(true)));
    assert!(matches!(control(&drawn(1), "pic"), DialogControl::Svg { svg, .. } if svg.contains("#00ff00")));
    assert!(matches!(control(&drawn(2), "names"), DialogControl::ListBox { options, .. } if options == ["new"]));
    assert!(updates(&a[3]).is_empty(), "nothing changed the second time");
}

#[test]
fn disabled_toggle_opens_as_disabled_checkbox() {
    let mut r = Run::new("disabled_toggle");
    r.eval(r#"(progn (new_dialog "demo" id) (mode_tile "both" 1))"#);
    assert_eq!(r.eval("(start_dialog)"), Value::Int(0));
    let def = r.shown(0);
    assert!(matches!(control(&def, "both"), DialogControl::Checkbox { default: true, .. }));
    assert!(def.disabled.contains(&"both".to_string()));
}

#[test]
fn an_action_can_open_another_dialog_and_draw() {
    let mut r = Run::new("nested");
    r.eval(
        r#"(progn (new_dialog "demo" id)
             (action_tile "go" "(new_dialog \"second\" id) (setq inner (start_dialog)) (set_tile \"msg\" \"back\") (entmake '((0 . \"LINE\") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))"))"#,
    );
    r.event("go", "click", &[]);
    r.event("accept", "submit", &[]);
    assert_eq!(r.eval("(list (start_dialog) inner)").to_string(), "(1 0)");
    assert_eq!(r.shown(1).title, "Second");
    assert_eq!(r.shown(1).cancel_label, "", "only an OK button");
    let a = r.answers();
    let DialogActionResponse::ReplaceDialog(def) = &a[0] else { panic!("{a:?}") };
    assert!(matches!(control(def, "msg"), DialogControl::Label { text, .. } if text == "back"));
    assert!(r.eval("(entlast)").is_truthy());
}

#[test]
fn an_error_in_an_action_ends_the_dialog() {
    let mut r = Run::new("error");
    r.eval(r#"(progn (new_dialog "demo" id) (action_tile "go" "(strcat 5)"))"#);
    r.event("go", "click", &[]);
    assert!(eval_str("(start_dialog)", &mut r.env).is_err());
    assert_eq!(r.eval("(get_tile \"w\")"), Value::Nil, "the dialog is gone");
    // start_dialog inside an action, without a new dialog, does nothing.
    r.eval(r#"(progn (new_dialog "demo" id) (action_tile "go" "(setq again (start_dialog))"))"#);
    r.event("go", "click", &[]);
    r.event("accept", "submit", &[]);
    assert_eq!(r.eval("(list (start_dialog) again)").to_string(), "(1 0)");
    assert!(eval_str("(set_tile \"w\" 5)", &mut r.env).is_err(), "a value is a string");
}

#[test]
fn a_file_that_cannot_be_read_is_reported() {
    let mut r = Run::new("files");
    assert!(matches!(r.eval("(load_dialog \"nosuch_file\")"), Value::Int(n) if n < 0));
    let bad = r.dir.join("bad.dcl");
    std::fs::write(&bad, "demo : dialog { label = ").unwrap();
    let file = bad.to_string_lossy().replace('\\', "/");
    assert!(matches!(r.eval(&format!("(load_dialog \"{file}\")")), Value::Int(n) if n < 0));
    assert_eq!(r.mock.lock().unwrap().alerts.len(), 2);
    r.eval("(unload_dialog id)");
    assert_eq!(r.eval("(new_dialog \"demo\" id)"), Value::Nil);
}

#[test]
fn a_dialog_callback_can_use_the_drawing() {
    let mut r = Run::new("callback");
    r.event("b", "click", &[]);
    r.eval(
        r#"(progn
             (defun cb (id act vals) (entmake '((0 . "POINT") (10 1.0 2.0 0.0))) nil)
             (oc-dialog-show (oc-dialog "Draw" (oc-button "b" "Draw")) 'cb))"#,
    );
    assert!(r.eval("(entlast)").is_truthy());
}

struct FallbackDialogBridge {
    inner: MockCadBridge,
}

impl lisp_cad::CadBridge for FallbackDialogBridge {
    fn execute_command(&mut self, cmd: &str) -> Result<(), String> {
        self.inner.execute_command(cmd)
    }
    fn register_command(&mut self, name: &str, description: &str) -> Result<(), String> {
        self.inner.register_command(name, description)
    }
    fn ent_get(&self, handle: u64, app_list: Option<&[String]>) -> Result<Vec<(i16, lisp_cad::DxfValue)>, String> {
        self.inner.ent_get(handle, app_list)
    }
    fn ent_mod(&mut self, elist: &[(i16, lisp_cad::DxfValue)]) -> Result<(), String> {
        self.inner.ent_mod(elist)
    }
    fn ent_make(&mut self, elist: &[(i16, lisp_cad::DxfValue)]) -> Result<u64, String> {
        self.inner.ent_make(elist)
    }
    fn ent_del(&mut self, handle: u64) -> Result<(), String> {
        self.inner.ent_del(handle)
    }
    fn ent_next(&self, handle: Option<u64>) -> Option<u64> {
        self.inner.ent_next(handle)
    }
    fn ent_last(&self) -> Option<u64> {
        self.inner.ent_last()
    }
    fn ss_get(&mut self, mode: &str, points: Option<&[[f64; 3]]>, filter: Option<&[(i16, lisp_cad::DxfValue)]>) -> Result<Option<u64>, String> {
        self.inner.ss_get(mode, points, filter)
    }
    fn ss_length(&self, ss_handle: u64) -> usize {
        self.inner.ss_length(ss_handle)
    }
    fn ss_name(&self, ss_handle: u64, index: usize) -> Option<u64> {
        self.inner.ss_name(ss_handle, index)
    }
    fn ss_add(&mut self, ename: u64, ss_handle: Option<u64>) -> Result<u64, String> {
        self.inner.ss_add(ename, ss_handle)
    }
    fn ss_del(&mut self, ename: u64, ss_handle: u64) -> Result<(), String> {
        self.inner.ss_del(ename, ss_handle)
    }
    fn ss_memb(&self, ename: u64, ss_handle: u64) -> bool {
        self.inner.ss_memb(ename, ss_handle)
    }
    fn get_point(&mut self, base_pt: Option<[f64; 3]>, prompt: &str) -> Result<Option<[f64; 3]>, String> {
        self.inner.get_point(base_pt, prompt)
    }
    fn get_dist(&mut self, base_pt: Option<[f64; 3]>, prompt: &str) -> Result<Option<f64>, String> {
        self.inner.get_dist(base_pt, prompt)
    }
    fn get_string(&mut self, has_spaces: bool, prompt: &str) -> Result<Option<String>, String> {
        self.inner.get_string(has_spaces, prompt)
    }
    fn get_int(&mut self, prompt: &str) -> Result<Option<i64>, String> {
        self.inner.get_int(prompt)
    }
    fn get_real(&mut self, prompt: &str) -> Result<Option<f64>, String> {
        self.inner.get_real(prompt)
    }
    fn get_kword(&mut self, prompt: &str) -> Result<Option<String>, String> {
        self.inner.get_kword(prompt)
    }
    fn init_get(&mut self, bits: i32, keywords: &str) {
        self.inner.init_get(bits, keywords)
    }
    fn get_var(&self, name: &str) -> Result<lisp_cad::DxfValue, String> {
        self.inner.get_var(name)
    }
    fn set_var(&mut self, name: &str, val: lisp_cad::DxfValue) -> Result<(), String> {
        self.inner.set_var(name, val)
    }
    fn alert(&mut self, message: &str) {
        self.inner.alert(message)
    }
    fn show_dialog_interactive(&mut self, dialog_json: &str, callback: &mut dyn FnMut(&str) -> Result<String, String>) -> Result<String, String> {
        // Deliberately inherit default begin_dialog() -> Ok(None) to exercise the fallback lock path.
        self.inner.show_dialog_interactive(dialog_json, callback)
    }
}

#[test]
fn fallback_show_dialog_interactive_does_not_deadlock() {
    let dir = std::env::temp_dir().join(format!("dcl_fallback_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("demo.dcl"), DCL).unwrap();

    let mut inner = MockCadBridge::new();
    let ev = DialogEvent {
        control_id: "go".into(),
        action: "click".into(),
        value: None,
        current_values: HashMap::new(),
    };
    inner.mock_dialog_actions.push(serde_json::to_string(&ev).unwrap());
    let ev_accept = DialogEvent {
        control_id: "accept".into(),
        action: "submit".into(),
        value: None,
        current_values: HashMap::new(),
    };
    inner.mock_dialog_actions.push(serde_json::to_string(&ev_accept).unwrap());

    let bridge = Arc::new(Mutex::new(FallbackDialogBridge { inner }));
    let mut env = create_cad_env(bridge.clone());
    let file = dir.join("demo").to_string_lossy().replace('\\', "/");
    let code = format!(
        r#"(progn
             (setq id (load_dialog "{file}"))
             (new_dialog "demo" id)
             (action_tile "go" "(load_dialog \"nosuch_in_cb\") (set_tile \"msg\" \"ok\")")
             (start_dialog))"#
    );
    let res = eval_str(&code, &mut env).unwrap();
    assert_eq!(res, Value::Int(1));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nested_dialogs_isolate_list_and_image_state() {
    let mut r = Run::new("nested_list_image");
    // Open `demo` (many tiles -> `names` and `pic` have high tile indices) and start list + image,
    // then open `second` (only 2 tiles) inside an action and call add_list / image drawing calls
    // before closing `second` and continuing to add to `demo`'s list and image.
    r.eval(
        r#"(progn
             (new_dialog "demo" id)
             (start_list "names")
             (add_list "before")
             (start_image "pic")
             (action_tile "go"
               "(new_dialog \"second\" id)
                (add_list \"should_ignore\")
                (fill_image 0 0 5 5 1)
                (vector_image 0 0 2 2 2)
                (slide_image 0 0 3 3 \"s\")
                (start_dialog)
                (add_list \"after\")
                (end_list)
                (vector_image 0 0 5 3 1)
                (end_image)"))"#,
    );
    r.event("go", "click", &[]);
    r.event("accept", "submit", &[]);
    assert_eq!(r.eval("(start_dialog)"), Value::Int(1));
    let a = r.answers();
    let DialogActionResponse::ReplaceDialog(def) = &a[0] else {
        panic!("expected ReplaceDialog after second closed, got {a:?}");
    };
    assert!(matches!(
        control(def, "names"),
        DialogControl::ListBox { options, .. } if options == ["before", "after"]
    ));
    assert!(matches!(
        control(def, "pic"),
        DialogControl::Svg { svg, .. } if svg.contains("<line")
    ));
}

#[test]
fn set_tile_returns_the_assigned_string() {
    let mut r = Run::new("set_tile_ret");
    assert_eq!(r.eval(r#"(new_dialog "demo" id)"#), Value::T);
    assert_eq!(r.eval(r#"(set_tile "w" "99")"#), Value::Str("99".into()));
    assert_eq!(r.eval(r#"(get_tile "w")"#), Value::Str("99".into()));
    r.event("accept", "submit", &[]);
    let _ = r.eval("(start_dialog)");
    let _ = r.eval("(unload_dialog id)");
}
