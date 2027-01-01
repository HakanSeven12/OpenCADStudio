//! Requests, their answers, and the events they publish.

use super::*;

#[test]
fn plugin_panel_surface_ops_pass_the_control_envelope() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    // plugin_panels is a query: no request_id, no document_id.
    let read = request(&mut app, json!({"op":"plugin_panels"}));
    assert_eq!(read["ok"], true, "{read}");
    assert!(read["panels"].is_array(), "{read}");
    // plugin_panel_action carries a request_id (idempotent replay) but
    // needs no document_id — panel surfaces are app-level state.
    let payload = json!({
        "op":"plugin_panel_action","request_id":"env-1",
        "panel_id":"nobody:here","element":1,"kind":"node_activated"
    });
    let act = request(&mut app, payload.clone());
    assert_eq!(act["ok"], false, "{act}");
    assert!(
        act["error"]
            .as_str()
            .unwrap_or("")
            .contains("unknown panel"),
        "the envelope must let the action reach the facade: {act}"
    );
    // The same request_id replays the cached response (no double fire).
    let replay = request(&mut app, payload);
    assert_eq!(replay, act, "replay returns the cached response");
}

/// `"chain": false` keeps a run to one command: words REGEN does not
/// take stay unconsumed instead of starting CIRCLE.
#[test]
fn run_without_chain_runs_one_command() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let count =
        |app: &OpenCADStudio| app.tabs[app.active_tab].scene.session.document.entities().count();
    let one = request(
        &mut app,
        json!({"op":"run","cmd":"REGEN CIRCLE 0,0 5","chain":false}),
    );
    assert_eq!(count(&app), 0, "{one}");
    assert_eq!(app.command_line.unconsumed, ["CIRCLE", "0,0", "5"]);
    request(&mut app, json!({"op":"run","cmd":"REGEN CIRCLE 0,0 5"}));
    assert_eq!(
        count(&app),
        1,
        "a chained line still starts the next command"
    );
}

#[test]
fn edits_reach_an_inactive_document_without_switching_tabs() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let target = app.tabs[app.active_tab].id;
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let visible = app.active_tab;
    let revision = |app: &OpenCADStudio| {
        app.tabs
            .iter()
            .find(|t| t.id == target)
            .unwrap()
            .edit_revision
    };
    let send = |app: &mut OpenCADStudio, mut req: Value| {
        req["protocol"] = json!(1);
        req["document_id"] = json!(target);
        req["revision"] = json!(revision(app));
        req["client_id"] = json!("test");
        req["request_id"] = json!(format!("bg-{}", app.control.serial));
        app.control_request(req).0
    };
    let created = send(
        &mut app,
        json!({"op":"entities_create","entities":[{"type":"Line","start":[0,0],"end":[5,0]}]}),
    );
    assert_eq!(created["ok"], true, "{created}");
    assert_eq!(app.active_tab, visible, "the visible tab must not change");
    let count = |app: &OpenCADStudio, id: u64| {
        let tab = app.tabs.iter().find(|t| t.id == id).unwrap();
        tab.scene.session.document.entities().count()
    };
    assert_eq!(count(&app, target), 1);
    assert_eq!(count(&app, app.tabs[visible].id), 0);
    let records = send(&mut app, json!({"op":"entities"}));
    assert_eq!(records["ok"], true, "{records}");
    assert_eq!(send(&mut app, json!({"op":"undo"}))["ok"], true);
    assert_eq!(count(&app, target), 0);
    assert_eq!(app.active_tab, visible);
    let run = send(&mut app, json!({"op":"run","cmd":"LINE 0,0 1,1"}));
    assert_eq!(run["code"], "document_not_active", "{run}");
}

#[test]
fn qsave_completion_reports_clean_document_state() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    assert_eq!(
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}))["status"],
        "completed"
    );
    let path = std::env::temp_dir().join(format!(
        "ocs_qsave_state_{}_{}.dwg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    let _ = std::fs::remove_file(&path);
    let saved = request(&mut app, json!({"op":"save","path":path,"overwrite":true}));
    assert_eq!(saved["ok"], true, "{saved}");
    assert_eq!(
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}))["status"],
        "completed"
    );
    let qsave = request(&mut app, json!({"op":"run","cmd":"QSAVE"}));
    assert_eq!(qsave["status"], "completed", "{qsave}");
    let document_id = qsave["state"]["document_id"].as_u64().unwrap();
    let dirty = qsave["state"]["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|document| document["id"].as_u64() == Some(document_id))
        .and_then(|document| document["dirty"].as_bool());
    assert_eq!(dirty, Some(false), "{qsave}");
    let _ = std::fs::remove_file(path);
}

#[test]
fn qsave_save_failure_settles_instead_of_hanging() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    assert_eq!(
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}))["status"],
        "completed"
    );
    let dir = std::env::temp_dir().join(format!(
        "ocs_qsave_fail_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("blocked.dwg");
    let saved = request(&mut app, json!({"op":"save","path":path,"overwrite":true}));
    assert_eq!(saved["ok"], true, "{saved}");
    // A directory at the target path makes the next write fail
    // deterministically; the operation must settle as failed instead of
    // waiting forever on its task counter.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(
        request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}))["status"],
        "completed"
    );
    let qsave = request(&mut app, json!({"op":"run","cmd":"QSAVE"}));
    assert_eq!(qsave["status"], "failed", "{qsave}");
    assert!(
        qsave["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty()),
        "{qsave}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn windowed_save_with_allow_lossy_does_not_wait_for_the_loss_dialog() {
    // DWG R2000 cannot store drawing properties; a script that acknowledged
    // losses with allow_lossy must not be parked behind the confirmation.
    for allow_lossy in [false, true] {
        let mut app = OpenCADStudio::new_for_test();
        app.windows.main_window = Some(iced::window::Id::unique());
        assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
        let i = app.active_tab;
        app.tabs[i].scene.session.document.summary_info.custom_properties =
            vec![("Client".into(), "ACME".into())];
        let path = std::env::temp_dir().join(format!(
            "ocs_allow_lossy_{}_{allow_lossy}.dwg",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let _ = request(
            &mut app,
            json!({"op":"save","path":path,"overwrite":true,
                   "target_version":"2000","allow_lossy":allow_lossy}),
        );
        assert_eq!(
            app.active_modal == Some(crate::app::ModalKind::ConversionLoss),
            !allow_lossy,
            "allow_lossy={allow_lossy}"
        );
        let _ = std::fs::remove_file(&path);
    }
}

#[test]
fn windowed_save_with_allow_lossy_still_asks_before_a_converter_loses_content() {
    // allow_lossy only waives the drawing-properties warning; a converter
    // target keeps its parked loss prompt.
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.summary_info.custom_properties =
        vec![("Client".into(), "ACME".into())];
    // IFCX has no ray: a real converter loss.
    app.tabs[i]
        .scene
        .session.document
        .add_entity(document::entities::EntityType::Ray(
            document::entities::Ray::new(
                document::types::Vector3::ZERO,
                document::types::Vector3::UNIT_X,
            ),
        ))
        .unwrap();
    let path = std::env::temp_dir().join(format!(
        "ocs_allow_lossy_converter_{}.ifcx",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let _ = request(
        &mut app,
        json!({"op":"save","path":path,"overwrite":true,"allow_lossy":true}),
    );
    let asked = app.active_modal == Some(crate::app::ModalKind::IfccadAlphaWarning);
    let _ = std::fs::remove_file(&path);
    assert!(asked, "converter target must still ask");
}

#[test]
fn capture_parks_for_the_next_frame_then_finishes_with_its_result() {
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let path = std::env::temp_dir().join(format!("ocs-capture-frame-{}.png", session_id()));
    let state = app.control_state();
    let parked = app
        .control_request(json!({
            "protocol":1,
            "op":"capture",
            "request_id":"cap-frame",
            "document_id": state["document_id"],
            "revision": state["revision"],
            "path": path.to_string_lossy(),
        }))
        .0;
    assert_eq!(parked["status"], "accepted", "{parked}");
    assert!(
        app.control.capture_frame_pending,
        "capture should wait for a frame"
    );
    let running = app
        .control_request(json!({"op":"operation","request_id":"cap-frame"}))
        .0;
    assert_eq!(running["status"], "running", "{running}");

    let _frame_task = app.on_control_capture_frame(true);
    assert!(!app.control.capture_frame_pending);
    let screenshot =
        iced::window::Screenshot::new(vec![0u8; 4 * 4 * 4], iced::Size::new(4, 4), 1.0);
    app.control_screenshot(path.to_string_lossy().into_owned(), Some(screenshot));
    let done = app
        .control_request(json!({"op":"operation","request_id":"cap-frame"}))
        .0;
    assert_eq!(done["status"], "completed", "{done}");
    assert_eq!(done["result"]["waited_for_frame"], true, "{done}");
    assert_eq!(done["result"]["width"], 4, "{done}");
    assert!(path.exists(), "capture should be written");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn control_stepwise_drawing_undo_and_properties() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(
        request(&mut app, json!({"op":"new"}))["status"],
        "completed"
    );
    let started = request(&mut app, json!({"op":"start","cmd":"LINE"}));
    assert_eq!(started["status"], "waiting_input");
    assert!(started["state"]["command"]["accepts"]
        .as_array()
        .unwrap()
        .contains(&json!("point")));
    assert_eq!(
        started["state"]["command"]["input_example"]["kind"],
        "point"
    );
    assert_eq!(
        request(
            &mut app,
            json!({"op":"input","kind":"point","point":[0.,0.,0.]})
        )["ok"],
        true
    );
    assert_eq!(
        request(
            &mut app,
            json!({"op":"input","kind":"point","point":[10.,0.,0.]})
        )["ok"],
        true
    );
    assert_eq!(
        request(&mut app, json!({"op":"input","kind":"enter"}))["status"],
        "completed"
    );
    assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 1);
    request(&mut app, json!({"op":"select","type":"LINE"}));
    assert!(!app.control_properties()["sections"]
        .as_array()
        .unwrap()
        .is_empty());
    let changed = request(&mut app, json!({"op":"property","field":"color","value":1}));
    assert_eq!(changed["ok"], true, "{changed}");
    assert_eq!(
        app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .next()
            .unwrap()
            .common()
            .color
            .index(),
        Some(1)
    );
    assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
    assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 1);
    request(&mut app, json!({"op":"undo"}));
    assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 0);
}
#[test]
fn control_dynamic_text_reads_back_in_every_length_format() {
    use crate::app::block_parameter_properties::parse_value;
    use crate::entities::common::{set_unit_context, UnitContext};

    set_unit_context(UnitContext {
        lunits: 5,
        luprec: 4,
        ..Default::default()
    });
    assert_eq!(parse_value("5 3/4"), Some(5.75));
    set_unit_context(UnitContext {
        lunits: 1,
        luprec: 2,
        ..Default::default()
    });
    assert!((parse_value("1.25e+06").unwrap() - 1_250_000.).abs() < 1e-6);
    assert_eq!(parse_value("10+2"), Some(12.0));
}

#[test]
fn control_property_reads_dynamic_rows_as_scalars_and_sets_them_by_id() {
    use crate::scene::block_actions as actions;
    use crate::scene::block_distance_parameter as distance;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.define_block_raw(
        "DYN_PROPS",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_X,
        ))],
    );
    let definition = scene
        .session.document
        .block_records
        .get("DYN_PROPS")
        .unwrap()
        .handle;
    let member = scene
        .session.document
        .block_records
        .get("DYN_PROPS")
        .unwrap()
        .entity_handles[0];
    let doc = &mut scene.session.document;
    let parameter = distance::create(
        doc,
        definition,
        distance::Kind::XY,
        Vector3::ZERO,
        Vector3::new(10., 20., 0.),
        Vector3::new(10., 20., 0.),
    )
    .unwrap();
    actions::create(
        doc,
        definition,
        actions::Kind::Move,
        parameter,
        &[member],
        glam::DVec3::ZERO,
    )
    .unwrap();
    let reference =
        scene.add_entity(EntityType::Insert(Box::new(Insert::new("DYN_PROPS", Vector3::ZERO))));
    assert_eq!(
        request(&mut app, json!({"op":"select","type":"INSERT"}))["ok"],
        true
    );
    assert_eq!(app.tabs[i].selected_handle, Some(reference));

    let rows = |app: &mut OpenCADStudio| {
        let read = request(app, json!({"op":"properties"}));
        assert_eq!(read["ok"], true, "{read}");
        let custom = read["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|section| section["title"] == "Custom")
            .unwrap_or_else(|| panic!("no Custom group: {read}"));
        custom["properties"].as_array().unwrap().clone()
    };
    let custom = rows(&mut app);
    let numeric: Vec<_> = custom
        .iter()
        .filter(|row| row["kind"] == "number")
        .collect();
    assert_eq!(numeric.len(), 2, "{custom:?}");
    let mut ids = std::collections::BTreeSet::new();
    for row in &numeric {
        let value = row["value"]
            .as_str()
            .unwrap_or_else(|| panic!("scalar value expected: {row}"));
        assert!(value.parse::<f64>().is_ok(), "{row}");
        assert!(
            !value.contains("BlockParameterKey"),
            "debug text reached the value: {row}"
        );
        let id = row["id"]
            .as_str()
            .unwrap_or_else(|| panic!("id expected: {row}"));
        assert!(id.starts_with("dyn_"), "dynamic id expected: {row}");
        assert!(ids.insert(id.to_string()), "duplicate id {id}: {custom:?}");
        assert!(row["component"].is_string(), "{row}");
        assert!(row["parameter"].is_string(), "{row}");
    }
    let x = numeric
        .iter()
        .copied()
        .find(|row| row["component"] == "X")
        .expect("X component row")
        .clone();
    let depth = app.tabs[i].history.undo_stack.len();
    let changed = request(&mut app, json!({"op":"property","field":x["id"],"value":3}));
    assert_eq!(changed["ok"], true, "{changed}");
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
    let after = rows(&mut app);
    let value = after
        .iter()
        .find(|row| row["id"] == x["id"])
        .and_then(|row| row["value"].as_str())
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap();
    assert!((value - 3.0).abs() < 1e-6, "{value} {after:?}");
    let other = after
        .iter()
        .find(|row| row["id"] != x["id"] && row["kind"] == "number")
        .and_then(|row| row["value"].as_str())
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap();
    assert!((other - 20.0).abs() < 1e-6, "{other}");

    // The text a row prints is accepted back unchanged, even when the
    // drawing writes lengths as fractions.
    app.tabs[i].scene.session.document.header.linear_unit_format = 5;
    app.tabs[i].scene.session.document.header.linear_unit_precision = 4;
    let set = request(
        &mut app,
        json!({"op":"property","field":x["id"],"value":5.75}),
    );
    assert_eq!(set["ok"], true, "{set}");
    let printed = rows(&mut app)
        .iter()
        .find(|row| row["id"] == x["id"])
        .and_then(|row| row["value"].as_str())
        .map(str::to_owned)
        .unwrap();
    assert_eq!(printed, "5 3/4");
    let echoed = request(
        &mut app,
        json!({"op":"property","field":x["id"],"value":printed}),
    );
    assert_eq!(echoed["ok"], true, "{echoed}");
    let kept = rows(&mut app)
        .iter()
        .find(|row| row["id"] == x["id"])
        .cloned()
        .unwrap();
    assert_eq!(kept["value"], "5 3/4");
}

#[test]
fn control_property_sets_dynamic_visibility_with_tooltip() {
    use crate::scene::block_visibility;
    use document::entities::{Insert, Line};
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.define_block_raw(
        "VISIBILITY_TEST",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 5.0, 0.0, 0.0)),
            EntityType::Line(Line::from_coords(0.0, 3.0, 0.0, 5.0, 3.0, 0.0)),
        ],
    );
    let definition = scene.session.document.block_records.get("VISIBILITY_TEST").unwrap();
    let owner = definition.handle;
    let first = definition.entity_handles[0];
    let second = definition.entity_handles[1];
    let parameter =
        block_visibility::create(&mut scene.session.document, owner, Vector3::ZERO).unwrap();
    let other =
        block_visibility::add_state(&mut scene.session.document, parameter, "Other", 0).unwrap();
    assert_eq!(other, 1);
    block_visibility::set_visible(&mut scene.session.document, parameter, 0, &[second], false);
    block_visibility::set_visible(&mut scene.session.document, parameter, other, &[first], false);
    block_visibility::finish_editing(&mut scene.session.document, owner);
    let reference = scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "VISIBILITY_TEST",
        Vector3::ZERO,
    ))));
    let selected = request(&mut app, json!({"op":"select","type":"INSERT"}));
    assert_eq!(selected["ok"], true, "{selected}");
    assert_eq!(app.tabs[i].selected_handle, Some(reference));
    let depth = app.tabs[i].history.undo_stack.len();

    let changed = request(
        &mut app,
        json!({"op":"property","field":"dyn_visibility","value":"Other"}),
    );
    assert_eq!(changed["ok"], true, "{changed}");
    let doc = &app.tabs[i].scene.session.document;
    let EntityType::Insert(insert) = doc.get_entity(reference).unwrap() else {
        panic!("expected the block reference");
    };
    assert_ne!(insert.block_name, "VISIBILITY_TEST");
    let visible: Vec<_> = doc
        .entities_in_block(&insert.block_name)
        .filter(|entity| !entity.common().invisible)
        .collect();
    assert_eq!(visible.len(), 1);
    let EntityType::Line(line) = visible[0] else {
        panic!("expected the alternative line");
    };
    assert_eq!(line.start.y, 3.0);
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
    let row = OpenCADStudio::visibility_property(doc, reference).unwrap();
    let row = property_json(&row);
    assert_eq!(row["kind"], "choice");
    assert_eq!(row["value"], "Other");
    assert_eq!(row["options"], json!(["VisibilityState0", "Other"]));

    let invalid = request(
        &mut app,
        json!({"op":"property","field":"dyn_visibility","value":"Missing"}),
    );
    assert_eq!(invalid["code"], "invalid_choice", "{invalid}");
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
    assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
    let EntityType::Insert(insert) = app.tabs[i].scene.session.document.get_entity(reference).unwrap()
    else {
        panic!("expected the restored block reference");
    };
    assert_eq!(insert.block_name, "VISIBILITY_TEST");
    let row =
        OpenCADStudio::visibility_property(&app.tabs[i].scene.session.document, reference).unwrap();
    assert_eq!(property_json(&row)["value"], "VisibilityState0");
}
#[test]
fn selection_changes_are_published_to_the_event_stream() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let handle = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]
        ["handle"]
        .as_str()
        .unwrap()
        .to_string();
    let before = app.control_state()["selection_revision"].as_u64().unwrap();
    let selected = app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    assert_eq!(selected["ok"], true, "{selected}");
    let state = app.control_state();
    assert_eq!(
        state["selection_revision"].as_u64().unwrap(),
        before + 1,
        "selection revision should increment once: {state}"
    );
    assert!(
        state["selection"]
            .as_array()
            .unwrap()
            .contains(&json!(handle)),
        "{state}"
    );
    let events = app.control_request(json!({"op":"events"})).0;
    let last = events["events"].as_array().unwrap().last().unwrap();
    assert_eq!(last["kind"], "selection", "{events}");
    assert_eq!(last["document_id"], state["document_id"], "{events}");
    assert!(
        last["selection"]
            .as_array()
            .unwrap()
            .contains(&json!(handle)),
        "{events}"
    );
}

/// The counter is the only staleness signal a client has: it has to move on
/// every selection change made through the control surface, not only on the
/// ones that happened to pass through `automation_op`'s wrapper.
#[test]
fn a_control_select_moves_the_selection_revision_when_the_set_changes() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
    let lines: Vec<String> = request(&mut app, json!({"op":"query","type":"Line"}))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["handle"].as_str().unwrap().to_string())
        .collect();
    let revision =
        |app: &OpenCADStudio| app.control_state()["selection_revision"].as_u64().unwrap();

    let before = revision(&app);
    request(&mut app, json!({"op":"select","handles":[&lines[0]]}));
    let first = revision(&app);
    assert!(
        first > before,
        "the first select left the counter at {first}"
    );

    request(&mut app, json!({"op":"select","handles":[&lines[1]]}));
    let second = revision(&app);
    assert!(
        second > first,
        "the second select left the counter at {second}"
    );

    request(&mut app, json!({"op":"select","clear":true}));
    assert!(
        revision(&app) > second,
        "clearing the selection left the counter at {}",
        revision(&app)
    );
}

/// An object fed one at a time joins the set, as a click on it does.
#[test]
fn entity_input_at_a_selection_prompt_adds_the_object() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 0,0 2"}));
    request(&mut app, json!({"op":"run","cmd":"CIRCLE 20,0 2"}));
    let found = request(&mut app, json!({"op":"query","type":"Circle"}));
    let handles: Vec<String> =
        (0..2).map(|k| found["entities"][k]["handle"].as_str().unwrap().to_string()).collect();
    for command in ["REVOLVE", "EXTRUDE", "MOVE"] {
        request(&mut app, json!({"op":"select","clear":true}));
        request(&mut app, json!({"op":"start","cmd":command}));
        for (k, handle) in handles.iter().enumerate() {
            let fed = request(&mut app, json!({"op":"input","kind":"entity","handle":handle,"point":[2,0,0]}));
            assert_eq!(fed["ok"], true, "{command}: {fed}");
            assert_eq!(fed["state"]["selection"].as_array().unwrap().len(), k + 1, "{command}: {fed}");
        }
        let next = request(&mut app, json!({"op":"input","kind":"enter"}));
        assert_eq!(next["status"], "waiting_input", "{command}: {next}");
        request(&mut app, json!({"op":"cancel"}));
    }
}

/// A selection prompt used to take its set only from the scene selection:
/// a caller had to select first, then say "selection", and had no way to
/// name the handles it meant. `handles` on the input request closes that.
#[test]
fn selection_input_can_name_the_handles_the_prompt_should_receive() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let handle = request(&mut app, json!({"op":"query","type":"Line"}))["entities"][0]
        ["handle"]
        .as_str()
        .unwrap()
        .to_string();

    request(&mut app, json!({"op":"run","cmd":"ALIGN"}));
    let malformed = request(
        &mut app,
        json!({"op":"input","kind":"selection","handles":["NOTHEX"]}),
    );
    assert_eq!(malformed["ok"], false, "{malformed}");
    assert_eq!(malformed["code"], "invalid_handle", "{malformed}");
    let absent = request(
        &mut app,
        json!({"op":"input","kind":"selection","handles":["FFFF"]}),
    );
    assert_eq!(absent["ok"], false, "{absent}");
    assert_eq!(absent["code"], "entity_absent", "{absent}");

    let fed = request(
        &mut app,
        json!({"op":"input","kind":"selection","handles":[&handle]}),
    );
    assert_eq!(fed["ok"], true, "{fed}");
    request(&mut app, json!({"op":"input","kind":"enter"}));
    request(
        &mut app,
        json!({"op":"input","kind":"point","point":[0,0,0]}),
    );
    request(
        &mut app,
        json!({"op":"input","kind":"point","point":[5,5,0]}),
    );
    let applied = request(&mut app, json!({"op":"input","kind":"enter"}));
    assert_eq!(applied["ok"], true, "{applied}");

    let document = &app.tabs[app.active_tab].scene.session.document;
    let document::EntityType::Line(line) = document
        .get_entity(document::Handle::new(
            u64::from_str_radix(&handle, 16).unwrap(),
        ))
        .unwrap()
    else {
        panic!("expected the line");
    };
    assert_eq!(
        line.start,
        document::types::Vector3::new(5.0, 5.0, 0.0),
        "the alignment translated the named handle, not the scene selection"
    );
}

/// A pick with no command running applies the two rules a pick has: a
/// plain click adds to the set, Shift-click takes away. The audit
/// recorded Shift-click as "not additive" and a plain click as
/// replacing the set — the first is what Shift means, the second would
/// be a defect, so both are pinned here.
#[test]
fn plain_clicks_accumulate_and_shift_click_removes() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    for y in [0.0, 4.0, 8.0] {
        request(
            &mut app,
            json!({"op":"run","cmd":format!("LINE 0,{y} 10,{y}")}),
        );
    }
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 900.0);
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(-2.0, -2.0, 0.0),
        glam::DVec3::new(12.0, 10.0, 0.0),
        1600.0 / 900.0,
    );
    let click = |app: &mut OpenCADStudio, y: f64, modifiers: &str| {
        let r = request(
            app,
            json!({"op":"click","point":[2.0,y,0.0],"modifiers":modifiers}),
        );
        assert_eq!(r["ok"], true, "{r}");
        app.tabs[app.active_tab]
            .scene
            .selected_handles_in_order()
            .len()
    };
    assert_eq!(click(&mut app, 0.0, ""), 1, "the first plain click picks");
    assert_eq!(click(&mut app, 4.0, ""), 2, "a second plain click adds");
    assert_eq!(click(&mut app, 0.0, "shift"), 1, "Shift-click takes away");
    assert_eq!(
        click(&mut app, 8.0, "shift"),
        1,
        "Shift-click on an unselected line leaves the set alone"
    );
    assert_eq!(
        click(&mut app, 8.0, ""),
        2,
        "the set accumulates afterwards"
    );

    // PICKADD 0 swaps the plain pick's rule to replace, and Shift becomes
    // the toggle that puts an unselected object into the set.
    app.prefs.pick_add = false;
    assert_eq!(click(&mut app, 0.0, ""), 1, "PICKADD 0 replaces");
    assert_eq!(
        click(&mut app, 4.0, "shift"),
        2,
        "PICKADD 0 Shift-click adds an unselected line"
    );
    assert_eq!(
        click(&mut app, 4.0, "shift"),
        1,
        "and the next one takes it back"
    );
}

/// A region capture frames the camera from `bounds`; without them there is
/// nothing to frame and the frame silently stays where the last one left
/// it, which reads as "bounds were ignored". The shape is refused up front,
/// before the GUI check, so a headless caller gets the reason too.
#[test]
fn a_region_capture_without_bounds_is_refused_by_name() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let r = request(
        &mut app,
        json!({"op":"capture","path":"x.png","view":"region"}),
    );
    assert_eq!(r["ok"], false, "{r}");
    assert_eq!(r["code"], "invalid_request", "{r}");
    let r = request(
        &mut app,
        json!({"op":"capture","path":"x.png","view":"region","bounds":[-1,-1,1,1]}),
    );
    assert_eq!(
        r["code"], "gui_required",
        "well-formed, only the window is missing: {r}"
    );
}
