//! Entities created, changed, erased and transformed.

use super::*;

fn entities_set_core(app: &mut OpenCADStudio, request: Value) -> Value {
    match app.entities_set_for_test(&request) {
        Ok(result) => json!({"ok":true,"result":result}),
        Err(error) => error,
    }
}

fn add_common_test_line(
    app: &mut OpenCADStudio,
    color: document::types::Color,
) -> document::Handle {
    let mut entity = document::EntityType::Line(document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(10.0, 0.0, 0.0),
    ));
    entity.common_mut().color = color;
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(entity)
}

fn add_test_layer(app: &mut OpenCADStudio, name: &str) -> document::Handle {
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    let mut layer = document::tables::Layer::new(name);
    layer.handle = document.allocate_handle();
    let handle = layer.handle;
    document.layers.add(layer).unwrap();
    handle
}

fn add_test_linetype(app: &mut OpenCADStudio, name: &str) -> document::Handle {
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    if let Some(existing) = document.line_types.get(name) {
        return existing.handle;
    }
    let mut linetype = document::tables::LineType::new(name);
    linetype.handle = document.allocate_handle();
    let handle = linetype.handle;
    document.line_types.add(linetype).unwrap();
    handle
}

fn handle_text(handle: document::Handle) -> String {
    format!("{:X}", handle.value())
}

#[cfg(not(target_arch = "wasm32"))]
fn add_bulk_test_lines(
    app: &mut OpenCADStudio,
    count: usize,
    mut color: impl FnMut(usize) -> document::types::Color,
) -> Vec<document::Handle> {
    let entities = (0..count)
        .map(|index| {
            let x = index as f64 * 0.01;
            let mut entity = document::EntityType::Line(document::entities::Line::from_points(
                document::types::Vector3::new(x, 0.0, 0.0),
                document::types::Vector3::new(x + 0.005, 0.0, 0.0),
            ));
            entity.common_mut().color = color(index);
            entity
        })
        .collect();
    let i = app.active_tab;
    app.tabs[i].scene.add_entities(entities)
}

#[test]
fn entities_create_builds_a_typed_batch_atomically() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"c1","document_id":{doc},"entities":[
                {"type":"Line","start":[0,0],"end":[10,0],"layer":"Walls"},
                {"type":"Circle","center":[5,5],"radius":2},
                {"type":"LwPolyline","vertices":[[0,0],[10,0],[10,10]],"closed":true},
                {"type":"Text","value":"PAGE-01","position":[1,1],"height":2.5},
                {"type":"Arc","center":[0,0],"radius":5,"start_angle_deg":0,"end_angle_deg":90}
            ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["created"], 5);
    assert_eq!(r["result"]["handles"].as_array().unwrap().len(), 5);
    assert_eq!(r["result"]["layers_created"], json!(["Walls"]));

    // The geometry landed exactly as specified (query reads it back).
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
    assert_eq!(q["entities"][0]["start"], json!([0.0, 0.0, 0.0]));
    assert_eq!(q["entities"][0]["end"], json!([10.0, 0.0, 0.0]));
    let q = app.automation_op(r#"{"op":"query","type":"Circle","detail":"full"}"#);
    assert_eq!(q["entities"][0]["radius"], 2.0);
    let q = app.automation_op(r#"{"op":"query","type":"Text","detail":"full"}"#);
    assert_eq!(q["entities"][0]["value"], "PAGE-01");
    let q = app.automation_op(r#"{"op":"query","type":"LwPolyline","detail":"full"}"#);
    assert_eq!(q["entities"][0]["vertices"].as_array().unwrap().len(), 3);
    // Arc angles are degrees on the wire, radians in the entity.
    let q = app.automation_op(r#"{"op":"query","type":"Arc","detail":"full"}"#);
    let start = q["entities"][0]["start_angle"].as_f64().unwrap();
    assert!(start.abs() < 1e-9);
    let end = q["entities"][0]["end_angle"].as_f64().unwrap();
    assert!((end - std::f64::consts::FRAC_PI_2).abs() < 1e-9);

    // The named layer was created and the entities live on it.
    let layers = app.automation_op(r#"{"op":"layers"}"#);
    let names: Vec<&str> = layers["layers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["name"].as_str())
        .collect();
    assert!(names.contains(&"Walls"));

    // One undo step removes the whole batch.
    app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!(app.automation_op(r#"{"op":"entities"}"#)["total"], 0);
}

#[test]
fn entities_create_rejects_bad_definitions_without_committing() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"c2","document_id":{doc},"entities":[
                {"type":"Circle","center":[0,0],"radius":1},
                {"type":"Wedge","x":1}
            ]}"#,
    );
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "unknown_entity_type");
    // All-or-nothing: the valid circle must not have been committed.
    assert_eq!(count_type(&mut app, "Circle"), 0);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"c3","document_id":{doc},"entities":[
                {"type":"Text","value":"","position":[0,0]}
            ]}"#,
    );
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "invalid_text");
}

#[test]
fn entities_create_rejects_unknown_fields_and_degenerate_arcs() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let old_field = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"d8-old","document_id":{doc},"entities":[{"type":"Arc","center":[0,0],"radius":5,"start_angle":0,"end_angle":90}]}"#,
    );
    assert_eq!(old_field["ok"], false, "{old_field}");
    assert_eq!(old_field["code"], "unknown_entity_field", "{old_field}");

    let missing_angle = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"d8-missing","document_id":{doc},"entities":[{"type":"Arc","center":[0,0],"radius":5,"end_angle_deg":90}]}"#,
    );
    assert_eq!(missing_angle["code"], "invalid_angle", "{missing_angle}");

    let zero_sweep = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"d8-zero","document_id":{doc},"entities":[{"type":"Arc","center":[0,0],"radius":5,"start_angle_deg":45,"end_angle_deg":45}]}"#,
    );
    assert_eq!(zero_sweep["code"], "invalid_sweep", "{zero_sweep}");

    let wrapped = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"d8-wrap","document_id":{doc},"entities":[{"type":"Arc","center":[0,0],"radius":5,"start_angle_deg":270,"end_angle_deg":90}]}"#,
    );
    assert_eq!(wrapped["ok"], true, "{wrapped}");
}

#[test]
fn entities_create_validates_solid_corners_and_mtext_styles() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let malformed = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"d8-solid-bad","document_id":{doc},"entities":[{"type":"Solid","corners":[[1,2,3],[11,2,3],[11,12,3],[1,12]]}]}"#,
    );
    assert_eq!(malformed["code"], "invalid_corners", "{malformed}");

    let triangle = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"d8-solid-good","document_id":{doc},"entities":[{"type":"Solid","corners":[[1,2,3],[11,2,3],[11,12,3]]}]}"#,
    );
    assert_eq!(triangle["ok"], true, "{triangle}");
    let solid = app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Solid(solid) => Some(solid),
            _ => None,
        })
        .expect("triangle solid");
    assert!(solid.is_triangle());
    assert_eq!(solid.third_corner, solid.fourth_corner);
    assert_eq!(solid.fourth_corner.z, 3.0);

    let bad_style = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"d8-style-bad","document_id":{doc},"entities":[{"type":"MText","value":"x","position":[0,0],"style":"NO_SUCH_STYLE"}]}"#,
    );
    assert_eq!(bad_style["code"], "invalid_text_style", "{bad_style}");
}

#[test]
fn entities_create_mtext_accepts_existing_style() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    {
        let doc = &mut app.tabs[app.active_tab].scene.session.document;
        let mut style = document::tables::TextStyle::new("OCSM_GB");
        style.handle = doc.allocate_handle();
        doc.text_styles.add(style).unwrap();
    }
    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"d8-style-ok","document_id":{doc},"entities":[{"type":"MText","value":"x","position":[0,0],"style":"OCSM_GB"}]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");
}

#[test]
fn entities_set_applies_mixed_fields_and_all_color_forms() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let wall_handle = add_test_layer(&mut app, "Walls");
    let dash_handle = add_test_linetype(&mut app, "DASHED");
    let first = add_common_test_line(&mut app, document::types::Color::Index(1));
    let second = add_common_test_line(&mut app, document::types::Color::Index(2));
    let i = app.active_tab;
    {
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity_mut(first)
            .unwrap()
            .common_mut();
        common.color_name = Some("BOOK$OLD".into());
        common.color_book_handle = Some(document::Handle::new(0xABCD));
    }
    let undo_before = app.tabs[i].history.undo_stack.len();
    let request = json!({
        "op":"entities_set",
        "request_id":"mixed-common-properties",
        "document_id":app.tabs[i].id,
        "revision":app.tabs[i].edit_revision,
        "geometry_revision":app.tabs[i].scene.epochs.geometry_epoch,
        "camera_revision":app.tabs[i].scene.epochs.camera_generation,
        "selection":[],
        "client_id":"test",
        "steps":[],
        "protocol":1,
        "session_id":"test-session",
        "token":"test-token",
        "active_only":false,
        // A batch transport may leave resolved binding metadata on the
        // dispatched step. It is transport data, not an editable field.
        "bindings":{"handles":{"step":0,"path":"/result/handles"}},
        "handles":[handle_text(first),handle_text(second)],
        "layer":"wAlLs",
        "color":{"Rgb":{"r":24,"g":0,"b":0}},
        "linetype":"dAsHeD",
        "linetype_scale":2.5,
        "invisible":true,
    });
    let result = entities_set_core(&mut app, request);
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        result["result"],
        json!({"requested":2,"written":2,"unchanged":0})
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
    assert_eq!(
        app.tabs[i].history.undo_stack.last().unwrap().label(),
        "ENTITIESSET"
    );
    let layer_handle = app.tabs[i]
        .scene
        .session.document
        .get_entity(first)
        .unwrap()
        .common()
        .layer_handle;
    for handle in [first, second] {
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common();
        assert_eq!(common.layer, "Walls");
        assert_eq!(common.layer_handle, Some(wall_handle));
        assert_eq!(
            common.color,
            document::types::Color::Rgb { r: 24, g: 0, b: 0 }
        );
        assert_eq!(common.color_name, None);
        assert_eq!(common.color_book_handle, None);
        assert_eq!(common.linetype, "DASHED");
        assert_eq!(common.linetype_handle, Some(dash_handle));
        assert_eq!(common.linetype_scale, 2.5);
        assert!(common.invisible);
    }
    assert_eq!(layer_handle, Some(wall_handle));

    let color_cases = [
        (json!("ByLayer"), document::types::Color::ByLayer, 1),
        (json!("ByBlock"), document::types::Color::ByBlock, 1),
        (json!(0), document::types::Color::ByBlock, 0),
        (json!(1), document::types::Color::Index(1), 1),
        (json!(256), document::types::Color::ByLayer, 1),
        (json!({"Index":0}), document::types::Color::ByBlock, 1),
        (json!({"Index":256}), document::types::Color::ByLayer, 1),
        (json!({"Index":5}), document::types::Color::Index(5), 1),
        (
            json!({"Rgb":{"r":24,"g":0,"b":0}}),
            document::types::Color::Rgb { r: 24, g: 0, b: 0 },
            1,
        ),
        (
            json!({"rgb":[0,128,255]}),
            document::types::Color::Rgb {
                r: 0,
                g: 128,
                b: 255,
            },
            1,
        ),
    ];
    for (color, expected, written) in color_cases {
        let result = entities_set_core(
            &mut app,
            json!({"handles":[handle_text(first)],"color":color}),
        );
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["result"]["written"], written);
        assert_eq!(result["result"]["unchanged"], 1 - written);
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity(first)
            .unwrap()
            .common();
        assert_eq!(common.color, expected);
        assert_eq!(common.color_name, None);
        assert_eq!(common.color_book_handle, None);
    }

    let by_block = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(first)],"linetype":"byblock"}),
    );
    assert_eq!(by_block["result"]["written"], 1);
    let by_layer = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(first)],"linetype":"BYLAYER"}),
    );
    assert_eq!(by_layer["result"]["written"], 1);
    let common = app.tabs[i]
        .scene
        .session.document
        .get_entity(first)
        .unwrap()
        .common();
    assert_eq!(common.linetype, "");
    assert_eq!(common.linetype_handle, None);
    let repeated = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(first)],"linetype":"ByLayer","invisible":false}),
    );
    assert_eq!(repeated["result"]["written"], 1);
    assert!(
        !app.tabs[i]
            .scene
            .session.document
            .get_entity(first)
            .unwrap()
            .common()
            .invisible
    );
    let exact_false = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(first)],"invisible":false}),
    );
    assert_eq!(exact_false["result"]["written"], 0);
    assert_eq!(exact_false["result"]["unchanged"], 1);
}

#[test]
fn entities_set_rejects_bad_handle_unknown_field_and_locked_layer_atomically() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    add_test_layer(&mut app, "Walls");
    let locked_handle = add_test_layer(&mut app, "Locked");
    let first = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let second = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let first_before = app.tabs[i]
        .scene
        .session.document
        .get_entity(first)
        .unwrap()
        .clone();
    let second_before = app.tabs[i]
        .scene
        .session.document
        .get_entity(second)
        .unwrap()
        .clone();
    let undo_before = app.tabs[i].history.undo_stack.len();
    let revision_before = app.tabs[i].edit_revision;
    let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;

    let missing = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(first),"FFFFFFFFFFFFFFFF"],"color":1}),
    );
    assert_eq!(missing["ok"], false);
    assert_eq!(missing["code"], "entity_absent");
    let unknown = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(first),handle_text(second)],"layer":"Walls","colour":1}),
    );
    assert_eq!(unknown["ok"], false);
    assert_eq!(unknown["code"], "unknown_entity_field");
    for handle in [first, second] {
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(handle).unwrap(),
            if handle == first {
                &first_before
            } else {
                &second_before
            }
        );
    }
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
    assert_eq!(app.tabs[i].edit_revision, revision_before);
    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
    assert!(!app.tabs[i].dirty);

    {
        let document = &mut app.tabs[i].scene.session.document;
        let common = document.get_entity_mut(second).unwrap().common_mut();
        common.layer = "Locked".into();
        common.layer_handle = Some(locked_handle);
        document.layers.get_mut("Locked").unwrap().flags.locked = true;
    }
    let second_locked = app.tabs[i]
        .scene
        .session.document
        .get_entity(second)
        .unwrap()
        .clone();
    let locked = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(first),handle_text(second)],"layer":"Walls","color":3}),
    );
    assert_eq!(locked["ok"], false);
    assert_eq!(locked["code"], "layer_locked");
    assert_eq!(
        app.tabs[i].scene.session.document.get_entity(first).unwrap(),
        &first_before
    );
    assert_eq!(
        app.tabs[i].scene.session.document.get_entity(second).unwrap(),
        &second_locked
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
    assert_eq!(app.tabs[i].edit_revision, revision_before);
    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
    assert!(!app.tabs[i].dirty);
}

#[test]
fn entities_set_strictly_validates_values_without_writing() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let handle = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let before = app.tabs[i]
        .scene
        .session.document
        .get_entity(handle)
        .unwrap()
        .clone();
    let undo_before = app.tabs[i].history.undo_stack.len();
    let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;
    let text = handle_text(handle);
    let cases = [
        ("invalid_layer", json!({"layer":null})),
        ("invalid_color", json!({"color":null})),
        ("invalid_color", json!({"color":257})),
        ("invalid_color", json!({"color":{"Index":257}})),
        ("invalid_color", json!({"color":1.0})),
        ("invalid_color", json!({"color":{"Index":5,"extra":true}})),
        (
            "invalid_color",
            json!({"color":{"Rgb":{"r":1,"g":2,"b":3,"extra":0}}}),
        ),
        ("invalid_color", json!({"color":{"rgb":[1,2]}})),
        ("invalid_linetype", json!({"linetype":null})),
        ("invalid_linetype_scale", json!({"linetype_scale":0})),
        ("invalid_linetype_scale", json!({"linetype_scale":"1"})),
        ("invalid_invisible", json!({"invisible":null})),
        ("invalid_invisible", json!({"invisible":0})),
        ("invalid_label", json!({"color":1,"label":null})),
        ("invalid_label", json!({"color":1,"label":""})),
        ("layer_missing", json!({"layer":"NO_SUCH_LAYER"})),
        ("linetype_missing", json!({"linetype":"NO_SUCH_LINETYPE"})),
        ("unknown_entity_field", json!({"color":1,"stray":true})),
    ];
    for (code, patch) in cases {
        let mut request = json!({"op":"entities_set","handles":[text.clone()]});
        for (key, value) in patch.as_object().unwrap() {
            request[key.as_str()] = value.clone();
        }
        let result = entities_set_core(&mut app, request);
        assert_eq!(result["ok"], false, "{result}");
        assert_eq!(result["code"], code, "{result}");
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(handle).unwrap(),
            &before
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
        assert!(!app.tabs[i].dirty);
    }

    for (code, request) in [
        ("handles_required", json!({"handles":[],"color":1})),
        (
            "duplicate_handle",
            json!({"handles":[text.clone(),text.clone()],"color":1}),
        ),
        (
            "properties_required",
            json!({"handles":[text.clone()],"label":"label alone"}),
        ),
    ] {
        let result = entities_set_core(&mut app, request);
        assert_eq!(result["code"], code, "{result}");
        assert_eq!(
            app.tabs[i].scene.session.document.get_entity(handle).unwrap(),
            &before
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
        assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
        assert!(!app.tabs[i].dirty);
    }
}

#[test]
fn entities_set_all_noop_and_repeated_request_leave_no_history_or_dirty_state() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let handle = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let before = app.tabs[i]
        .scene
        .session.document
        .get_entity(handle)
        .unwrap()
        .clone();
    let undo_before = app.tabs[i].history.undo_stack.len();
    let redo_before = app.tabs[i].history.redo_stack.len();
    let revision_before = app.tabs[i].edit_revision;
    let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;
    let request = json!({
        "op":"entities_set",
        "request_id":"replayed-noop",
        "handles":[handle_text(handle)],
        "color":"ByLayer",
    });
    let first = entities_set_core(&mut app, request.clone());
    let replay = entities_set_core(&mut app, request);
    for result in [first, replay] {
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(
            result["result"],
            json!({"requested":1,"written":0,"unchanged":1})
        );
    }
    assert_eq!(
        app.tabs[i].scene.session.document.get_entity(handle).unwrap(),
        &before
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
    assert_eq!(app.tabs[i].history.redo_stack.len(), redo_before);
    assert!(app.tabs[i].history.pending.is_none());
    assert_eq!(app.tabs[i].edit_revision, revision_before);
    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
    assert!(!app.tabs[i].dirty);
}

#[test]
fn entities_set_is_one_custom_labelled_undo_and_redo_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let handle = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let undo_before = app.tabs[i].history.undo_stack.len();
    let result = entities_set_core(
        &mut app,
        json!({
            "handles":[handle_text(handle)],
            "color":{"Index":5},
            "invisible":true,
            "label":"Parcel cleanup",
        }),
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
    assert_eq!(
        app.tabs[i].history.undo_stack.last().unwrap().label(),
        "Parcel cleanup"
    );
    assert!(app.tabs[i].dirty);

    app.undo_active_tab();
    let common = app.tabs[i]
        .scene
        .session.document
        .get_entity(handle)
        .unwrap()
        .common();
    assert_eq!(common.color, document::types::Color::ByLayer);
    assert!(!common.invisible);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
    assert_eq!(app.tabs[i].history.redo_stack.len(), 1);
    assert!(!app.tabs[i].dirty);

    app.redo_active_tab();
    let common = app.tabs[i]
        .scene
        .session.document
        .get_entity(handle)
        .unwrap()
        .common();
    assert_eq!(common.color, document::types::Color::Index(5));
    assert!(common.invisible);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
    assert!(app.tabs[i].history.redo_stack.is_empty());
    assert!(app.tabs[i].dirty);
}

#[test]
fn entities_set_protocol_envelope_replays_without_a_second_write() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let handle = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let i = app.active_tab;
    let undo_before = app.tabs[i].history.undo_stack.len();
    let request = format!(
        r#"{{"protocol":1,"op":"entities_set","request_id":"entities-set-protocol","document_id":{{doc}},"handles":["{}"],"color":{{"Index":5}},"label":"Protocol cleanup"}}"#,
        handle_text(handle)
    );
    let first = mutate(&mut app, &request);
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(first["result"]["written"], 1);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
    let replay = mutate(&mut app, &request);
    assert_eq!(replay, first);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);

    let changed = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_set","request_id":"entities-set-protocol","document_id":{{doc}},"handles":["{}"],"color":2}}"#,
            handle_text(handle)
        ),
    );
    assert_eq!(changed["code"], "request_id_reused");
    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .color,
        document::types::Color::Index(5)
    );
    let missing = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_set","request_id":"entities-set-missing","document_id":{{doc}},"handles":["{}","FFFFFFFFFFFFFFFF"],"color":1}}"#,
            handle_text(handle)
        ),
    );
    assert_eq!(missing["code"], "entity_absent");
    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .color,
        document::types::Color::Index(5)
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
}

#[test]
fn entities_set_preserves_construction_styling_and_refuses_plugin_owned_writes() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    add_test_layer(&mut app, "Walls");
    add_test_linetype(&mut app, "DASHED");
    let construction = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let ordinary = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let restricted = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let i = app.active_tab;
    {
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity_mut(construction)
            .unwrap()
            .common_mut();
        let mut record = document::xdata::ExtendedDataRecord::new("OCS_BLOCK_CONSTRUCTION");
        record.add_value(document::xdata::XDataValue::Integer16(1));
        record.add_value(document::xdata::XDataValue::Integer16(0));
        common.extended_data.add_record(record);
        common.invisible = true;
    }
    app.tabs[i].dirty = false;
    let construction_before = app.tabs[i]
        .scene
        .session.document
        .get_entity(construction)
        .unwrap()
        .clone();
    let undo_before = app.tabs[i].history.undo_stack.len();
    let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;
    let unchanged = entities_set_core(
        &mut app,
        json!({
            "handles":[handle_text(construction)],
            "layer":"Walls",
            "color":2,
            "linetype":"DASHED",
            "invisible":false,
        }),
    );
    assert_eq!(unchanged["result"]["written"], 0);
    assert_eq!(unchanged["result"]["unchanged"], 1);
    assert_eq!(
        app.tabs[i].scene.session.document.get_entity(construction).unwrap(),
        &construction_before
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
    assert!(!app.tabs[i].dirty);

    let ordinary_before = app.tabs[i]
        .scene
        .session.document
        .get_entity(ordinary)
        .unwrap()
        .clone();
    app.tabs[i]
        .scene
        .session.set_reference_only_membership(restricted, true);
    let reference = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(ordinary),handle_text(restricted)],"color":4}),
    );
    assert_eq!(reference["code"], "reference_only");
    assert_eq!(
        app.tabs[i].scene.session.document.get_entity(ordinary).unwrap(),
        &ordinary_before
    );
    app.tabs[i]
        .scene
        .session.set_reference_only_membership(restricted, false);

    {
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity_mut(restricted)
            .unwrap()
            .common_mut();
        let mut stamp = document::xdata::ExtendedDataRecord::new("CVIFC-CLASS:LINE");
        stamp.add_value(document::xdata::XDataValue::Integer32(1));
        stamp.add_value(document::xdata::XDataValue::String(String::new()));
        stamp.add_value(document::xdata::XDataValue::Integer32(1));
        common.extended_data.add_record(stamp);
    }
    let native_disabled = entities_set_core(
        &mut app,
        json!({"handles":[handle_text(ordinary),handle_text(restricted)],"color":4}),
    );
    assert_eq!(native_disabled["code"], "native_edit_disabled");
    assert_eq!(
        app.tabs[i].scene.session.document.get_entity(ordinary).unwrap(),
        &ordinary_before
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_before);
    assert!(!app.tabs[i].dirty);
}

#[test]
fn entities_set_invalidates_an_arbitrary_block_member() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let line = add_common_test_line(&mut app, document::types::Color::ByLayer);
    let defined = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"block_define","request_id":"set-block-member","document_id":{{doc}},"name":"SET_MEMBER","base":[0,0,0],"handles":["{}"]}}"#,
            handle_text(line)
        ),
    );
    assert_eq!(defined["ok"], true, "{defined}");
    let i = app.active_tab;
    // BLOCK_DEFINE moves the source into the definition and may allocate a
    // fresh member handle; address the stored member, not the erased source.
    let line = app.tabs[i]
        .scene
        .session.document
        .entities()
        .find_map(|entity| {
            matches!(entity, document::EntityType::Line(_)).then(|| entity.common().handle)
        })
        .expect("block member line");
    let member = handle_text(line);
    let geometry_before = app.tabs[i].scene.epochs.geometry_epoch;
    let result = entities_set_core(&mut app, json!({"handles":[member],"color":4}));
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["result"]["written"], 1);
    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(line)
            .unwrap()
            .common()
            .color,
        document::types::Color::Index(4)
    );
    // The edit invalidates the member and the INSERT that shows its block,
    // not the whole drawing.
    let insert = app.tabs[i]
        .scene
        .session.document
        .entities()
        .find_map(|entity| {
            matches!(entity, document::EntityType::Insert(_)).then(|| entity.common().handle)
        })
        .expect("block insert");
    let changes = app.tabs[i]
        .scene
        .replay_since(geometry_before)
        .expect("targeted block invalidation");
    assert!(
        changes.contains(&(line, crate::scene::ChangeKind::Modified)),
        "{changes:?}"
    );
    assert!(
        changes.contains(&(insert, crate::scene::ChangeKind::Modified)),
        "{changes:?}"
    );
    app.undo_active_tab();
    assert_eq!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(line)
            .unwrap()
            .common()
            .color,
        document::types::Color::ByLayer
    );
}

#[test]
fn entities_set_invalidates_a_top_level_dimension_picture_with_undo() {
    use document::entities::{Dimension, DimensionLinear};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut linear =
        DimensionLinear::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    linear.definition_point = Vector3::new(0.0, 5.0, 0.0);
    linear.base.text_middle_point = Vector3::new(5.0, 5.0, 0.0);
    linear.base.block_name = "*D_TEST".into();
    let i = app.active_tab;
    let handle = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Dimension(Box::new(
            Dimension::Linear(linear),
        )));
    app.tabs[i].dirty = false;
    let undo_before = app.tabs[i].history.undo_stack.len();

    let changed =
        entities_set_core(&mut app, json!({"handles":[handle_text(handle)],"color":4}));
    assert_eq!(changed["ok"], true, "{changed}");
    assert_eq!(changed["result"]["written"], 1);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
    let Some(document::EntityType::Dimension(dimension)) =
        app.tabs[i].scene.session.document.get_entity(handle)
    else {
        panic!("dimension missing after entities_set");
    };
    assert_eq!(dimension.base().block_name, "");
    assert_eq!(
        dimension.base().common.color,
        document::types::Color::Index(4)
    );

    app.undo_active_tab();
    let Some(document::EntityType::Dimension(dimension)) =
        app.tabs[i].scene.session.document.get_entity(handle)
    else {
        panic!("dimension missing after undo");
    };
    assert_eq!(dimension.base().block_name, "*D_TEST");
    assert_eq!(
        dimension.base().common.color,
        document::types::Color::ByLayer
    );
    app.redo_active_tab();
    let Some(document::EntityType::Dimension(dimension)) =
        app.tabs[i].scene.session.document.get_entity(handle)
    else {
        panic!("dimension missing after redo");
    };
    assert_eq!(dimension.base().block_name, "");
    assert_eq!(
        dimension.base().common.color,
        document::types::Color::Index(4)
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn entities_set_moves_four_thousand_entities_in_one_call_and_one_undo() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let target_handle = add_test_layer(&mut app, "Bulk Target");
    let handles = add_bulk_test_lines(&mut app, 4_000, |_| document::types::Color::ByLayer);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let undo_before = app.tabs[i].history.undo_stack.len();
    let redo_before = app.tabs[i].history.redo_stack.len();
    let handle_values: Vec<String> = handles.iter().copied().map(handle_text).collect();
    let result = entities_set_core(
        &mut app,
        json!({"handles":handle_values,"layer":"bUlK tArGeT"}),
    );
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        result["result"],
        json!({"requested":4_000,"written":4_000,"unchanged":0})
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
    assert!(app.tabs[i].history.pending.is_none());
    assert!(app.tabs[i].dirty);
    assert!(handles.iter().all(|handle| {
        let common = app.tabs[i]
            .scene
            .session.document
            .get_entity(*handle)
            .unwrap()
            .common();
        common.layer == "Bulk Target" && common.layer_handle == Some(target_handle)
    }));

    app.undo_active_tab();
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
    assert_eq!(app.tabs[i].history.redo_stack.len(), redo_before + 1);
    assert!(handles.iter().all(|handle| {
        app.tabs[i]
            .scene
            .session.document
            .get_entity(*handle)
            .unwrap()
            .common()
            .layer
            == "0"
    }));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn entities_set_resets_ten_thousand_colors_in_one_call_and_one_undo() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let handles = add_bulk_test_lines(&mut app, 10_000, |index| match index % 3 {
        0 => document::types::Color::Index(1),
        1 => document::types::Color::Rgb { r: 24, g: 0, b: 0 },
        _ => document::types::Color::Index(255),
    });
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let undo_before = app.tabs[i].history.undo_stack.len();
    let redo_before = app.tabs[i].history.redo_stack.len();
    let handle_values: Vec<String> = handles.iter().copied().map(handle_text).collect();
    let request = json!({"handles":handle_values,"color":"ByLayer"});
    let result = entities_set_core(&mut app, request.clone());
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(
        result["result"],
        json!({"requested":10_000,"written":10_000,"unchanged":0})
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before + 1);
    assert!(app.tabs[i].history.pending.is_none());
    assert!(app.tabs[i].dirty);
    assert!(handles.iter().all(|handle| {
        app.tabs[i]
            .scene
            .session.document
            .get_entity(*handle)
            .unwrap()
            .common()
            .color
            == document::types::Color::ByLayer
    }));

    let history_after_write = app.tabs[i].history.undo_stack.len();
    let geometry_after_write = app.tabs[i].scene.epochs.geometry_epoch;
    let replay = entities_set_core(&mut app, request);
    assert_eq!(
        replay["result"],
        json!({"requested":10_000,"written":0,"unchanged":10_000})
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), history_after_write);
    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, geometry_after_write);

    app.undo_active_tab();
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo_before);
    assert_eq!(app.tabs[i].history.redo_stack.len(), redo_before + 1);
    assert!(handles.iter().all(|handle| {
        app.tabs[i]
            .scene
            .session.document
            .get_entity(*handle)
            .unwrap()
            .common()
            .color
            != document::types::Color::ByLayer
    }));
}

#[test]
fn entities_delete_erases_by_handle_and_validates() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handle = q["entities"][0]["handle"].as_str().unwrap().to_owned();

    // A missing handle aborts the whole batch.
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_delete","request_id":"d0","document_id":{{doc}},"handles":["{handle}","FF"]}}"#
        ),
    );
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "entity_absent");
    assert!(r["error"].as_str().unwrap().contains("FF"));
    assert_eq!(count_type(&mut app, "Line"), 1);

    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_delete","request_id":"d1","document_id":{{doc}},"handles":["{handle}"]}}"#
        ),
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["erased"], 1);
    assert_eq!(count_type(&mut app, "Line"), 0);

    // Undo brings the line back.
    app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!(count_type(&mut app, "Line"), 1);
}

#[test]
fn entities_delete_counts_what_is_gone_and_lists_what_stays() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handle = q["entities"][0]["handle"].as_str().unwrap().to_owned();
    let tab = app.active_tab;
    app.tabs[tab]
        .scene
        .session.document
        .layers
        .get_mut("0")
        .unwrap()
        .flags
        .locked = true;
    app.tabs[tab].dirty = false;

    // On a locked layer the line stays; listed twice, it is one object.
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_delete","request_id":"d0","document_id":{{doc}},"handles":["{handle}","{handle}"]}}"#
        ),
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["erased"], 0);
    assert_eq!(
        r["result"]["skipped"],
        json!([{ "handle": handle, "reason": "locked" }])
    );
    assert_eq!(count_type(&mut app, "Line"), 1);
    assert!(!app.tabs[tab].dirty, "nothing was erased");

    app.tabs[tab]
        .scene
        .session.document
        .layers
        .get_mut("0")
        .unwrap()
        .flags
        .locked = false;
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_delete","request_id":"d1","document_id":{{doc}},"handles":["{handle}","{handle}"]}}"#
        ),
    );
    assert_eq!(r["result"]["erased"], 1);
    assert_eq!(r["result"]["skipped"], json!([]));
    assert_eq!(count_type(&mut app, "Line"), 0);
}

#[test]
fn entities_transform_moves_and_copies() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let handle =
        app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_owned();

    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"t1","document_id":{{doc}},"handles":["{handle}"],"action":"move","vector":[5,0]}}"#
        ),
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["affected"], 1);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
    assert_eq!(q["entities"][0]["start"], json!([5.0, 0.0, 0.0]));

    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"t2","document_id":{{doc}},"handles":["{handle}"],"action":"copy","vector":[0,10]}}"#
        ),
    );
    assert_eq!(r["result"]["created"].as_array().unwrap().len(), 1);
    assert_eq!(count_type(&mut app, "Line"), 2);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
    let starts: Vec<(f64, f64)> = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["start"][0].as_f64().unwrap(),
                e["start"][1].as_f64().unwrap(),
            )
        })
        .collect();
    assert!(starts.contains(&(5.0, 0.0)));
    assert!(starts.contains(&(5.0, 10.0)));
}

/// A reference is measured through its definition, so the read of a scaled
/// and rotated one prints the box it actually draws rather than the
/// insertion point. The definition spans `x 0..20, y 0..13` from its base
/// point; ×2 about the origin makes it `x 0..40, y 0..26` and a further
/// 90° counter-clockwise turn makes it `x -26..0, y 0..40`.
#[test]
fn a_transformed_reference_reads_the_box_it_draws() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 20,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,13"}"#);
    let lines = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let joined = lines["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entity| format!("\"{}\"", entity["handle"].as_str().unwrap()))
        .collect::<Vec<_>>()
        .join(",");
    let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
        .as_u64()
        .unwrap();
    let defined = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"rb1","document_id":{doc},"name":"READBOX","base":[0,0,0],"handles":[{joined}]}}"#
    ));
    assert_eq!(defined["ok"], true, "{defined}");
    let insert =
        app.automation_op(r#"{"op":"query","type":"Insert","detail":"summary"}"#)["entities"]
            [0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();

    let scaled = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"rb2","document_id":{{doc}},"handles":["{insert}"],"action":"scale","center":[0,0],"factor":2}}"#
        ),
    );
    assert_eq!(scaled["ok"], true, "{scaled}");
    let turned = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"rb3","document_id":{{doc}},"handles":["{insert}"],"action":"rotate","center":[0,0],"angle_deg":90}}"#
        ),
    );
    assert_eq!(turned["ok"], true, "{turned}");

    let q = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#);
    assert_eq!(q["count"], 1, "{q}");
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let bounds = &q["entities"][0]["bounds"];
    let (min, max) = (&bounds["min"], &bounds["max"]);
    assert!(
        close(min[0].as_f64().unwrap(), -26.0),
        "the turned box starts at x -26: {bounds}"
    );
    assert!(close(min[1].as_f64().unwrap(), 0.0), "and y 0: {bounds}");
    assert!(
        close(max[0].as_f64().unwrap(), 0.0),
        "it ends at x 0: {bounds}"
    );
    assert!(close(max[1].as_f64().unwrap(), 40.0), "and y 40: {bounds}");
}

#[test]
fn entities_transform_rotates_scales_and_mirrors() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 10,0 20,0"}"#);
    let handle =
        app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"][0]
            ["handle"]
            .as_str()
            .unwrap()
            .to_owned();
    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;

    // Rotate 90° CCW about the origin: (10,0)→(0,10), (20,0)→(0,20).
    mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"t3","document_id":{{doc}},"handles":["{handle}"],"action":"rotate","center":[0,0],"angle_deg":90}}"#
        ),
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
    assert!(close(q["entities"][0]["start"][0].as_f64().unwrap(), 0.0));
    assert!(close(q["entities"][0]["start"][1].as_f64().unwrap(), 10.0));
    assert!(close(q["entities"][0]["end"][1].as_f64().unwrap(), 20.0));

    // Scale ×2 about the origin: (0,10)→(0,20).
    mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"t4","document_id":{{doc}},"handles":["{handle}"],"action":"scale","center":[0,0],"factor":2}}"#
        ),
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
    assert!(close(q["entities"][0]["start"][1].as_f64().unwrap(), 20.0));

    // Mirror about the X axis, keeping the original as a copy.
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"t5","document_id":{{doc}},"handles":["{handle}"],"action":"mirror","axis":[[0,0],[10,0]],"copy":true}}"#
        ),
    );
    assert_eq!(r["result"]["created"].as_array().unwrap().len(), 1);
    assert_eq!(count_type(&mut app, "Line"), 2);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
    let ys: Vec<f64> = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["start"][1].as_f64().unwrap())
        .collect();
    assert!(ys.iter().any(|y| close(*y, 20.0)));
    assert!(ys.iter().any(|y| close(*y, -20.0)));

    // A degenerate mirror axis is rejected up front.
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"t6","document_id":{{doc}},"handles":["{handle}"],"action":"mirror","axis":[[0,0],[0,0]]}}"#
        ),
    );
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "invalid_axis");
}

#[test]
fn entities_transform_arrays_a_grid_of_copies() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 1"}"#);
    let handle =
        app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)["entities"]
            [0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"t7","document_id":{{doc}},"handles":["{handle}"],"action":"array","rows":2,"columns":3,"row_spacing":10,"column_spacing":20}}"#
        ),
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    // rows × columns − 1 copies join the original.
    assert_eq!(count_type(&mut app, "Circle"), 6);
    let q = app.automation_op(r#"{"op":"query","type":"Circle","detail":"full"}"#);
    let centers: Vec<(f64, f64)> = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["center"][0].as_f64().unwrap(),
                e["center"][1].as_f64().unwrap(),
            )
        })
        .collect();
    assert!(centers.contains(&(40.0, 10.0))); // column 2 (0-based), row 1
    assert!(centers.contains(&(0.0, 0.0))); // original untouched
}

#[test]
fn xdata_round_trips_with_implicit_regapp() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let handle =
        app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)["entities"]
            [0]["handle"]
            .as_str()
            .unwrap()
            .to_owned();

    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"xdata_set","request_id":"x1","document_id":{{doc}},"handles":["{handle}"],"app":"SPM","data":[{{"code":1000,"value":"PAGE-01"}},{{"code":1070,"value":7}},{{"code":1040,"value":1.5}}]}}"#
        ),
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["updated"], 1);

    // The APPID table entry was registered implicitly.
    let i = app.active_tab;
    assert!(app.tabs[i].scene.session.document.app_ids.contains("SPM"));

    // Read it back through the query path (no request_id needed).
    let q = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"xdata_get","handles":["{handle}"],"app":"SPM"}}"#
    ));
    assert_eq!(q["ok"], true);
    let values = &q["items"][0]["xdata"]["SPM"];
    assert_eq!(values[0], "PAGE-01");
    assert_eq!(values[1], 7);
    assert_eq!(values[2], 1.5);

    // Another application's data is invisible under an app filter…
    let q = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"xdata_get","handles":["{handle}"],"app":"OTHER"}}"#
    ));
    assert_eq!(q["items"][0]["xdata"].as_object().unwrap().len(), 0);

    // …and an empty data list removes the record.
    mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"xdata_set","request_id":"x2","document_id":{{doc}},"handles":["{handle}"],"app":"SPM","data":[]}}"#
        ),
    );
    let q = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"xdata_get","handles":["{handle}"]}}"#
    ));
    assert_eq!(q["items"][0]["xdata"].as_object().unwrap().len(), 0);

    // Unsupported codes are refused before anything is written.
    let r = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"xdata_set","request_id":"x3","document_id":{{doc}},"handles":["{handle}"],"app":"SPM","data":[{{"code":9999,"value":1}}]}}"#
        ),
    );
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "invalid_xdata");
}
