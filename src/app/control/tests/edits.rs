//! Transforms, undo reports, selection sets and command settings.

use super::*;

/// An unknown `entities_transform` action must come back as a clean
/// validation error. Pre-fix it reached
/// `unreachable!("validated by transform()")` (entities.rs:476) and
/// killed the whole process — over REST, MCP and `--serve` alike —
/// because validation lived inside the `transform` closure, which the
/// dispatch match only invokes from some of its arms.
#[test]
fn entities_transform_rejects_unknown_actions_without_panicking() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    let handle = lines["entities"][0]["handle"].as_str().unwrap().to_string();

    // Not one of the six whitelisted actions.
    let rejected = request(
        &mut app,
        json!({
            "op":"entities_transform",
            "handles":[handle],
            "action":"explode"
        }),
    );
    assert_eq!(rejected["code"], "invalid_action", "{rejected}");

    // Whitespace-only is unknown too — not a panic.
    let blank = request(
        &mut app,
        json!({
            "op":"entities_transform",
            "handles":[handle],
            "action":"   "
        }),
    );
    assert_eq!(blank["code"], "invalid_action", "{blank}");

    // A valid action is matched case- and whitespace-insensitively.
    let moved = request(
        &mut app,
        json!({
            "op":"entities_transform",
            "handles":[handle],
            "action":" move ",
            "vector":[5,0,0]
        }),
    );
    assert_eq!(moved["ok"], true, "{moved}");
}

/// `clip` answers with the lists of what it did, on the default whole space.
#[test]
fn clip_cuts_a_line_and_lists_it() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE -50,50 150,50 "}));
    let clipped = request(
        &mut app,
        json!({"op":"clip","boundary":{"rectangle":[0,0,100,100]},"keep":"inside"}),
    );
    assert_eq!(clipped["ok"], true, "{clipped}");
    assert_eq!(clipped["result"]["applied"], true, "{clipped}");
    assert_eq!(clipped["result"]["cut"].as_array().unwrap().len(), 1, "{clipped}");
}

/// An object without a closed boundary is refused in the reply, with no
/// window behind which the client's next step would wait (#5917).
#[test]
fn hatch_on_an_open_object_fails_in_the_reply() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE -50,50 150,50 "}));
    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    let line = lines["entities"][0]["handle"].as_str().unwrap().to_string();
    let message = crate::tr!("hatch-cmd", "no-valid-boundary").to_string();

    // As the prompt stands (pick a point), and in its Select objects.
    for option in [None, Some("S")] {
        request(&mut app, json!({"op":"start","cmd":"HATCH"}));
        if let Some(option) = option {
            request(&mut app, json!({"op":"input","kind":"token","text":option}));
        }
        let picked = request(
            &mut app,
            json!({"op":"input","kind":"selection","handles":[line]}),
        );
        assert_eq!(picked["status"], "failed", "{picked}");
        assert_eq!(picked["error"], json!(message), "{picked}");
        assert!(picked["state"]["modal"].is_null(), "{picked}");
        assert_eq!(picked["state"]["command"]["name"], "HATCH", "{picked}");
        request(&mut app, json!({"op":"cancel"}));
    }

    let once = request(&mut app, json!({"op":"command","name":"HATCH","handles":[line]}));
    assert_eq!(once["code"], "command_error", "{once}");
    assert_eq!(once["error"], json!(message), "{once}");
    assert!(app.active_modal.is_none());
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
}

fn panel_row_text(app: &OpenCADStudio, label: &str) -> String {
    app.tabs[app.active_tab]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find(|property| property.label == label)
        .map(|property| match &property.value {
            crate::scene::model::object::PropValue::EditText(value)
            | crate::scene::model::object::PropValue::EditNumber(value, _) => value.clone(),
            other => format!("{other:?}"),
        })
        .unwrap_or_else(|| panic!("no {label} row on the panel"))
}

/// A transform keeps the selection, so the grip overlay and the Properties
/// rows must be rebuilt from the moved entity instead of going on
/// describing the place it occupied when the selection was made. Both are
/// fed by one snapshot, so a transform that forgets the rebuild leaves the
/// viewport drawing handles (and the palette reporting a position) for
/// geometry that is no longer there.
#[test]
fn a_transform_rebuilds_the_selected_grips_and_panel() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    let line = lines["entities"][0]["handle"].as_str().unwrap().to_string();
    let defined = request(
        &mut app,
        json!({
            "op":"block_define",
            "name":"PARITY",
            "handles":[line],
            "base":[0,0,0],
            "insert_at":[0,0,0]
        }),
    );
    assert_eq!(defined["ok"], true, "{defined}");
    let insert = defined["result"]["insert"].as_str().unwrap().to_string();
    let selected = request(&mut app, json!({"op":"select","handles":[insert]}));
    assert_eq!(selected["ok"], true, "{selected}");

    let before = request(&mut app, json!({"op":"grips"}));
    assert_eq!(
        before["grips"][0]["point"][0].as_f64(),
        Some(0.0),
        "{before}"
    );

    let moved = request(
        &mut app,
        json!({
            "op":"entities_transform",
            "handles":[insert],
            "action":"move",
            "vector":[25,0,0]
        }),
    );
    assert_eq!(moved["ok"], true, "{moved}");

    let after = request(&mut app, json!({"op":"grips"}));
    assert_eq!(
        after["grips"][0]["point"][0].as_f64(),
        Some(25.0),
        "the grip must follow the moved insert: {after}"
    );

    // Compared against its own rebuild: a panel left behind by the
    // transform no longer matches what the document says right now.
    let stale = panel_row_text(&app, "Position X");
    app.refresh_properties();
    let fresh = panel_row_text(&app, "Position X");
    assert_eq!(stale, fresh, "Position X must describe the moved insert");
}

/// Undo answers with what the step changed. An array is one step that
/// removes every copy it made, and the response has to name them so a
/// script can see what the step did without re-reading the drawing.
#[test]
fn undo_of_an_array_names_the_copies_it_removed() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    let line = lines["entities"][0]["handle"].as_str().unwrap().to_string();
    let defined = request(
        &mut app,
        json!({
            "op":"block_define",
            "name":"PARITY",
            "handles":[line],
            "base":[0,0,0],
            "insert_at":[0,0,0]
        }),
    );
    assert_eq!(defined["ok"], true, "{defined}");
    let insert = defined["result"]["insert"].as_str().unwrap().to_string();
    let arrayed = request(
        &mut app,
        json!({
            "op":"entities_transform",
            "handles":[insert],
            "action":"array",
            "rows":1,
            "columns":3,
            "column_spacing":20
        }),
    );
    assert_eq!(arrayed["ok"], true, "{arrayed}");
    let created = arrayed["result"]["created"].as_array().unwrap();
    assert_eq!(created.len(), 2, "{arrayed}");

    let undo = request(&mut app, json!({"op":"undo"}));
    let changes = undo["changes"]
        .as_array()
        .unwrap_or_else(|| panic!("undo must name what it changed: {undo}"));
    for handle in created {
        assert!(
            changes.iter().any(|change| change["handle"] == *handle),
            "the undo must report copy {handle}: {undo}"
        );
    }
}

/// An undo that restores a document-level snapshot — turning entities
/// into a block definition touches the block table — changes entity
/// geometry through a path the journal cannot diff. The step still knows
/// exactly which entities it added and removed, and the response must
/// carry them instead of answering `changes: null`.
#[test]
fn undo_of_a_definition_step_names_the_handles_it_restored() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    let line = lines["entities"][0]["handle"].as_str().unwrap().to_string();
    let defined = request(
        &mut app,
        json!({
            "op":"block_define",
            "name":"PARITY",
            "handles":[line],
            "base":[0,0,0],
            "insert_at":[0,0,0]
        }),
    );
    assert_eq!(defined["ok"], true, "{defined}");
    let insert = defined["result"]["insert"].as_str().unwrap().to_string();

    let undo = request(&mut app, json!({"op":"undo"}));
    let changes = undo["changes"]
        .as_array()
        .unwrap_or_else(|| panic!("undo must name what it changed: {undo}"));
    assert!(
        changes.iter().any(|change| change["handle"] == *insert),
        "the undo must report the erased insert {insert}: {undo}"
    );
    assert!(
        changes.iter().any(|change| change["handle"] == *line),
        "the undo must report the restored line {line}: {undo}"
    );
}

/// Only a request that is executing records a history step's account.
/// An interactive request parks its slot open while the person at the
/// screen works, and an undo they take then is not that request's doing.
#[test]
fn a_history_step_records_nothing_when_no_request_is_routing() {
    let mut app = OpenCADStudio::new_for_test();
    let changes = || vec![(document::Handle::new(1), crate::scene::ChangeKind::Modified)];
    app.control.note_history_changes(changes());
    assert!(
        app.control.take_history_changes().is_none(),
        "an undo at the screen has no response to answer"
    );
    app.control.routing = true;
    app.control.note_history_changes(changes());
    assert_eq!(
        app.control
            .take_history_changes()
            .map(|changes| changes.len()),
        Some(1)
    );
}

/// Recalling a saved set replaces the selection, so the grip overlay has
/// to describe the set that is selected now — it is the same snapshot the
/// viewport paints and a drag aims from.
#[test]
fn loading_a_selection_set_rebuilds_the_grips() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    let first = app.control_request(json!({"op":"query","type":"Line"})).0["entities"][0]
        ["handle"]
        .as_str()
        .unwrap()
        .to_string();
    request(&mut app, json!({"op":"run","cmd":"LINE 20,0 30,0"}));
    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    let second = lines["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entity| entity["handle"].as_str())
        .find(|handle| **handle != first)
        .unwrap()
        .to_string();

    let selected = request(&mut app, json!({"op":"select","handles":[first]}));
    assert_eq!(selected["ok"], true, "{selected}");
    let before = request(&mut app, json!({"op":"grips"}));
    assert_eq!(
        before["grips"][0]["point"][0].as_f64(),
        Some(0.0),
        "{before}"
    );

    let saved = request(
        &mut app,
        json!({"op":"selection_set_save","name":"SECOND","handles":[second]}),
    );
    assert_eq!(saved["ok"], true, "{saved}");
    let loaded = request(&mut app, json!({"op":"selection_set_load","name":"SECOND"}));
    assert_eq!(loaded["ok"], true, "{loaded}");

    let after = request(&mut app, json!({"op":"grips"}));
    assert_eq!(
        after["grips"][0]["point"][0].as_f64(),
        Some(20.0),
        "the grips must belong to the set that is selected now: {after}"
    );
}

fn two_line_handles(app: &mut OpenCADStudio) -> Vec<String> {
    request(app, json!({"op":"new"}));
    request(app, json!({"op":"run","cmd":"LINE 0,0 10,0"}));
    request(app, json!({"op":"run","cmd":"LINE 0,5 10,5"}));
    let lines = app.control_request(json!({"op":"query","type":"Line"})).0;
    lines["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| entity["handle"].as_str().unwrap().to_string())
        .collect()
}

fn handle_of(hex: &str) -> document::Handle {
    document::Handle::new(u64::from_str_radix(hex, 16).unwrap())
}

/// A set saved by the op is in the drawing, where NAMEDSEL and a save
/// of the file find it.
#[test]
fn a_set_saved_by_the_op_is_in_the_drawing() {
    let mut app = OpenCADStudio::new_for_test();
    let handles = two_line_handles(&mut app);
    let saved = request(
        &mut app,
        json!({"op":"selection_set_save","name":"frame-set","handles":handles}),
    );
    assert_eq!(saved["ok"], true, "{saved}");
    assert_eq!(saved["result"]["count"], 2, "{saved}");
    let stored = app.tabs[app.active_tab].scene.named_selection("FRAME-SET");
    assert_eq!(
        stored.map(|(_, members)| members),
        Some(handles.iter().map(|hex| handle_of(hex)).collect())
    );
}

#[test]
fn the_load_op_reads_a_set_saved_by_namedsel() {
    let mut app = OpenCADStudio::new_for_test();
    let handles = two_line_handles(&mut app);
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE FRAME {}", handles[0]));
    let loaded = request(&mut app, json!({"op":"selection_set_load","name":"frame"}));
    assert_eq!(loaded["ok"], true, "{loaded}");
    assert_eq!(loaded["result"]["selected"], 1, "{loaded}");
    assert_eq!(loaded["result"]["name"], "FRAME", "{loaded}");
    let selected: Vec<document::Handle> = app.tabs[app.active_tab]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, _)| handle)
        .collect();
    assert_eq!(selected, [handle_of(&handles[0])]);
}

#[test]
fn the_save_op_is_one_undo_step() {
    let mut app = OpenCADStudio::new_for_test();
    let handles = two_line_handles(&mut app);
    request(
        &mut app,
        json!({"op":"selection_set_save","name":"A","handles":handles}),
    );
    assert!(app.tabs[app.active_tab]
        .scene
        .named_selection("A")
        .is_some());
    assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
    assert!(app.tabs[app.active_tab]
        .scene
        .named_selection("A")
        .is_none());
    assert_eq!(
        app.tabs[app.active_tab].scene.session.document.entities().count(),
        2
    );
}

#[test]
fn the_save_op_refuses_a_bad_name_or_no_objects() {
    let mut app = OpenCADStudio::new_for_test();
    let handles = two_line_handles(&mut app);
    let bad = request(
        &mut app,
        json!({"op":"selection_set_save","name":"A B","handles":handles}),
    );
    assert_eq!(bad["code"], "invalid_value", "{bad}");
    let none = request(
        &mut app,
        json!({"op":"selection_set_save","name":"A","handles":["FFFFF"]}),
    );
    assert_eq!(none["code"], "entity_absent", "{none}");
    assert!(app.tabs[app.active_tab].scene.named_selections().is_empty());
}

/// An attributed placement that raises the insertion form has no command
/// line left to type into, so the form's rows answer through actions.
#[test]
fn the_attribute_form_is_answerable_through_actions() {
    use crate::app::insert_attributes_tests::{
        askable, define, park_insert, placed_attributes,
    };
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let i = app.active_tab;
    define(
        &mut app,
        i,
        "ATTDIA_SCRIPT",
        vec![
            askable("WIDTH", "Width", "100"),
            askable("HEIGHT", "", "20"),
        ],
    );
    park_insert(&mut app, i, "ATTDIA_SCRIPT");
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::InsertAttributes),
        "the placement is parked on the form"
    );

    let missed = request(
        &mut app,
        json!({"op":"action","request_id":"miss","name":"dialog_answer","tag":"DEPTH","value":"9"}),
    );
    assert_eq!(
        missed["ok"], false,
        "a row the form never asked for is refused: {missed}"
    );

    let answered = request(
        &mut app,
        json!({"op":"action","request_id":"answer","name":"dialog_answer","tag":"HEIGHT","value":"48"}),
    );
    assert_eq!(answered["ok"], true, "{answered}");
    let ok = request(
        &mut app,
        json!({"op":"action","request_id":"ok","name":"dialog_ok"}),
    );
    assert_eq!(ok["ok"], true, "{ok}");
    assert_eq!(
        placed_attributes(&app, i, "ATTDIA_SCRIPT"),
        vec![
            ("WIDTH".to_string(), "100".to_string()),
            ("HEIGHT".to_string(), "48".to_string()),
        ],
        "the answered row takes the script's value, the other keeps its default"
    );
}

#[test]
fn a_declined_attribute_form_drops_the_placement() {
    use crate::app::insert_attributes_tests::{
        askable, define, park_insert, placed_attributes,
    };
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let i = app.active_tab;
    define(&mut app, i, "ATTDIA_SHRUG", vec![askable("TAG1", "", "7")]);
    park_insert(&mut app, i, "ATTDIA_SHRUG");

    let declined = request(
        &mut app,
        json!({"op":"action","request_id":"decline","name":"dialog_cancel"}),
    );
    assert_eq!(declined["ok"], true, "{declined}");
    assert_eq!(app.active_modal, None, "and the form is gone");
    assert!(
        placed_attributes(&app, i, "ATTDIA_SHRUG").is_empty(),
        "a declined form drops the placement"
    );
}

#[test]
fn plot_op_meshes_the_solids_an_open_left_waiting() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    let vertices = [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
        [0.0, 0.0, 10.0],
        [10.0, 0.0, 10.0],
        [10.0, 10.0, 10.0],
        [0.0, 10.0, 10.0],
    ];
    let faces = [
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![2, 3, 7, 6],
        vec![0, 4, 7, 3],
        vec![1, 2, 6, 5],
    ];
    let body = ocs_solid::model::faceted_solid(&vertices, &faces).expect("box solid");
    let solid = crate::entities::acis_import::painted_body_entity(&body, None, &[], false)
        .expect("box entity");
    let i = app.active_tab;
    let handle = app.tabs[i].scene.session.document.add_entity(solid).expect("added");
    // As an interactive open leaves a heavy solid to the background job.
    app.tabs[i].scene.models.pending_meshes.insert(handle);
    let svg = std::env::temp_dir().join(format!("ocs-plot-waiting-{}.svg", std::process::id()));
    let response = request(&mut app, json!({"op":"plot","path":svg.to_string_lossy()}));
    let _ = std::fs::remove_file(&svg);
    assert_eq!(response["status"], "completed", "{response}");
    assert!(!app.tabs[i].scene.has_pending_meshes(), "meshed before the plot read the meshes");
    assert!(app.tabs[i].scene.models.meshes.contains_key(&handle));
}

#[test]
fn plot_op_model_defaults_to_fit_when_scale_and_fit_are_omitted() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op":"new"}));
    request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,100"}));
    // A previous non-fit preference must not leak into an API request whose
    // documented default is fit when neither scale nor fit is supplied.
    app.plot_ui.plot_dialog.fit_to_paper = false;
    app.plot_ui.plot_dialog.scale = "1000:1".into();
    let svg = std::env::temp_dir().join(format!("ocs-fit-default-{}.svg", std::process::id()));
    let response = request(&mut app, json!({"op":"plot","path":svg.to_string_lossy()}));
    assert_eq!(response["status"], "completed", "{response}");
    let svg_text = std::fs::read_to_string(&svg).expect("SVG written");
    let document = roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
    let root = document.root_element();
    let view_box = root
        .attribute("viewBox")
        .expect("viewBox")
        .split_whitespace()
        .map(|v| v.parse::<f64>().unwrap())
        .collect::<Vec<_>>();
    let (width, height) = (view_box[2], view_box[3]);
    let mut checked = 0;
    for path in root
        .descendants()
        .filter(|node| node.tag_name().name() == "path")
    {
        let d = path.attribute("d").expect("path data");
        let normalized = d.replace(['M', 'L', 'Z'], " ");
        let coordinates = normalized
            .split_whitespace()
            .map(|v| v.parse::<f64>().expect("numeric path coordinate"))
            .collect::<Vec<_>>();
        for pair in coordinates.as_chunks::<2>().0 {
            assert!(
                pair[0] >= -0.01 && pair[0] <= width + 0.01,
                "x={} width={width}",
                pair[0]
            );
            assert!(
                pair[1] >= -0.01 && pair[1] <= height + 0.01,
                "y={} height={height}",
                pair[1]
            );
            checked += 1;
        }
    }
    assert!(checked > 0);
    let fitted_line = svg_text
        .lines()
        .find(|line| line.starts_with("<path"))
        .expect("fitted line")
        .to_owned();
    let _ = std::fs::remove_file(&svg);

    // An explicit non-fit request must not be replaced by the default.
    app.plot_ui.plot_dialog.fit_to_paper = true;
    app.plot_ui.plot_dialog.scale = "1000:1".into();
    let explicit =
        std::env::temp_dir().join(format!("ocs-fit-explicit-{}.svg", std::process::id()));
    let response = request(
        &mut app,
        json!({"op":"plot","path":explicit.to_string_lossy(),"fit":false}),
    );
    assert_eq!(response["status"], "completed", "{response}");
    let explicit_text = std::fs::read_to_string(&explicit).expect("explicit SVG written");
    let explicit_line = explicit_text
        .lines()
        .find(|line| line.starts_with("<path"))
        .expect("explicit non-fit line");
    assert_ne!(explicit_line, fitted_line);
    let _ = std::fs::remove_file(&explicit);
}

/// The plot op enters each sheet as the plot dialog does, so a title
/// block's `%<\AcVar ctab>%` shows the sheet being plotted.
#[test]
fn a_ctab_field_plots_as_its_sheet_name_through_the_plot_op() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    document.add_layout("06").expect("layout 06");
    let host = document
        .add_entity_to_layout(
            document::EntityType::MText(Box::new(document::entities::MText::new())),
            "06",
        )
        .expect("title block text");
    crate::entities::field::set_text_field(
        document,
        host,
        Some((r"\AcVar ctab".into(), vec![])),
        "Model",
    );

    let svg = std::env::temp_dir().join(format!("ocs-ctab-sheet-{}.svg", std::process::id()));
    let response = request(
        &mut app,
        json!({"op":"plot","layout":"06","path":svg.to_string_lossy()}),
    );
    assert_eq!(response["status"], "completed", "{response}");
    let shown = match app.tabs[i].scene.session.document.get_entity(host) {
        Some(document::EntityType::MText(m)) => m.value.clone(),
        other => panic!("expected the MText, got {other:?}"),
    };
    assert_eq!(shown, "06", "the sheet plotted is the CTAB the field reads");
    let _ = std::fs::remove_file(&svg);
}

/// `area:"window"` on a named layout. The request's rect is explicit and
/// must survive the stored page setup load: a layout's own (older or lost)
/// window may not swallow a field request.
#[test]
fn a_window_plot_reaches_a_named_layout() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    assert_eq!(
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,100"}))["status"],
        "completed"
    );
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let _ = app.run_command_line("MSPACE");
    let _ = app.run_command_line("ZOOM EXTENTS");
    let _ = app.run_command_line("PSPACE");

    let svg =
        std::env::temp_dir().join(format!("ocs-layout-window-{}.svg", std::process::id()));
    let response = request(
        &mut app,
        json!({
            "op":"plot",
            "layout":"Layout1",
            "path":svg.to_string_lossy(),
            "area":"window",
            "window":[5,5,290,200]
        }),
    );
    assert_eq!(response["status"], "completed", "{response}");
    assert_eq!(response["result"]["page_sizes"], json!([[297.0, 210.0]]));
    let svg_text = std::fs::read_to_string(&svg).expect("window SVG");
    roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
    let clip = svg_text
        .lines()
        .find(|line| line.contains("clipPath") || line.contains("clip-path"))
        .map(|line| line.trim().to_string())
        .unwrap_or_else(|| panic!("clip from the requested window: {svg_text}"));
    assert!(clip.contains("width=\"285\""), "{clip}");
    assert!(clip.contains("height=\"195\""), "{clip}");
    roxmltree::Document::parse(&svg_text).expect("well-formed SVG");
    assert!(
        svg_text.lines().any(|line| line.starts_with("<path")),
        "the viewport reaches the model content: {svg_text}"
    );
    let _ = std::fs::remove_file(&svg);
}
/// A BLOCK_RECORD whose stored `entity_handles` no longer resolve against
/// the entity table (an import that renumbered handles after the lists
/// were built) must not silently drop the layout's whole content: the
/// stored list is a hint, and ownership keeps the real viewports.
#[test]
fn a_stale_block_record_list_still_plots_layout_content() {
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    assert_eq!(
        request(&mut app, json!({"op":"run","cmd":"LINE 0,0 100,100"}))["status"],
        "completed"
    );
    let i = app.active_tab;
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Layout1".into())));
    let _ = app.run_command_line("MSPACE");
    let _ = app.run_command_line("ZOOM EXTENTS");
    let _ = app.run_command_line("PSPACE");

    // The healthy layout first: the model content lands in the viewport.
    let healthy = std::env::temp_dir().join(format!(
        "ocs-layout-record-healthy-{}.svg",
        std::process::id()
    ));
    let response = request(
        &mut app,
        json!({"op":"plot","layout":"Layout1","path":healthy.to_string_lossy(),"area":"layout"}),
    );
    assert_eq!(response["status"], "completed", "{response}");
    let healthy_text = std::fs::read_to_string(&healthy).expect("healthy SVG");
    assert!(
        healthy_text.lines().any(|line| line.starts_with("<path")),
        "the healthy viewport must carry model content: {healthy_text}"
    );
    let _ = std::fs::remove_file(&healthy);
    let healthy_paths = healthy_text
        .lines()
        .filter(|line| line.starts_with("<path"))
        .collect::<Vec<_>>();

    // Corrupt the stored list the way the renumbering report observed:
    // non-empty, but resolvable nowhere in the entity table. A create +
    // delete round-trip bumps the paper cache's epoch so the plot reads
    // the corrupted list again; the document content itself is unchanged.
    let scene = &mut app.tabs[i].scene;
    let viewport_owner = scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Viewport(vp) => Some(vp.common.owner_handle),
            _ => None,
        })
        .expect("Layout1 carries a content viewport");
    let record = scene
        .session.document
        .block_records
        .iter_mut()
        .find(|record| record.handle == viewport_owner)
        .expect("the owning block record");
    record.entity_handles = vec![document::Handle::new(404)];
    let bump = request(
        &mut app,
        json!({"op":"entities_create","entities":[{"type":"Point","location":[900,900]}]}),
    );
    assert_eq!(bump["ok"], true, "{bump}");
    let scratch = bump["result"]["handles"][0].as_str().unwrap().to_string();
    let erased = request(
        &mut app,
        json!({"op":"entities_delete","handles":[scratch]}),
    );
    assert_eq!(erased["ok"], true, "{erased}");

    let stale = std::env::temp_dir().join(format!(
        "ocs-layout-record-stale-{}.svg",
        std::process::id()
    ));
    let response = request(
        &mut app,
        json!({"op":"plot","layout":"Layout1","path":stale.to_string_lossy(),"area":"layout"}),
    );
    assert_eq!(response["status"], "completed", "{response}");
    let stale_text = std::fs::read_to_string(&stale).expect("stale SVG");
    let mut stale_paths = stale_text
        .lines()
        .filter(|line| line.starts_with("<path"))
        .collect::<Vec<_>>();
    let mut healthy_paths = healthy_paths;
    healthy_paths.sort();
    stale_paths.sort();
    assert_eq!(
        healthy_paths, stale_paths,
        "the stale record list must not drop the viewport content"
    );
    let _ = std::fs::remove_file(&stale);
}

#[test]
fn panel_ui_automation_edits_and_resets_only_the_form() {
    use ocs_plugin_api::dialog::{DialogControl, PanelDef};

    let mut app = OpenCADStudio::new_for_test();
    // The panel's button runs a drawing command: refused on the start page.
    app.tabs[0].is_start = false;
    let panel_id = "cvifc.ifc_h_properties";
    let panel = PanelDef::new(panel_id, "IFC properties")
        .with_control(DialogControl::Number {
            id: "SegmentLength".into(),
            label: "SegmentLength".into(),
            default: 100.0,
            min: None,
            max: None,
            step: None,
        })
        .with_control(DialogControl::Button {
            id: "apply".into(),
            label: "Apply".into(),
            action: Some("CVI_IFC_PANEL_APPLY".into()),
            align_h: None,
            width: None,
        });
    let mut state = crate::ui::window::plugin_panel::PluginPanelState::from_def(panel);
    state.owner_plugin_id = Some("opencad.civil_ifc".into());
    app.plugin_panels.insert(panel_id.into(), state);
    let before = app.tabs[0].scene.session.document.clone();
    let before_undo = app.tabs[0].history.undo_stack.len();

    let response = request(
        &mut app,
        json!({
            "op": "panel_input",
            "panel_id": panel_id,
            "control_id": "SegmentLength",
            "text": "101.5",
        }),
    );
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(
        app.plugin_panels[panel_id]
            .text_values
            .get("SegmentLength")
            .map(String::as_str),
        Some("101.5"),
    );
    assert_eq!(app.tabs[0].scene.session.document, before);
    assert_eq!(app.tabs[0].history.undo_stack.len(), before_undo);

    let response = request(
        &mut app,
        json!({
            "op": "panel_button",
            "panel_id": panel_id,
            "control_id": "reset",
        }),
    );
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(
        app.plugin_panels[panel_id]
            .text_values
            .get("SegmentLength")
            .map(String::as_str),
        Some("100"),
    );
    assert_eq!(
        app.plugin_panels[panel_id].owner_plugin_id.as_deref(),
        Some("opencad.civil_ifc"),
    );
    let declared_action =
        OpenCADStudio::panel_button_action(&app.plugin_panels[panel_id].def.controls, "apply");
    assert_eq!(declared_action.as_deref(), Some("CVI_IFC_PANEL_APPLY"));
    assert_eq!(app.tabs[0].scene.session.document, before);
    assert_eq!(app.tabs[0].history.undo_stack.len(), before_undo);

    let response = request(
        &mut app,
        json!({
            "op": "panel_button",
            "panel_id": panel_id,
            "control_id": "apply",
        }),
    );
    // The button runs its command; no plugin is loaded here to know it.
    assert_eq!(response["ok"], false, "{response}");
    assert!(response.to_string().contains("CVI_IFC_PANEL_APPLY"), "{response}");
    assert_eq!(app.tabs[0].scene.session.document, before);
    assert_eq!(app.tabs[0].history.undo_stack.len(), before_undo);
}

#[test]
fn script_run_executes_lines_collapses_undo_and_reports_handles() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op": "new"}));
    let steps = |app: &OpenCADStudio| app.tabs[app.active_tab].history.undo_stack.step_labels(None).len();
    let before_undo = steps(&app);
    let entities = |app: &OpenCADStudio| app.tabs[app.active_tab].scene.session.document.entities().count();
    let before_entities = entities(&app);

    let reply = request(
        &mut app,
        json!({
            "op": "script_run",
            "lines": [
                "; comment line",
                "LINE 0,0 10,0",
                "CIRCLE 5,5 2"
            ]
        }),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["result"]["executed_lines"], 2, "{reply}");
    assert_eq!(reply["result"]["created"], 2, "{reply}");
    assert_eq!(reply["result"]["handles"].as_array().unwrap().len(), 2);
    assert_eq!(steps(&app), before_undo + 1, "multi-line script must collapse into one undo step");
    // That step takes back both lines (#5328).
    request(&mut app, json!({"op": "undo"}));
    assert_eq!(entities(&app), before_entities);
    request(&mut app, json!({"op": "redo"}));

    let failed = request(
        &mut app,
        json!({
            "op": "script_run",
            "script": "NONEXISTENT_SCRIPT_CMD\nCIRCLE 20,20 3"
        }),
    );
    assert_eq!(failed["ok"], false, "{failed}");
    assert_eq!(failed["code"], "script_error", "{failed}");
    assert_eq!(failed["executed_lines"], 1, "{failed}");
}

#[test]
fn command_dispatches_registered_commands_with_typed_args_and_handles() {
    let mut app = OpenCADStudio::new_for_test();
    request(&mut app, json!({"op": "new"}));

    let circle = request(
        &mut app,
        json!({
            "op": "command",
            "name": "CIRCLE",
            "args": [[5, 5], 3]
        }),
    );
    assert_eq!(circle["ok"], true, "{circle}");
    assert_eq!(circle["result"]["created"], 1, "{circle}");
    let handle_str = circle["result"]["handles"][0].as_str().unwrap().to_string();

    let moved = request(
        &mut app,
        json!({
            "op": "command",
            "name": "MOVE",
            "handles": [handle_str],
            "args": [[0, 0], [10, 0]]
        }),
    );
    assert_eq!(moved["ok"], true, "{moved}");

    let h = document::Handle::new(u64::from_str_radix(&handle_str, 16).unwrap());
    match app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(h)
        .expect("circle exists")
    {
        document::EntityType::Circle(c) => {
            assert!((c.center.x - 15.0).abs() < 1e-6, "center={:?}", c.center);
            assert!((c.center.y - 5.0).abs() < 1e-6, "center={:?}", c.center);
        }
        other => panic!("expected Circle, got {other:?}"),
    }
}

// The Design Center's content is exposed read-only through the control
// protocol, so a script can discover what the open window lists.
mod design_center_query_tests {
    use super::*;

    #[test]
    fn design_center_query_reports_the_open_window() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
        let absent = request(&mut app, json!({"op":"design_center"}));
        assert_eq!(absent["code"], "no_modal");

        let opened = request(&mut app, json!({"op":"run","cmd":"ADCENTER"}));
        assert_eq!(opened["ok"], true, "{opened}");
        let view = request(&mut app, json!({"op":"design_center"}));
        assert_eq!(view["ok"], true, "{view}");
        assert!(view["sources"].as_array().is_some_and(|sources| !sources.is_empty()));
        assert_eq!(view["kind"], "LAYER");
        assert!(view["items"].as_array().is_some_and(|items| !items.is_empty()));
    }
}

// Automation state reports the user-facing command name even when the
// shared object picker is answering that command's Select objects prompt.
mod picker_command_name_tests {
    use super::*;
    use super::request;

    #[test]
    fn arraypolar_reports_arraypolar_in_automation_state() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
        let started = request(&mut app, json!({"op":"start","cmd":"ARRAYPOLAR"}));
        assert_eq!(started["ok"], true, "{started}");
        let state = request(&mut app, json!({"op":"state"}));
        assert_eq!(
            state["command"]["name"], "ARRAYPOLAR",
            "state must name the command the client started: {state}"
        );
        assert_eq!(
            state["command"]["prompt"], "ARRAYPOLAR  Select objects:",
            "{state}"
        );
    }
}

// The bridge sysvar reader exposes the drawing settings the tutorial uses:
// drafting toggles, unit formats and dimension-style variables.
mod sysvar_read_tests {
    use super::*;
    use super::request;

    /// OSMODE is the running object snaps, in both directions.
    #[test]
    fn osmode_is_what_the_status_bar_shows() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
        app.snapper.enabled = [crate::snap::SnapType::Midpoint].into_iter().collect();
        app.snapper.snap_enabled = true;
        let r = request(&mut app, json!({"op":"sysvar","get":["osmode"]}));
        assert_eq!(r["result"]["values"]["osmode"], 2, "{r}");
        let r = request(&mut app, json!({"op":"sysvar","set":{"osmode":3}}));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(app.snapper.enabled.len(), 2, "end and middle points");
    }

    #[test]
    fn tutorial_sysvars_are_readable_through_the_bridge() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
        let names = [
            "orthomode", "attdia", "attreq", "attmode", "dimassoc",
            "measurement", "lunits", "luprec", "aunits", "auprec",
            "dimtxt", "dimasz", "dimexo", "dimscale", "psltscale",
        ];
        let r = request(&mut app, json!({"op":"sysvar","get":names}));
        assert_eq!(r["ok"], true, "{r}");
        let values = &r["result"]["values"];
        for name in names {
            assert!(
                values.get(name).is_some(),
                "{name} must be readable: {values}"
            );
        }
    }
}

// The drafting settings window can be opened directly from the control
// protocol, as the other modal dialogs can.
mod drafting_settings_action_tests {
    use super::*;
    use super::request;

    #[test]
    fn drafting_settings_action_opens_the_modal() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
        let opened = request(&mut app, json!({"op":"action","name":"drafting_settings"}));
        assert_eq!(opened["ok"], true, "{opened}");
        let state = request(&mut app, json!({"op":"state"}));
        assert_eq!(state["modal"], "DraftingSettings", "{state}");
    }
}
// ATTEXT opens the attribute-extraction wizard on an unsaved drawing, where
// DATAEXTRACTION first asks the operator to save the drawing.
mod attext_unsaved_tests {
    use super::*;
    use super::request;
    use crate::app::ModalKind;

    #[test]
    fn attext_opens_the_wizard_on_an_unsaved_drawing() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
        let started = request(&mut app, json!({"op":"run","cmd":"ATTEXT"}));
        assert_eq!(started["ok"], true, "{started}");
        let state = request(&mut app, json!({"op":"state"}));
        assert_eq!(state["modal"], "DataExtraction", "{state}");
        assert_ne!(app.active_modal, Some(ModalKind::DataExtractionUnsaved));
    }
}

// LAYMCUR also uses the shared object picker when nothing is preselected;
// automation state must name LAYMCUR, not the internal SELECT picker.
mod laymcur_command_name_tests {
    use super::*;
    use super::request;

    #[test]
    fn laymcur_reports_laymcur_in_automation_state() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
        let started = request(&mut app, json!({"op":"start","cmd":"LAYMCUR"}));
        assert_eq!(started["ok"], true, "{started}");
        let state = request(&mut app, json!({"op":"state"}));
        assert_eq!(
            state["command"]["name"], "LAYMCUR",
            "state must name the command the client started: {state}"
        );
    }
}

// MSLTSCALE is stored in the drawing's variable dictionary and is readable
// through the bridge sysvar op, like the other tutorial settings.
mod msltscale_sysvar_tests {
    use super::*;
    use super::request;

    #[test]
    fn msltscale_is_readable_and_reflects_the_drawing_value() {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(request(&mut app, json!({"op":"new"}))["status"], "completed");
        let r = request(&mut app, json!({"op":"sysvar","get":["msltscale"]}));
        assert_eq!(r["ok"], true, "{r}");
        let value = &r["result"]["values"]["msltscale"];
        assert!(value == 0 || value == 1, "unexpected MSLTSCALE: {value}");
    }
}
