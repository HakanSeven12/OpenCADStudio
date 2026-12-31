//! Selections and points asked of the person.

use super::*;

fn user_select_pick(app: &mut OpenCADStudio, kind: &str) -> String {
    let handle = app.automation_op(
        format!(r#"{{"op":"query","type":"{kind}","detail":"summary"}}"#).as_str(),
    )["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let value = u64::from_str_radix(&handle, 16).unwrap();
    app.tabs[app.active_tab]
        .scene
        .select_entity(document::Handle::new(value), false);
    handle
}

fn user_select_result(app: &mut OpenCADStudio, request_id: &str) -> Value {
    app.control_request(json!({"op":"operation","request_id":request_id}))
        .0
}

#[test]
fn user_select_stays_running_until_the_user_confirms_then_returns_entities() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    assert_eq!(
        request(&mut app, json!({"op":"new"}))["status"],
        "completed"
    );
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
    let asked = request(
        &mut app,
        json!({"op":"user_select","request_id":"us-1","type":"LINE"}),
    );
    assert_eq!(asked["status"], "running", "{asked}");
    // A second request waits like any other mutation while one is open.
    let busy = request(&mut app, json!({"op":"user_select","request_id":"us-2"}));
    assert_eq!(busy["code"], "busy", "{busy}");
    // The person picks the line in the viewport and presses Enter.
    let handle = user_select_pick(&mut app, "LINE");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
    let done = user_select_result(&mut app, "us-1");
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["cancelled"], false);
    assert_eq!(done["result"]["count"], 1);
    assert_eq!(done["result"]["handles"][0], json!(handle));
    assert_eq!(done["result"]["entities"][0]["type"], "Line");
    // detail defaults to full, so the whole entity object rides along.
    assert!(
        done["result"]["entities"][0]["properties"].is_object(),
        "{done}"
    );
}

#[test]
fn user_select_hands_over_constraints_from_geometry_detail_up() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
    request(
        &mut app,
        json!({"op":"user_select","request_id":"us-c","type":"LINE"}),
    );
    let handle = user_select_pick(&mut app, "LINE");
    app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(
            crate::scene::parametric_constraints::ParametricScope::ModelSpace,
        )
        .add(
            crate::scene::parametric_constraints::ConstraintKind::Fixed,
            vec![crate::scene::parametric_constraints::ParametricRef::whole(
                document::Handle::new(u64::from_str_radix(&handle, 16).unwrap()),
            )],
            None,
        );
    let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
    let done = user_select_result(&mut app, "us-c");
    assert_eq!(
        done["result"]["entities"][0]["constraints"],
        json!([{"kind":"Fixed","participants":[handle],"enabled":true,"conflict":null,"form":null}]),
        "{done}"
    );

    // A summary hand-over stays identity-only.
    request(
        &mut app,
        json!({"op":"user_select","request_id":"us-cs","type":"LINE","detail":"summary"}),
    );
    user_select_pick(&mut app, "LINE");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
    let done = user_select_result(&mut app, "us-cs");
    assert!(
        done["result"]["entities"][0].get("constraints").is_none(),
        "{done}"
    );
}

#[test]
fn user_select_filter_deselects_entities_outside_the_request() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 5"}));
    request(
        &mut app,
        json!({"op":"user_select","request_id":"us-f","type":"CIRCLE"}),
    );
    user_select_pick(&mut app, "LINE");
    user_select_pick(&mut app, "CIRCLE");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
    let done = user_select_result(&mut app, "us-f");
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["count"], 1);
    assert_eq!(done["result"]["ignored"], 1);
    assert_eq!(done["result"]["entities"][0]["type"], "Circle");
    // The filtered-out pick is deselected in the drawing too.
    assert_eq!(
        app.tabs[app.active_tab]
            .scene
            .selected_handles_in_order()
            .len(),
        1
    );
}

#[test]
fn user_select_escape_cancels_and_an_empty_enter_confirms_zero() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
    request(&mut app, json!({"op":"user_select","request_id":"us-x"}));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let cancelled = user_select_result(&mut app, "us-x");
    assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
    assert_eq!(cancelled["result"]["cancelled"], true);
    assert_eq!(cancelled["result"]["count"], 0);
    // An immediate Enter with nothing picked answers the
    // request with an empty set rather than hanging forever.
    request(&mut app, json!({"op":"user_select","request_id":"us-e"}));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
    let empty = user_select_result(&mut app, "us-e");
    assert_eq!(empty["result"]["cancelled"], false, "{empty}");
    assert_eq!(empty["result"]["count"], 0);
    // A client can also retract its own request programmatically.
    request(&mut app, json!({"op":"user_select","request_id":"us-c"}));
    let retracted = request(&mut app, json!({"op":"cancel","request_id":"us-c-x"}));
    assert_eq!(retracted["status"], "cancelled", "{retracted}");
    assert_eq!(retracted["result"]["cancelled"], true, "{retracted}");
}

#[test]
fn user_select_request_is_printed_and_stays_visible_until_answered() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
    request(
        &mut app,
        json!({"op":"user_select","request_id":"us-ui","type":"LINE","prompt":"Chọn block"}),
    );
    // The message list names the request — who asked and what for.
    let last = app.command_line.history.last().unwrap();
    assert!(
        last.text.contains("us-ui") && last.text.contains("Chọn block"),
        "{last:?}"
    );
    // The end-of-update driver pins that line so it cannot fade away
    // while the pick is still open.
    let label = app.pending_pick_label().expect("pending label");
    app.command_line.set_step_prompt(Some(label));
    assert!(
        app.command_line.history.last().unwrap().pinned,
        "{:?}",
        app.command_line.history.last().unwrap()
    );
    // The person answers: the line un-pins and the resolution is printed
    // with the same identity.
    user_select_pick(&mut app, "LINE");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
    assert!(app.pending_pick_label().is_none());
    let tail: Vec<String> = app
        .command_line
        .history
        .iter()
        .rev()
        .take(3)
        .map(|e| e.text.clone())
        .collect();
    assert!(
        tail.iter()
            .any(|t| t.contains("us-ui") && t.contains("1 object(s)")),
        "{tail:?}"
    );
}

#[test]
fn user_select_requires_a_gui_window() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let reply = request(&mut app, json!({"op":"user_select","request_id":"us-h"}));
    assert_eq!(reply["code"], "gui_required", "{reply}");
}

#[test]
fn getpoint_resolves_with_the_clicked_point_and_esc_cancels() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    request(&mut app, json!({"op":"new"}));
    let asked = request(
        &mut app,
        json!({"op":"getpoint","request_id":"gp-1","prompt":"Chọn vị trí QR"}),
    );
    assert_eq!(asked["status"], "running", "{asked}");
    // While the pick is pending, everything else waits.
    let busy = request(&mut app, json!({"op":"getpoint","request_id":"gp-2"}));
    assert_eq!(busy["code"], "busy", "{busy}");
    // The person clicks: the snapped world point under the cursor is the
    // answer, and the click leaves the selection untouched.
    app.tabs[app.active_tab].last_cursor_world = glam::DVec3::new(125.5, 64.25, 0.0);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    let done = user_select_result(&mut app, "gp-1");
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["point"], json!([125.5, 64.25, 0.0]));
    // Escape with no request pending is still just Escape.
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    // A second pick parks again and cancels on Escape.
    request(&mut app, json!({"op":"getpoint","request_id":"gp-3"}));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let cancelled = user_select_result(&mut app, "gp-3");
    assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
    assert_eq!(cancelled["result"]["cancelled"], true);
}

#[test]
fn getpoint_snap_marker_and_snapped_answer_while_pending() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,0"}));
    let i = app.active_tab;
    {
        let tab = &mut app.tabs[i];
        tab.scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
        tab.scene.sync_tiles_from_panes(1920.0, 1080.0);
        tab.scene.fit_all(); // bring the line into the pane so snaps can hit
    }
    // Park a client pick: with no command running, a cursor move must
    // still run the object-snap engine so the marker shows and the
    // click hands the snapped point back.
    let asked = request(
        &mut app,
        json!({"op":"getpoint","request_id":"gp-snap","prompt":"Chọn góc"}),
    );
    assert_eq!(asked["status"], "running", "{asked}");

    // Screen position of the line's endpoint through the live camera.
    let endpoint = glam::DVec3::new(100.0, 0.0, 0.0);
    let (sx, sy) = {
        let cam = app.tabs[i].scene.view_state.camera.borrow();
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let view = cam.view_proj_rte(bounds);
        let eye = cam.eye();
        let ndc = view.project_point3((endpoint - eye).as_vec3());
        (
            (ndc.x + 1.0) * 0.5 * bounds.width,
            (1.0 - ndc.y) * 0.5 * bounds.height,
        )
    };
    let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(
        sx, sy,
    ))));

    assert!(
        app.tabs[i].snap_result.is_some(),
        "no object-snap marker while a getpoint is pending"
    );
    let snapped = app.tabs[i].last_cursor_world;
    assert!(
        (snapped - endpoint).length() < 1e-6,
        "cursor point not snapped to the endpoint: {snapped:?}"
    );

    // The click answers the pick with the snapped endpoint.
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    let done = user_select_result(&mut app, "gp-snap");
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["point"], json!([100.0, 0.0, 0.0]));
}

#[test]
fn user_select_snap_marker_shows_while_pending() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,0"}));
    let i = app.active_tab;
    {
        let tab = &mut app.tabs[i];
        tab.scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
        tab.scene.sync_tiles_from_panes(1920.0, 1080.0);
        tab.scene.fit_all();
    }
    let asked = request(
        &mut app,
        json!({"op":"user_select","request_id":"us-snap","prompt":"Chọn trường","clear":true}),
    );
    assert_eq!(asked["status"], "running", "{asked}");

    let endpoint = glam::DVec3::new(100.0, 0.0, 0.0);
    let (sx, sy) = {
        let cam = app.tabs[i].scene.view_state.camera.borrow();
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let view = cam.view_proj_rte(bounds);
        let eye = cam.eye();
        let ndc = view.project_point3((endpoint - eye).as_vec3());
        (
            (ndc.x + 1.0) * 0.5 * bounds.width,
            (1.0 - ndc.y) * 0.5 * bounds.height,
        )
    };
    let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(
        sx, sy,
    ))));
    assert!(
        app.tabs[i].snap_result.is_some(),
        "no object-snap marker while a user_select is pending"
    );

    // The pick itself stays entity-based: selecting the line + Enter still
    // answers the request — the marker must not break selection.
    let handle = app.automation_op(r#"{"op":"query","type":"LINE","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let value = u64::from_str_radix(&handle, 16).unwrap();
    app.tabs[i]
        .scene
        .select_entity(document::Handle::new(value), false);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Finalize));
    let done = user_select_result(&mut app, "us-snap");
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["count"], 1);
}

#[test]
fn get_selection_reports_insert_block_and_position() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,10"}));
    let line = app.automation_op(r#"{"op":"query","type":"LINE","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    // A title-block-style definition with one placed reference.
    request(
        &mut app,
        json!({"op":"block_define","name":"A3","base":[0,0],"handles":[line]}),
    );
    let insert = app.automation_op(r#"{"op":"query","type":"Insert","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{insert}"]}}"#));
    let read = request(&mut app, json!({"op":"get_selection"}));
    assert_eq!(read["status"], "completed", "{read}");
    assert_eq!(read["result"]["count"], 1);
    let entity = &read["result"]["entities"][0];
    assert_eq!(entity["type"], "Block Reference");
    assert_eq!(entity["block"], "A3");
    assert!(entity["position"].is_array(), "{entity}");
    // Non-inserts answer null for the block field.
    app.tabs[app.active_tab].scene.session.deselect_all();
    let circle = request(
        &mut app,
        json!({"op":"entities_create","entities":[{"type":"Circle","center":[0,0],"radius":2}]}),
    );
    let circle_handle = circle["result"]["handles"][0].as_str().unwrap().to_owned();
    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{circle_handle}"]}}"#
    ));
    let read = request(&mut app, json!({"op":"get_selection"}));
    assert_eq!(read["result"]["count"], 1);
    assert_eq!(read["result"]["entities"][0]["block"], Value::Null);
    assert_eq!(read["result"]["entities"][0]["constraints"], json!([]));
    app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(
            crate::scene::parametric_constraints::ParametricScope::ModelSpace,
        )
        .add(
            crate::scene::parametric_constraints::ConstraintKind::Fixed,
            vec![crate::scene::parametric_constraints::ParametricRef::whole(
                document::Handle::new(u64::from_str_radix(&circle_handle, 16).unwrap()),
            )],
            None,
        );
    let read = request(&mut app, json!({"op":"get_selection"}));
    assert_eq!(
        read["result"]["entities"][0]["constraints"],
        json!([{"kind": "Fixed", "participants": [circle_handle], "enabled": true, "conflict": null, "form": null}]),
        "{read}"
    );
}
