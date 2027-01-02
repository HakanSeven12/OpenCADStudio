use document::entities::Line;
use document::types::Vector3;
use document::{EntityType, Handle};
use ocs_plugin_api::drawing::{OP_DRAWING_DRAWN, OP_DRAWING_EDITS, OP_DRAWING_MARKS};
use ocs_plugin_api::ops::{OpItemOutcome, OpRequest};
use serde_json::{Value, json};

use crate::app::OpenCADStudio;
use crate::app::plugin_host::HostSession;
use crate::app::plugin::grip_points;
use crate::app::plugin::ops::{OpContext, invoke};
use crate::command::EntityTransform;

fn ask(app: &mut OpenCADStudio, op: &str, args: Value) -> Result<Value, String> {
    let i = app.active_tab;
    let mut session = HostSession::new(app, i);
    let mut context = OpContext { plugin_id: "opencad.example", session: &mut session };
    let answer = invoke(&mut context, &OpRequest::new(1, op, 1, args.to_string()))?;
    match &answer.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => Ok(serde_json::from_str(summary_json).unwrap()),
        OpItemOutcome::Rejected { code, .. } => Err(code.clone()),
    }
}

fn drawing(lines: usize) -> (OpenCADStudio, Vec<Handle>) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    let handles = app.tabs[i].scene.add_entities((0..lines).map(|_| line()).collect());
    (app, handles)
}

fn version(app: &OpenCADStudio) -> u64 {
    app.tabs[app.active_tab].scene.epochs.document_epoch()
}

/// The matrix takes a point where the edit took the object.
fn taken(edit: &Value, point: [f64; 3]) -> [f64; 3] {
    let m: Vec<f64> = edit["matrix"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    [0, 1, 2].map(|r| m[r * 4] * point[0] + m[r * 4 + 1] * point[1] + m[r * 4 + 2] * point[2] + m[r * 4 + 3])
}

#[test]
fn a_move_a_turn_and_a_copy_are_told_with_their_matrix_and_handles() {
    let (mut app, lines) = drawing(2);
    let i = app.active_tab;
    let hex = |handle: Handle| format!("{:X}", handle.value());
    let start = version(&app);
    // The commands, as a user runs them.
    for command in ["MOVE 0,0 10,20", "ROTATE 0,0 90"] {
        app.tabs[i].scene.session.deselect_all();
        app.tabs[i].scene.select_entity(lines[0], false);
        let task = app.run_command_line(command);
        app.drive_headless_task(task).unwrap();
    }
    let moved = version(&app);
    let answer = ask(&mut app, OP_DRAWING_EDITS, json!({"after": start})).unwrap();
    assert_eq!((&answer["complete"], &answer["next"]), (&json!(true), &Value::Null));
    let edits = answer["edits"].as_array().unwrap();
    let operations: Vec<&str> = edits.iter().map(|e| e["operation"].as_str().unwrap()).collect();
    assert_eq!(operations, ["move", "rotate"]);
    assert!(edits.iter().all(|e| e["handles"] == json!([hex(lines[0])])), "{answer}");
    // The label point of #5967.
    assert_eq!(taken(&edits[0], [50.0, 130.0, 0.0]), [60.0, 150.0, 0.0]);
    let turned = taken(&edits[1], [50.0, 130.0, 0.0]);
    assert!((turned[0] + 130.0).abs() < 1e-9 && (turned[1] - 50.0).abs() < 1e-9, "{turned:?}");

    let by = EntityTransform::Translate(glam::DVec3::new(0.0, 180.0, 0.0));
    let copies = app.tabs[i].scene.copy_entities(&lines, &by);
    let answer = ask(&mut app, OP_DRAWING_EDITS, json!({"after": moved})).unwrap();
    let edit = &answer["edits"][0];
    assert_eq!(answer["edits"].as_array().unwrap().len(), 1);
    assert_eq!(edit["operation"], "move");
    let pairs: Vec<_> = lines.iter().zip(&copies).map(|(a, b)| json!([hex(*a), hex(*b)])).collect();
    assert_eq!(edit["copies"], json!(pairs));
    assert!(edit["handles"].is_null());

    let before = version(&app);
    app.finish_pending_history(i);
    app.undo_steps_reported(1, false);
    let answer = ask(&mut app, OP_DRAWING_EDITS, json!({"after": before})).unwrap();
    assert_eq!(answer["edits"][0]["operation"], "history", "{answer}");
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let answer = ask(&mut app, OP_DRAWING_EDITS, json!({"after": before})).unwrap();
    assert_eq!((&answer["complete"], &answer["edits"]), (&json!(false), &json!([])), "another drawing");
    assert_eq!(ask(&mut app, OP_DRAWING_EDITS, json!({})), Err("InvalidRequest".into()));
    assert_eq!(ask(&mut app, OP_DRAWING_EDITS, json!({"after": 1, "x": 1})), Err("InvalidRequest".into()));
}

#[test]
fn a_large_edit_comes_in_parts_that_name_every_object_once() {
    let (mut app, lines) = drawing(20_000);
    let i = app.active_tab;
    let start = version(&app);
    let by = EntityTransform::Translate(glam::DVec3::X);
    app.tabs[i].scene.transform_entities(&lines, &by);
    app.tabs[i].scene.transform_entities(&lines[..3], &by);
    let (mut from, mut named, mut parts) = (0, Vec::new(), 0);
    loop {
        let answer = ask(&mut app, OP_DRAWING_EDITS, json!({"after": start, "from": from})).unwrap();
        for edit in answer["edits"].as_array().unwrap() {
            named.extend(edit["handles"].as_array().unwrap().iter().map(|h| h.as_str().unwrap().to_owned()));
        }
        parts += 1;
        match answer["next"].as_u64() {
            Some(next) => from = next,
            None => break,
        }
    }
    let wanted: Vec<String> =
        lines.iter().chain(&lines[..3]).map(|h| format!("{:X}", h.value())).collect();
    assert!(parts > 1);
    assert!(named == wanted, "{} of {}", named.len(), wanted.len());
}

/// #5940: a client waits for the plugins it names until they say they are done.
#[test]
fn plugin_wait_waits_for_the_plugins_it_names() {
    let (mut app, _) = drawing(1);
    let wait = r#"{"op":"plugin_wait","plugins":["opencad.example"],"timeout_ms":50}"#;
    let waited = app.automation_op(wait);
    assert_eq!((&waited["settled"], &waited["waiting"]), (&json!(false), &json!(["opencad.example"])), "{waited}");
    let told = waited["version"].as_u64().unwrap();
    let said = ask(&mut app, OP_DRAWING_DRAWN, json!({"version": told})).unwrap();
    assert_eq!(said["version"], told);
    // An older word does not take the newer one back.
    assert_eq!(ask(&mut app, OP_DRAWING_DRAWN, json!({"version": 1})).unwrap()["version"], told);
    let waited = app.automation_op(wait);
    assert_eq!((&waited["settled"], &waited["waiting"]), (&json!(true), &json!([])), "{waited}");
    // A change asks for its word again, and so does another drawing.
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(EntityType::Point(Default::default()));
    assert_eq!(app.automation_op(wait)["settled"], false);
    let _ = app.automation_op(r#"{"op":"new"}"#);
    assert_eq!(app.automation_op(wait)["settled"], false);
    assert_eq!(app.automation_op(r#"{"op":"plugin_wait","plugins":"x"}"#)["ok"], false);
}

/// #6026: a save waits until the plugins that asked for it are done with the
/// last change, and says which were not.
#[test]
fn a_save_waits_for_the_plugins_that_asked_for_it() {
    let (mut app, _) = drawing(1);
    let i = app.active_tab;
    let warned = |app: &OpenCADStudio| app.command_line.history_plain_text().contains("opencad.example");
    let folder = std::env::temp_dir().join(format!("ocs-before-save-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let save = |app: &mut OpenCADStudio, name: &str| {
        let path = folder.join(name);
        let version = app.tabs[i].scene.session.document.version;
        let task = app.queue_native_save(
            i,
            crate::app::NativeSave {
                path: path.clone(),
                version,
                purpose: crate::app::SavePurpose::SaveAs,
                continuation: crate::app::SaveContinuation::None,
                set_current_path: true,
                check_external_change: false,
            },
        );
        app.drive_headless_task(task).unwrap();
        assert!(path.exists());
    };
    save(&mut app, "not asked.dwg");
    assert!(!warned(&app));
    let said = ask(&mut app, OP_DRAWING_DRAWN, json!({"version": 1, "before_save": true}));
    assert!(said.is_ok(), "{said:?}");
    assert_eq!(ask(&mut app, OP_DRAWING_DRAWN, json!({"version": 1, "before_save": 1})), Err("InvalidRequest".into()));
    // Done with the last change: nothing to wait for.
    let now = version(&app);
    ask(&mut app, OP_DRAWING_DRAWN, json!({"version": now})).unwrap();
    save(&mut app, "done.dwg");
    assert!(!warned(&app));
    // Another change it does not answer: saved all the same, and said so.
    app.tabs[i].scene.add_entity(EntityType::Point(Default::default()));
    save(&mut app, "late.dwg");
    assert!(warned(&app));
    app.command_line.clear_history();
    ask(&mut app, OP_DRAWING_DRAWN, json!({"version": 1, "before_save": false})).unwrap();
    app.tabs[i].scene.add_entity(EntityType::Point(Default::default()));
    save(&mut app, "no longer.dwg");
    assert!(!warned(&app));
    let _ = std::fs::remove_dir_all(&folder);
}

/// A plot waits the same way: a legend on the sheet is the plugin's work, and
/// the paper must not show the one from before the last change.
#[test]
fn a_plot_waits_for_the_plugins_that_asked_for_it() {
    let (mut app, _) = drawing(1);
    let i = app.active_tab;
    let folder = std::env::temp_dir().join(format!("ocs-before-plot-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let warns = |app: &mut OpenCADStudio, name: &str| {
        app.command_line.clear_history();
        app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(9.0, 9.0, 0.0))));
        let path = folder.join(name);
        let drawing = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"].clone();
        let request = json!({"protocol": 1, "op": "plot", "request_id": name, "document_id": drawing, "path": path});
        let answer = app.automation_op(&request.to_string());
        assert!(path.exists(), "{answer}");
        app.command_line.history_plain_text().contains("opencad.example")
    };
    let told = || crate::plugin::v4_support::take_test_dispatch_log().iter().filter(|entry| entry.starts_with("PlotWaits")).count();
    assert!(!warns(&mut app, "not asked.svg"));
    assert_eq!(told(), 0);
    assert_eq!(ask(&mut app, OP_DRAWING_DRAWN, json!({"version": 1, "before_plot": 1})), Err("InvalidRequest".into()));
    ask(&mut app, OP_DRAWING_DRAWN, json!({"version": 1, "before_plot": true})).unwrap();
    assert!(warns(&mut app, "late.svg"), "plotted all the same, and said so");
    assert_eq!(told(), 1, "the plugin heard that a plot waited for it");
    // Every test of the process counts on the same number: far enough for all.
    let far = version(&app) + 1_000_000_000;
    ask(&mut app, OP_DRAWING_DRAWN, json!({"version": far})).unwrap();
    assert!(!warns(&mut app, "done.svg"));
    assert_eq!(told(), 0);
    let _ = std::fs::remove_dir_all(&folder);
}

/// A raised outline bounds a hatch on the drawing plane while it stands where
/// the plugin raised it: after an undo and a redo too, and no longer once the
/// plugin takes it back or is gone. The drawing itself does not change.
#[test]
fn an_outline_a_plugin_raised_bounds_a_hatch_until_that_is_taken_back() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let command = |app: &mut OpenCADStudio, text: &str| {
        let task = app.run_command_line(text);
        app.drive_headless_task(task).unwrap();
    };
    command(&mut app, "RECTANG 0,0 10,10");
    let drawn = app.tabs[i].scene.session.document.entities().find(|entity| matches!(entity, EntityType::LwPolyline(_)));
    let outline = drawn.expect("outline").common().handle;
    let hex = format!("{:X}", outline.value());
    let faces = |app: &OpenCADStudio| {
        let sources = app.tabs[i].scene.boundary_sources_on_plane(Default::default(), 1e-6);
        crate::scene::boundary_faces(&sources, 1e-6).len()
    };
    app.tabs[i].scene.select_entity(outline, false);
    command(&mut app, "MOVE 0,0,0 0,0,2.5");
    assert_eq!(faces(&app), 0);

    let state = |app: &OpenCADStudio| (app.tabs[i].edit_revision, version(app), app.tabs[i].history.undo_stack.len());
    let before = state(&app);
    let raised = json!({"raised": [[hex, 2.5], ["FFFFFF", 1.0]]});
    assert_eq!(ask(&mut app, OP_DRAWING_MARKS, raised.clone()).unwrap(), json!({"unknown": ["FFFFFF"]}));
    assert_eq!(faces(&app), 1);
    assert_eq!(state(&app), before);

    app.undo_steps_reported(1, false);
    assert_eq!(faces(&app), 1, "undone: it lies on the plane itself");
    app.redo_steps(1);
    assert_eq!(faces(&app), 1);

    ask(&mut app, OP_DRAWING_MARKS, json!({"raised": [[hex, 0]]})).unwrap();
    assert_eq!(faces(&app), 0, "taken back");
    ask(&mut app, OP_DRAWING_MARKS, raised.clone()).unwrap();
    ask(&mut app, OP_DRAWING_MARKS, json!({"clear": true})).unwrap();
    assert_eq!(faces(&app), 0, "all taken back");
    ask(&mut app, OP_DRAWING_MARKS, raised).unwrap();
    app.reap_plugin_grips();
    assert_eq!(faces(&app), 0, "the plugin is gone");
    assert_eq!(ask(&mut app, OP_DRAWING_MARKS, json!({"raised": [[hex]]})), Err("InvalidRequest".into()));
}

/// The texts on the layers a plugin names plot with a halo, also from inside a
/// block, until it takes that back or is gone. The drawing itself does not
/// change, and without a halo it plots what it always did.
#[test]
fn texts_plot_with_a_halo_on_the_layers_a_plugin_names() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let text = |value: &str, layer: &str| {
        let mut text = document::entities::Text::with_value(value, Vector3::new(1.0, 1.0, 0.0));
        text.height = 5.0;
        text.common.layer = layer.into();
        EntityType::Text(Box::new(text))
    };
    let scene = &mut app.tabs[i].scene;
    for layer in ["NUMBERS", "OTHER"] {
        let _ = scene.session.document.layers.add(document::tables::Layer::new(layer));
    }
    scene.define_block_from_owned_entities(vec![text("12", "0")], "NUMBER", glam::DVec3::ZERO).unwrap();
    let mut number = document::entities::Insert::new("NUMBER", Vector3::new(0.0, 20.0, 0.0));
    number.common.layer = "NUMBERS".into();
    scene.add_entities(vec![EntityType::Insert(Box::new(number)), text("34", "NUMBERS"), text("56", "OTHER")]);

    let folder = std::env::temp_dir().join(format!("ocs-text-halo-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut plots = 0;
    let mut plot = |app: &mut OpenCADStudio| {
        plots += 1;
        let path = folder.join(format!("{plots}.svg"));
        let drawing = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"].clone();
        let request = json!({"protocol": 1, "op": "plot", "request_id": plots.to_string(), "document_id": drawing, "path": path});
        let answer = app.automation_op(&request.to_string());
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{error}: {answer}"))
    };
    let halos = |svg: &str| -> Vec<String> {
        let texts = svg.lines().filter(|line| line.starts_with("<text") && line.contains("paint-order=\"stroke\""));
        let mut texts: Vec<String> = texts.map(|line| line[line.find('>').unwrap() + 1..].replace("</text>", "")).collect();
        texts.sort();
        texts
    };
    let plain = plot(&mut app);
    assert!(plain.contains(">56</text>") && halos(&plain).is_empty(), "{plain}");

    let plugin = "opencad.example";
    grip_points::install_in_process_sink(plugin, |_, _| Default::default());
    let state = |app: &OpenCADStudio| (app.tabs[i].edit_revision, app.tabs[i].history.undo_stack.len(), app.tabs[i].dirty);
    let before = state(&app);
    let asked = json!({"halo_layers": ["Numbers"]});
    assert_eq!(ask(&mut app, OP_DRAWING_MARKS, asked.clone()).unwrap(), json!({"unknown": []}));
    assert_eq!(halos(&plot(&mut app)), ["12", "34"]);
    assert_eq!(state(&app), before);
    ask(&mut app, OP_DRAWING_MARKS, json!({"raised": []})).unwrap();
    assert_eq!(halos(&plot(&mut app)).len(), 2, "it said nothing of the layers");

    ask(&mut app, OP_DRAWING_MARKS, json!({"halo_layers": []})).unwrap();
    assert_eq!(plot(&mut app), plain);
    ask(&mut app, OP_DRAWING_MARKS, asked.clone()).unwrap();
    ask(&mut app, OP_DRAWING_MARKS, json!({"clear": true})).unwrap();
    assert_eq!(plot(&mut app), plain);
    ask(&mut app, OP_DRAWING_MARKS, asked).unwrap();
    grip_points::remove_in_process_sink(plugin);
    assert_eq!(plot(&mut app), plain, "the plugin is gone");
    assert_eq!(ask(&mut app, OP_DRAWING_MARKS, json!({"halo_layers": "NUMBERS"})), Err("InvalidRequest".into()));
    let _ = std::fs::remove_dir_all(&folder);
}

/// Layers a plugin hides on the Model tab are out of sight and reach there
/// only: a sheet, an entered viewport and every plot show them, the drawing
/// does not change, and a layer walk beside it only hides more.
#[test]
fn layers_a_plugin_hides_on_the_model_tab_show_everywhere_else() {
    let (mut app, _) = drawing(0);
    let i = app.active_tab;
    let run = |app: &mut OpenCADStudio, command: &str| {
        let task = app.run_command_line(command);
        app.drive_headless_task(task).unwrap();
        app.notify_plugins_document_changed();
    };
    run(&mut app, "-LAYER N FLOOR,CEILING ");
    let on = |layer: &str, x: f64| {
        let mut line = Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x, 9.0, 0.0));
        line.common.layer = layer.into();
        let mut fill = document::entities::Solid::new(Vector3::new(x, 0.0, 0.0), Vector3::new(x + 1.0, 0.0, 0.0), Vector3::new(x, 1.0, 0.0), Vector3::new(x + 1.0, 1.0, 0.0));
        fill.common.layer = layer.into();
        let mut hatch = document::entities::Hatch::solid();
        let corners = [(0.0, 2.0), (1.0, 2.0), (1.0, 3.0), (0.0, 3.0)].map(|(dx, y)| document::types::Vector2::new(x + dx, y));
        let mut outline = document::entities::BoundaryPath::external();
        outline.add_edge(document::entities::BoundaryEdge::Polyline(document::entities::PolylineEdge::new(corners.to_vec(), true)));
        hatch.add_path(outline);
        hatch.common.layer = layer.into();
        vec![EntityType::Line(line), EntityType::Solid(Box::new(fill)), EntityType::Hatch(Box::new(hatch))]
    };
    let floor = app.tabs[i].scene.add_entities(on("FLOOR", 0.0));
    let ceiling = app.tabs[i].scene.add_entities(on("CEILING", 5.0));
    app.notify_plugins_document_changed();

    let drawn = |app: &OpenCADStudio, objects: &[Handle]| {
        let wires = app.tabs[i].scene.entity_wires_arc().all();
        objects.iter().filter(|object| wires.iter().any(|wire| wire.name == object.value().to_string())).count()
    };
    let reached = |app: &OpenCADStudio, objects: &[Handle]| objects.iter().filter(|object| app.tabs[i].scene.entity_pickable(**object)).count();
    let folder = std::env::temp_dir().join(format!("ocs-model-hidden-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut plots = 0;
    let mut plot = |app: &mut OpenCADStudio| {
        plots += 1;
        let path = folder.join(format!("{plots}.svg"));
        let drawing = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"].clone();
        let request = json!({"protocol": 1, "op": "plot", "request_id": plots.to_string(), "document_id": drawing, "path": path});
        let answer = app.automation_op(&request.to_string());
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{error}: {answer}"))
    };
    assert_eq!((drawn(&app, &ceiling), reached(&app, &ceiling)), (2, 3));
    let model = plot(&mut app);
    run(&mut app, "LAYOUT S Layout1");
    let sheet = plot(&mut app);
    assert!(sheet.len() > 200, "{sheet}");
    run(&mut app, "LAYOUT S Model");

    let plugin = "opencad.example";
    grip_points::install_in_process_sink(plugin, |_, _| Default::default());
    app.tabs[i].scene.select_entity(ceiling[0], false);
    let state = |app: &OpenCADStudio| (app.tabs[i].edit_revision, app.tabs[i].history.undo_stack.len(), app.tabs[i].dirty);
    let before = state(&app);
    let asked = json!({"model_hidden_layers": ["Ceiling", "LATER"]});
    ask(&mut app, OP_DRAWING_MARKS, asked.clone()).unwrap();
    let hidden = |app: &OpenCADStudio| (drawn(app, &ceiling), reached(app, &ceiling)) == (0, 0) && (drawn(app, &floor), reached(app, &floor)) == (2, 3);
    assert!(hidden(&app));
    assert_eq!(state(&app), before);
    assert!(app.tabs[i].scene.selected_handles_in_order().is_empty(), "nothing unseen stays selected");
    assert_eq!(plot(&mut app), model, "a plot of the Model tab is of the drawing as stored");
    ask(&mut app, OP_DRAWING_MARKS, json!({"raised": []})).unwrap();
    assert!(hidden(&app), "it said nothing of the layers");

    run(&mut app, "LAYOUT S Layout1");
    assert_eq!(plot(&mut app), sheet);
    run(&mut app, "MSPACE");
    assert_eq!(reached(&app, &ceiling), 3, "an entered viewport shows them");
    run(&mut app, "PSPACE");
    run(&mut app, "LAYOUT S Model");
    assert!(hidden(&app));

    run(&mut app, "-LAYER N LATER,OTHER ");
    let later = app.tabs[i].scene.add_entities(on("LATER", 7.0));
    let other = app.tabs[i].scene.add_entities(on("OTHER", 8.0));
    assert_eq!((reached(&app, &later), reached(&app, &other)), (0, 3), "hidden by name");
    assert_eq!((drawn(&app, &later), drawn(&app, &other)), (0, 2));
    run(&mut app, "-LAYER OFF FLOOR ");
    run(&mut app, "-LAYER ON FLOOR ");
    assert!(hidden(&app), "a layer command leaves it alone");

    app.open_layer_walk();
    assert!(hidden(&app));
    app.close_layer_walk(false);
    assert!(hidden(&app), "a closed layer walk shows nothing of it");

    ask(&mut app, OP_DRAWING_MARKS, json!({"model_hidden_layers": []})).unwrap();
    assert_eq!((drawn(&app, &ceiling), reached(&app, &ceiling), reached(&app, &later)), (2, 3, 3));
    ask(&mut app, OP_DRAWING_MARKS, asked.clone()).unwrap();
    ask(&mut app, OP_DRAWING_MARKS, json!({"clear": true})).unwrap();
    assert_eq!(reached(&app, &ceiling), 3);
    ask(&mut app, OP_DRAWING_MARKS, asked).unwrap();
    grip_points::remove_in_process_sink(plugin);
    app.reap_plugin_grips();
    assert_eq!(reached(&app, &ceiling), 3, "the plugin is gone");
    assert_eq!(ask(&mut app, OP_DRAWING_MARKS, json!({"model_hidden_layers": "CEILING"})), Err("InvalidRequest".into()));
    let _ = std::fs::remove_dir_all(&folder);
}
