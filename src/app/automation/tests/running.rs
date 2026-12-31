//! Command lines run without a window.

use super::*;

#[test]
fn layout_notice_skips_grid_camera_and_scene_builds() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(app.automation_op(r#"{"op":"new"}"#)["ok"], true);
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#)["ok"],
        true
    );
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.session.document.add_layout("Review").unwrap();
    scene.set_current_layout("Review".to_string());
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 50.0;
    viewport.turn_on();
    scene.add_entity(document::EntityType::Viewport(Box::new(viewport)));
    for entity in scene.session.document.entities_mut() {
        if let document::EntityType::Viewport(viewport) = entity {
            viewport.status.grid_on = true;
        }
    }
    let before = scene.tessellation.last_tess_wires.get();
    app.layout_ui.layout_settling = true;
    drop(app.view_main());
    assert_eq!(app.tabs[i].scene.tessellation.last_tess_wires.get(), before);
    let _ = app.update(crate::app::Message::Layout(LayoutMsg::Settled));
    assert!(!app.layout_ui.layout_settling);
    drop(app.view_main());
    assert!(app.tabs[i].scene.tessellation.last_tess_wires.get() > before);
}

#[test]
fn batch_text_line_creates_text_and_consumes_every_token() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);

    // Regression: the content token used to be dropped once the in-place
    // editor took over, so this line created nothing while reporting ok.
    let r = app.automation_op(r#"{"op":"run","cmd":"TEXT 0,0 5 0 hello"}"#);
    assert_eq!(r["ok"], true);
    assert_eq!(r["status"], "completed", "{r}");
    assert_eq!(r["added"], 1, "{r}");
    assert_eq!(r["unconsumed"].as_array().map(|v| v.len()), Some(0), "{r}");

    let counts = app.automation_op(r#"{"op":"entities"}"#);
    assert_eq!(counts["by_type"]["Text"], 1, "{counts}");
    assert_eq!(counts["total"], 1, "no phantom entity: {counts}");
    assert_eq!(assert_one_text(&app), "hello");
}

#[test]
fn multi_word_text_keeps_the_spaces() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);

    let r = app.automation_op(r#"{"op":"run","cmd":"TEXT 0,0 5 0 hello world"}"#);
    assert_eq!(r["status"], "completed", "{r}");
    assert_eq!(r["added"], 1, "{r}");
    assert_eq!(r["unconsumed"].as_array().map(|v| v.len()), Some(0), "{r}");
    let counts = app.automation_op(r#"{"op":"entities"}"#);
    assert_eq!(counts["by_type"]["Text"], 1, "{counts}");

    // The spaces between the words have to survive the token split, and the
    // whole tail (not just its first token) has to land in the entity — an
    // off-by-one in the consumed index would still pass the checks above.
    assert_eq!(assert_one_text(&app), "hello world");
}

#[test]
fn zoom_extents_includes_sdf_text_outside_other_geometry() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;

    let line = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    assert_eq!(line["added"], 1, "{line}");
    let text =
        app.automation_op(r#"{"op":"run","cmd":"TEXT 100,135 8 0 OPEN CAD MCP ACCEPTANCE"}"#);
    assert_eq!(text["added"], 1, "{text}");

    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.tabs[i].scene.fit_all();
    let (_, max) = app.tabs[i]
        .scene
        .view_state.camera
        .borrow()
        .fitted_model_bounds()
        .expect("ZOOM EXTENTS did not fit the drawing");
    assert!(
        max.y >= 142.0,
        "text at y=135..143 was clipped from fitted bounds: {max:?}"
    );
}

#[test]
fn a_stray_editor_is_not_hijacked_by_the_next_line() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);

    // Line 1 stops at the content step and leaves the editor open.
    let r = app.automation_op(r#"{"op":"run","cmd":"TEXT 30,0 5 0"}"#);
    assert_eq!(r["blocked_by"], "text_editor", "{r}");

    // Line 2 must not type its leftover token into that unrelated editor,
    // and — since line 2 did not open anything itself — it must not inherit
    // line 1's blocker either: a caller that polls for `completed` would
    // otherwise never get there.
    let r = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 5 9"}"#);
    assert_eq!(r["added"], 1, "{r}");
    assert_eq!(r["unconsumed"][0], "9", "{r}");
    assert_eq!(r["blocked_by"], serde_json::Value::Null, "{r}");
    assert_eq!(r["status"], "completed", "{r}");
    let counts = app.automation_op(r#"{"op":"entities"}"#);
    assert_eq!(counts["by_type"]["Circle"], 1, "{counts}");
    assert!(
        counts["by_type"].get("Text").is_none(),
        "phantom text from stray editor: {counts}"
    );
}

#[test]
fn run_keeps_a_commands_argument_out_of_the_command_table() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);

    // `BEDIT` takes no inline argument — it opens the picker. The word after
    // it is an unused argument of this line, not a command of its own: it
    // must neither be dispatched nor turn the call into a failure.
    let r = app.automation_op(r#"{"op":"run","cmd":"BEDIT CIRCLE"}"#);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["status"], "waiting_input", "{r}");
    assert_eq!(r["blocked_by"], "modal:BlockEditPicker", "{r}");
    assert_eq!(r["unconsumed"][0], "CIRCLE", "{r}");
    assert_eq!(r["added"], 0, "the argument was run as a command: {r}");

    let counts = app.automation_op(r#"{"op":"entities"}"#);
    assert!(counts["by_type"].get("Circle").is_none(), "{counts}");
    assert!(
        app.command_line.last_error.is_none(),
        "{:?}",
        app.command_line.last_error
    );
}

#[test]
fn a_standalone_option_letter_is_consumed_by_the_menu_command() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);

    // `F` is the Form option of the menu: it has to reach that command on
    // the same line, and the trailing Enter continues from there rather
    // than leaving the letter behind as unconsumed input.
    let r = app.automation_op(r#"{"op":"run","cmd":"DIMCONSTRAINT F"}"#);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["unconsumed"].as_array().map(|v| v.len()), Some(0), "{r}");
    let state = app.control_state();
    assert_eq!(state["command"]["name"], "DIMCONSTRAINT", "{state}");
}

#[test]
fn run_reports_leftover_tokens_instead_of_dropping_them() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);

    // The radius step ends the command, so the extra token is never asked for.
    let r = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 5 9"}"#);
    assert_eq!(r["added"], 1, "{r}");
    assert_eq!(r["unconsumed"][0], "9", "{r}");

    // A fully consumed line reports nothing left over.
    let r = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
    assert_eq!(r["unconsumed"].as_array().map(|v| v.len()), Some(0), "{r}");
}

#[test]
fn text_without_content_reports_the_open_editor() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);

    let r = app.automation_op(r#"{"op":"run","cmd":"TEXT 0,0 5 0"}"#);
    assert_eq!(r["status"], "waiting_input", "{r}");
    assert_eq!(r["blocked_by"], "text_editor", "{r}");
    let counts = app.automation_op(r#"{"op":"entities"}"#);
    assert_eq!(counts["total"], 0, "{counts}");

    // The same editor can be finished through the control-surface messages.
    let _ = app.update(crate::app::Message::TextInline(crate::ui::messages::TextInlineMsg::Input("hello".into())));
    let _ = app.update(crate::app::Message::TextInline(crate::ui::messages::TextInlineMsg::Ok));
    let counts = app.automation_op(r#"{"op":"entities"}"#);
    assert_eq!(counts["by_type"]["Text"], 1, "{counts}");
}

#[test]
fn a_command_still_waiting_is_named_as_the_blocker() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);

    let r = app.automation_op(r#"{"op":"run","cmd":"LINE"}"#);
    assert_eq!(r["status"], "waiting_input", "{r}");
    assert_eq!(r["blocked_by"], "command", "{r}");
}

/// The text of the single `Text` entity in the drawing (panics otherwise).
fn assert_one_text(app: &OpenCADStudio) -> String {
    let i = app.active_tab;
    let texts: Vec<String> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|e| match e {
            document::EntityType::Text(t) => Some(t.value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        texts.len(),
        1,
        "expected exactly one Text entity, got {texts:?}"
    );
    texts.into_iter().next().unwrap()
}

#[test]
fn automation_ops_round_trip() {
    let mut app = OpenCADStudio::new_for_test();

    let r = app.automation_op(r#"{"op":"new"}"#);
    assert_eq!(r["ok"], true);
    assert_eq!(r["total"], 0);

    // A synchronous command runs through the real dispatcher.
    let r = app.automation_op(r#"{"op":"run","cmd":"PDMODE 3"}"#);
    assert_eq!(r["ok"], true);
    assert_eq!(r["cmd"], "PDMODE 3");

    // A draw command with coordinates creates real geometry.
    let r = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10 10,20"}"#);
    assert_eq!(r["ok"], true);
    assert_eq!(r["added"], 2); // two segments → two Line entities
    let r = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
    assert_eq!(r["added"], 1);

    let r = app.automation_op(r#"{"op":"entities"}"#);
    assert_eq!(r["ok"], true);
    assert_eq!(r["total"], 3);
    assert_eq!(r["by_type"]["Line"], 2);
    assert_eq!(r["by_type"]["Circle"], 1);

    // query returns per-entity detail and honours a type filter.
    let r = app.automation_op(r#"{"op":"query","type":"Circle"}"#);
    assert_eq!(r["count"], 1);
    assert_eq!(r["entities"][0]["type"], "Circle");
    assert_eq!(r["entities"][0]["radius"], 3.0);

    // select by type, then a selection command acts on it.
    let r = app.automation_op(r#"{"op":"select","type":"Line"}"#);
    assert_eq!(r["selected"], 2);
    app.automation_op(r#"{"op":"run","cmd":"ERASE"}"#);
    let r = app.automation_op(r#"{"op":"entities"}"#);
    assert_eq!(r["total"], 1); // only the Circle remains

    // undo restores the erased lines.
    let r = app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!(r["total"], 3);

    // move a selected entity by a displacement.
    app.automation_op(r#"{"op":"select","type":"Circle"}"#);
    app.automation_op(r#"{"op":"run","cmd":"MOVE 0,0 100,0"}"#);
    let r = app.automation_op(r#"{"op":"query","type":"Circle"}"#);
    assert_eq!(r["entities"][0]["center"][0], 105.0); // 5 + 100

    // Errors are reported, never panics.
    assert_eq!(app.automation_op(r#"{"op":"bogus"}"#)["ok"], false);
    assert_eq!(app.automation_op("not json")["ok"], false);
    assert_eq!(app.automation_op(r#"{"op":"run"}"#)["ok"], false);
}
