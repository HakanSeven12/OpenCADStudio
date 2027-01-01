//! Groups, plots, blocks, exports and the text operations.

use super::*;

#[test]
fn group_create_and_selection_sets() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 1,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let q = app.automation_op(r#"{"op":"query","detail":"summary"}"#);
    let handles: Vec<String> = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
        .collect();
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"group_create","request_id":"g1","document_id":{doc},"name":"FRAME","handles":[{}]}}"#,
        handles.join(",")
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let objects = &app.tabs[app.active_tab].scene.session.document.objects;
    assert!(objects.values().any(|o| matches!(
        o,
        document::objects::ObjectType::Group(group) if group.name == "FRAME"
    )));

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"selection_set_save","request_id":"s1","document_id":{doc},"name":"frame-set","handles":[{}]}}"#,
        handles.join(",")
    ));
    assert_eq!(r["result"]["count"], 2);

    // Load recalls (and selects by default).
    app.automation_op(r#"{"op":"select","clear":true}"#);
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"selection_set_load","request_id":"s2","document_id":{doc},"name":"frame-set"}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["selected"], 2);

    // Unknown set refused.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"selection_set_load","request_id":"s3","document_id":{doc},"name":"ghost"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "selection_set_missing");
}

#[test]
fn plot_per_page_writes_one_pdf_per_layout() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 100,80"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    app.automation_op(&format!(
        r#"{{"protocol":1,"op":"layout_create","request_id":"pp0","document_id":{doc},"name":"PLAN"}}"#
    ));
    let out = std::env::temp_dir().join(format!("ocs_pp_{}.pdf", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let op = out.to_string_lossy().replace('\\', "\\\\");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"plot","request_id":"pp1","document_id":{doc},"path":"{op}","layout":"all","per_page":true}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let files = r["result"]["files"].as_array().unwrap();
    let expected = app.tabs[app.active_tab].scene.layout_names().len();
    assert_eq!(files.len(), expected, "one PDF per layout");
    for file in files {
        let bytes = std::fs::read(file["path"].as_str().unwrap()).expect("per-page pdf");
        assert!(bytes.starts_with(b"%PDF"));
        let _ = std::fs::remove_file(file["path"].as_str().unwrap());
    }
}

#[test]
fn plotting_every_layout_leaves_out_an_empty_model() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let layouts = app.tabs[app.active_tab].scene.layout_names();
    let sheet = layouts.iter().find(|name| *name != "Model").unwrap().clone();
    let shown = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"layout_activate","request_id":"sheet","document_id":{doc},"name":"{sheet}"}}"#
    ));
    assert_eq!(shown["ok"], true, "{shown}");
    app.automation_op(r#"{"op":"run","cmd":"LINE 10,10 100,80"}"#);
    let out = std::env::temp_dir().join(format!("ocs_all_{}.pdf", std::process::id()));
    let op = out.to_string_lossy().replace('\\', "\\\\");
    let mut plot = |id: &str, layout: &str, per_page: bool| {
        app.automation_op(&format!(
            r#"{{"protocol":1,"op":"plot","request_id":"{id}","document_id":{doc},"path":"{op}","layout":"{layout}","per_page":{per_page}}}"#
        ))
    };

    let all = plot("all", "all", false);
    assert_eq!(all["ok"], true, "{all}");
    let plotted = all["result"]["layouts"].as_array().unwrap();
    assert!(plotted.iter().any(|name| *name == sheet), "{all}");
    assert!(plotted.iter().all(|name| *name != "Model"), "{all}");
    assert_eq!(all["result"]["pages"], plotted.len(), "{all}");
    let skipped = all["result"]["skipped"].as_array().unwrap();
    assert!(skipped.iter().any(|name| *name == "Model"), "{all}");

    // Files keep the name of the layout they hold.
    let files = plot("files", "all", true);
    assert_eq!(files["ok"], true, "{files}");
    let files = files["result"]["files"].as_array().unwrap().clone();
    assert_eq!(files.len(), plotted.len());
    assert!(files.iter().any(|file| file["layout"] == sheet.as_str()));
    for file in &files {
        assert_ne!(file["layout"], "Model");
        let _ = std::fs::remove_file(file["path"].as_str().unwrap());
    }

    // Asked for by name, the empty layout is still an error.
    assert_eq!(plot("model", "Model", false)["ok"], false);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn entities_create_supports_control_and_fit_point_splines() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let control = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"spline-control","document_id":{doc},"entities":[
            {"type":"Spline","degree":2,"knots":[0,0,0,1,1,1],"control_points":[[0,0,0],[5,5,0],[10,0,0]],"weights":[1,2,1],"layer":"CURVES"}
        ]}"#,
    );
    assert_eq!(control["ok"], true, "{control}");
    let fit = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"spline-fit","document_id":{doc},"entities":[
            {"type":"Spline","degree":3,"fit_points":[[20,0],[25,5],[30,0]]}
        ]}"#,
    );
    assert_eq!(fit["ok"], true, "{fit}");
    let query = app.automation_op(r#"{"op":"query","type":"Spline","detail":"geometry"}"#);
    assert_eq!(query["count"], 2, "{query}");
    let control_entity = query["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["layer"] == "CURVES")
        .unwrap();
    assert_eq!(control_entity["degree"], 2, "{control_entity}");
    assert_eq!(
        control_entity["control_points"].as_array().unwrap().len(),
        3
    );
    assert_eq!(control_entity["weights"], json!([1.0, 2.0, 1.0]));
}

#[test]
fn hatch_boundary_is_flattened_in_query() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"h1","document_id":{doc},"entities":[
            {"type":"Hatch","boundary":[[0,0],[10,0],[10,10],[0,10]],"solid":true}
        ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let q = app.automation_op(r#"{"op":"query","type":"Hatch","detail":"full"}"#);
    assert_eq!(q["count"], 1);
    let boundary = q["entities"][0]["boundary"].as_array().expect("boundary");
    assert_eq!(boundary[0].as_array().unwrap().len(), 4);
}

#[test]
fn diagnostic_layer_survives_plain_io_round_trip() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"dg1","document_id":{doc},"entities":[
            {"type":"Point","location":[1,1],"layer":"Walls"}
        ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["layers_created"], json!(["Walls"]));

    // Direct io round trip on a clone of the document.
    let doc = app.tabs[app.active_tab].scene.session.document.clone();
    let bytes =
        crate::io::save_to_bytes(&doc, "dxf", document::DxfVersion::AC1032).expect("save to bytes");
    let path = std::env::temp_dir().join(format!("ocs_diag_{}.dxf", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    let loaded = crate::io::load_file(&path).expect("load back");
    let _ = std::fs::remove_file(&path);
    let names: Vec<String> = loaded.layers.iter().map(|l| l.name.clone()).collect();
    assert!(
        names.iter().any(|n| n == "Walls"),
        "Walls lost in plain io round trip; layers = {names:?}"
    );
}

#[test]
fn block_delete_and_define_replace_manage_definitions() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 1,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let q = app.automation_op(r#"{"op":"query","detail":"summary"}"#);
    let joined = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
        .collect::<Vec<_>>()
        .join(",");
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"bl0","document_id":{doc},"name":"MARK","base":[0,0,0],"handles":[{joined}]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(count_type(&mut app, "Insert"), 1);

    // Re-import parity (CF-01.3): replace drops the previous definition,
    // its children and its insert inside one undoable step.
    app.automation_op(r#"{"op":"run","cmd":"POINT 9,9"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Point","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"bl1","document_id":{doc},"name":"MARK","base":[0,0,0],"handles":["{handle}"],"replace":true}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(
        count_type(&mut app, "Insert"),
        1,
        "one insert after replace"
    );
    assert_eq!(count_type(&mut app, "Line"), 0, "old children erased");
    assert_eq!(count_type(&mut app, "Circle"), 0, "old children erased");

    // A definition the insert still points at is refused; "force":true erases
    // the referencing inserts in the same undo step.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_delete","request_id":"bl1b","document_id":{doc},"name":"MARK"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "block_referenced");
    assert_eq!(
        count_type(&mut app, "Insert"),
        1,
        "the insert survived the refusal"
    );

    // Delete removes the insert, the markers, the children and the record.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_delete","request_id":"bl2","document_id":{doc},"name":"MARK","force":true}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(
        r["result"]["references"].as_u64().unwrap(),
        1,
        "the forced delete reports what it overrode"
    );
    assert!(
        r["result"]["erased"].as_u64().unwrap() >= 3,
        "insert + markers + child"
    );
    assert_eq!(count_type(&mut app, "Insert"), 0);

    // Unknown names and protected layout records are refused.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_delete","request_id":"bl3","document_id":{doc},"name":"GHOST"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "block_missing");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_delete","request_id":"bl4","document_id":{doc},"name":"*Model_Space"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "block_protected");
}

#[test]
fn wblock_normalize_shifts_the_export_to_the_origin() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 100,200 110,210"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let out = std::env::temp_dir().join(format!("ocs_wbnorm_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let op = out.to_string_lossy().replace('\\', "\\\\");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"wblock","request_id":"wn1","document_id":{doc},"path":"{op}","handles":["{handle}"],"normalize":true}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["normalized"], true);
    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"open","path":"{op}"}}"#))["ok"],
        true
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"full"}"#);
    assert_eq!(q["entities"][0]["start"], json!([0.0, 0.0, 0.0]));
    assert_eq!(q["entities"][0]["end"], json!([10.0, 10.0, 0.0]));
    let header = &app.tabs[app.active_tab].scene.session.document.header;
    assert_eq!(
        header.model_space_extents_min,
        document::types::Vector3::new(0.0, 0.0, 0.0)
    );
    assert_eq!(
        header.model_space_extents_max,
        document::types::Vector3::new(10.0, 10.0, 0.0)
    );
    let _ = std::fs::remove_file(&out);
}

#[test]
fn wblock_export_carries_the_saved_header_values() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,20"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let out = std::env::temp_dir().join(format!("ocs_wbhdr_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let op = out.to_string_lossy().replace('\\', "\\\\");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"wblock","request_id":"wh1","document_id":{doc},"path":"{op}","handles":["{handle}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);

    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"open","path":"{op}"}}"#))["ok"],
        true
    );
    let header = &app.tabs[app.active_tab].scene.session.document.header;
    assert_eq!(header.measurement, 1);
    assert_eq!(header.insertion_units, 6);
    assert!(header.create_date_julian > 0.0, "creation stamp");
    assert!(header.update_date_julian > 0.0, "update stamp");
    assert_eq!(
        header.model_space_extents_min,
        document::types::Vector3::new(0.0, 0.0, 0.0)
    );
    assert_eq!(
        header.model_space_extents_max,
        document::types::Vector3::new(10.0, 20.0, 0.0)
    );
    let _ = std::fs::remove_file(&out);
}

#[test]
fn file_identity_is_stable_and_survives_a_round_trip() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r1 = mutate(
        &mut app,
        r#"{"protocol":1,"op":"file_identity","request_id":"fi1","document_id":{doc}}"#,
    );
    assert_eq!(r1["ok"], true, "{}", r1["error"]);
    assert_eq!(r1["result"]["created"], true);
    let identity = r1["result"]["identity"].as_str().unwrap().to_owned();
    assert_eq!(identity.len(), 36, "RFC 4122 shape: {identity}");
    assert_eq!(&identity[8..9], "-");

    // Idempotent: the second call returns the same identity.
    let r2 = mutate(
        &mut app,
        r#"{"protocol":1,"op":"file_identity","request_id":"fi2","document_id":{doc}}"#,
    );
    assert_eq!(r2["result"]["created"], false);
    assert_eq!(r2["result"]["identity"], identity.as_str());

    // renew mints a fresh one.
    let r3 = mutate(
        &mut app,
        r#"{"protocol":1,"op":"file_identity","request_id":"fi3","document_id":{doc},"renew":true}"#,
    );
    let renewed = r3["result"]["identity"].as_str().unwrap().to_owned();
    assert_ne!(renewed, identity);

    // The marker survives a save → open round trip.
    let path = std::env::temp_dir().join(format!("ocs_fid_{}.dwg", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let p = path.to_string_lossy().replace('\\', "\\\\");
    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#))["ok"],
        true
    );
    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#))["ok"],
        true
    );
    let r4 = mutate(
        &mut app,
        r#"{"protocol":1,"op":"file_identity","request_id":"fi4","document_id":{doc}}"#,
    );
    assert_eq!(r4["result"]["identity"], renewed.as_str());
    drop(app);
    let sidecar = path.with_file_name(format!(
        ".{}.ocs.lock",
        path.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn state_reports_the_hand_seed() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let before = u64::from_str_radix(state["hand_seed"].as_str().unwrap(), 16).unwrap();
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 1,1"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let after = u64::from_str_radix(state["hand_seed"].as_str().unwrap(), 16).unwrap();
    assert!(after > before, "issuing a handle advances the seed");
}

#[test]
fn text_search_op_queries_text_and_attributes() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"ts_c1","document_id":{doc},"entities":[
            {"type":"Text","position":[0,0,0],"value":"CIRTUITS 28-09-2026","layer":"0"},
            {"type":"MText","position":[10,0,0],"value":"{\\fCentury Gothic;POMPE A EAU}","layer":"0"},
            {"type":"Text","position":[20,0,0],"value":"BAROMETRE","layer":"0"},
            {"type":"Text","position":[30,0,0],"value":"10 BAR","layer":"0"}
        ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);

    // Case-insensitive search finds CIRTUITS
    let res = app.automation_op(r#"{"op":"text_search","find":"cirtuits"}"#);
    assert_eq!(res["ok"], true);
    assert_eq!(res["count"], 1);
    assert_eq!(res["matches"][0]["match_text"], "cirtuits");
    assert_eq!(res["matches"][0]["plain_text"], "CIRTUITS 28-09-2026");

    // Case-sensitive search with wrong case finds nothing
    let res_cs = app.automation_op(r#"{"op":"text_search","find":"cirtuits","match_case":true}"#);
    assert_eq!(res_cs["ok"], true);
    assert_eq!(res_cs["count"], 0);

    // Whole-word search: "bar" matches "10 BAR" but not "BAROMETRE"
    let res_ww = app.automation_op(r#"{"op":"text_search","find":"bar","whole_word":true}"#);
    assert_eq!(res_ww["ok"], true);
    assert_eq!(res_ww["count"], 1);
    assert_eq!(res_ww["matches"][0]["plain_text"], "10 BAR");

    // Non-whole-word search finds both "BAROMETRE" and "10 BAR"
    let res_all = app.automation_op(r#"{"op":"text_search","find":"bar","whole_word":false}"#);
    assert_eq!(res_all["ok"], true);
    assert_eq!(res_all["count"], 2);
}

/// A list of handles that names nothing never means the whole drawing, and a
/// dimension is found by what it shows (#6402).
#[test]
fn text_ops_stay_with_the_handles_and_the_scope_given() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"th_c1","document_id":{doc},"entities":[
            {"type":"Text","position":[0,0,0],"value":"VALVE","layer":"0"},
            {"type":"Text","position":[9,0,0],"value":"VALVE","layer":"0"}
        ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);
    for (handles, code) in [("[]", "handles_required"), (r#"["zz"]"#, "invalid_handle")] {
        for op in ["text_search", "text_audit", "text_replace"] {
            let res = app.automation_op(&format!(
                r#"{{"op":"{op}","find":"VALVE","replace":"PUMP","handles":{handles}}}"#
            ));
            assert_eq!(res["code"], code, "{op} {handles}: {res}");
        }
    }
    let found = app.automation_op(r#"{"op":"text_search","find":"VALVE","scope":"model_space"}"#);
    assert_eq!(found["count"], 2, "{found}");
    assert_eq!(app.automation_op(r#"{"op":"text_search","find":"VALVE","scope":"blocks"}"#)["count"], 0);
    let one = found["matches"][0]["handle"].as_str().unwrap();
    let res = app.automation_op(&format!(
        r#"{{"op":"text_replace","find":"VALVE","replace":"PUMP","handles":["{one}"]}}"#
    ));
    assert_eq!(res["entities_changed"], 1, "{res}");

    // From another layout, model space is no block definition.
    let i = app.active_tab;
    app.tabs[i].scene.session.current_layout = "Layout1".to_string();
    assert_eq!(app.automation_op(r#"{"op":"text_search","find":"VALVE","scope":"blocks"}"#)["count"], 0);
    let away = app.automation_op(r#"{"op":"text_search","find":"VALVE","scope":"model_space"}"#);
    assert_eq!((&away["count"], &away["matches"][0]["space"]), (&json!(1), &json!("layout")), "{away}");

    let mut dim = document::entities::DimensionAligned::new(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(1234.0, 0.0, 0.0),
    );
    dim.definition_point = document::types::Vector3::new(1234.0, 50.0, 0.0);
    dim.base.actual_measurement = 1234.0;
    app.tabs[i].scene.add_entity(document::EntityType::Dimension(Box::new(
        document::entities::Dimension::Aligned(dim),
    )));
    let shown = app.automation_op(r#"{"op":"text_search","find":"1234"}"#);
    assert_eq!((&shown["count"], &shown["matches"][0]["raw_value"]), (&json!(1), &json!("")), "{shown}");
}

#[test]
fn text_replace_op_batch_replaces_preserves_formatting_and_undoes() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"tr_c1","document_id":{doc},"entities":[
            {"type":"Text","position":[0,0,0],"value":"VANNE A ARRET","layer":"0"},
            {"type":"MText","position":[10,0,0],"value":"{\\fCentury Gothic|b0|i0;V15-CUVE EAU NON TRAITE}","layer":"0"}
        ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);

    // Execute batch replace with 2 pairs in one atomic step
    let rep = mutate(
        &mut app,
        r#"{"protocol":1,"op":"text_replace","request_id":"tr_r1","document_id":{doc},"pairs":[
            {"find":"NON TRAITE","replace":"NON TRAITÉE"},
            {"find":"VANNE A ARRET","replace":"VANNE D'ARRÊT"}
        ]}"#,
    );
    assert_eq!(rep["ok"], true, "{}", rep["error"]);
    assert_eq!(rep["result"]["replaced"], 2);
    assert_eq!(rep["result"]["entities_changed"], 2);

    // Verify MText formatting codes were preserved
    let q = app.automation_op(r#"{"op":"text_search","find":"NON TRAITÉE"}"#);
    assert_eq!(q["ok"], true);
    assert_eq!(q["count"], 1);
    let raw = q["matches"][0]["raw_value"].as_str().unwrap();
    assert!(
        raw.contains("Century Gothic"),
        "raw MText should keep font format code: {raw}"
    );
    assert!(
        raw.contains("NON TRAITÉE"),
        "raw MText should contain replaced text: {raw}"
    );

    // Verify Text was replaced
    let q2 = app.automation_op(r#"{"op":"text_search","find":"VANNE D'ARRÊT"}"#);
    assert_eq!(q2["ok"], true);
    assert_eq!(q2["count"], 1);

    // Undo restores the original text in one step
    app.automation_op(r#"{"op":"undo"}"#);
    let q_orig = app.automation_op(r#"{"op":"text_search","find":"NON TRAITE"}"#);
    assert_eq!(q_orig["ok"], true);
    assert_eq!(q_orig["count"], 1);

    let q_orig2 = app.automation_op(r#"{"op":"text_search","find":"VANNE A ARRET"}"#);
    assert_eq!(q_orig2["ok"], true);
    assert_eq!(q_orig2["count"], 1);
}

#[test]
fn text_audit_op_simulates_dry_run_checks_terms_and_dictionary() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"ta_c1","document_id":{doc},"entities":[
            {"type":"Text","position":[0,0,0],"value":"CIRTUITS 28-09-2026","layer":"0"},
            {"type":"MText","position":[10,0,0],"value":"{\\fCentury Gothic;CUVE EAU NON TRAITE}","layer":"0"},
            {"type":"Text","position":[20,0,0],"value":"POMPE A EAU","layer":"0"}
        ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);

    // Test text_audit with pairs, check_terms, and dictionary
    let audit_res = app.automation_op(
        r#"{
            "op":"text_audit",
            "pairs":[
                {"find":"CIRTUITS","replace":"CIRCUITS"},
                {"find":"NON TRAITE","replace":"NON TRAITÉE"},
                {"find":"INEXISTANT_PAIR","replace":"REPLACEMENT"}
            ],
            "check_terms":["CIRTUITS", "NON TRAITE", "INEXISTANT_TERM"],
            "dictionary":["EAU", "POMPE", "28-09-2026"]
        }"#,
    );
    assert_eq!(audit_res["ok"], true, "{}", audit_res["error"]);

    // Check summary
    assert_eq!(audit_res["summary"]["pairs_total"], 3);
    assert_eq!(audit_res["summary"]["pairs_unmatched"], 1);
    assert_eq!(audit_res["summary"]["check_terms_total"], 3);
    assert_eq!(audit_res["summary"]["check_terms_found"], 2);

    // Unmatched reporting
    assert_eq!(audit_res["unmatched_pairs"], json!(["INEXISTANT_PAIR"]));
    assert_eq!(
        audit_res["unmatched_check_terms"],
        json!(["INEXISTANT_TERM"])
    );

    // Simulated changes has 2 entries (Text and MText)
    let changes = audit_res["simulated_changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0]["find"], "CIRTUITS");
    assert_eq!(changes[0]["replace"], "CIRCUITS");
    assert_eq!(changes[0]["replaced"], 1);
    assert!(changes[1]["after"]
        .as_str()
        .unwrap()
        .contains("NON TRAITÉE"));

    // Suspect matches
    let suspects = audit_res["suspect_matches"].as_array().unwrap();
    assert_eq!(suspects.len(), 2);

    // Verify document was NOT mutated (pure read op)
    let q = app.automation_op(r#"{"op":"text_search","find":"CIRTUITS"}"#);
    assert_eq!(q["ok"], true);
    assert_eq!(q["count"], 1);
}

#[test]
fn text_replace_op_supports_dry_run_without_mutating_or_undo() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"tr_dry1","document_id":{doc},"entities":[
            {"type":"Text","position":[0,0,0],"value":"TEST BEFORE REPLACE","layer":"0"}
        ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);

    // Run text_replace with dry_run = true
    let dry_res = mutate(
        &mut app,
        r#"{"protocol":1,"op":"text_replace","request_id":"tr_sim1","document_id":{doc},"find":"BEFORE","replace":"AFTER","dry_run":true}"#,
    );
    assert_eq!(dry_res["ok"], true, "{}", dry_res["error"]);
    assert_eq!(dry_res["result"]["dry_run"], true);
    assert_eq!(dry_res["result"]["replaced"], 1);
    assert_eq!(dry_res["result"]["entities_changed"], 1);

    // Verify the document was NOT modified
    let q_before = app.automation_op(r#"{"op":"text_search","find":"TEST BEFORE REPLACE"}"#);
    assert_eq!(q_before["ok"], true);
    assert_eq!(q_before["count"], 1);

    let q_after = app.automation_op(r#"{"op":"text_search","find":"TEST AFTER REPLACE"}"#);
    assert_eq!(q_after["ok"], true);
    assert_eq!(q_after["count"], 0);

    // Now run with dry_run = false
    let real_res = mutate(
        &mut app,
        r#"{"protocol":1,"op":"text_replace","request_id":"tr_real1","document_id":{doc},"find":"BEFORE","replace":"AFTER","dry_run":false}"#,
    );
    assert_eq!(real_res["ok"], true, "{}", real_res["error"]);
    assert_eq!(real_res["result"]["replaced"], 1);

    // Now it was modified
    let q_after2 = app.automation_op(r#"{"op":"text_search","find":"TEST AFTER REPLACE"}"#);
    assert_eq!(q_after2["ok"], true);
    assert_eq!(q_after2["count"], 1);

    // Undo restores it
    app.automation_op(r#"{"op":"undo"}"#);
    let q_undone = app.automation_op(r#"{"op":"text_search","find":"TEST BEFORE REPLACE"}"#);
    assert_eq!(q_undone["ok"], true);
    assert_eq!(q_undone["count"], 1);
}

#[test]
fn text_audit_system_spellcheck_flags_misspelled_words() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let r = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"sp_c1","document_id":{doc},"entities":[
            {"type":"Text","position":[0,0,0],"value":"The cirtuit breaker is conected","layer":"0"},
            {"type":"Text","position":[10,0,0],"value":"correct english text here","layer":"0"}
        ]}"#,
    );
    assert_eq!(r["ok"], true, "{}", r["error"]);

    // Run text_audit with system_spellcheck enabled, English language,
    // and an agent dictionary that whitelists "breaker"
    let audit = app.automation_op(
        r#"{
            "op":"text_audit",
            "system_spellcheck": true,
            "language": "en-US",
            "suggest": true,
            "dictionary": ["breaker", "the"]
        }"#,
    );
    assert_eq!(audit["ok"], true, "{}", audit["error"]);

    // system_speller metadata should be present regardless of availability
    let sp = &audit["system_speller"];
    assert_eq!(sp["enabled"], true);

    if sp["available"].as_bool() == Some(true) {
        // Backend should be reported (e.g. "windows" on Windows)
        assert!(!sp["backend"].as_str().unwrap().is_empty());
        assert!(sp["language"].as_str().is_some());

        // "cirtuit" and "conected" should be flagged as unrecognized
        let words = audit["unrecognized_words"].as_array().unwrap();
        let flagged: Vec<&str> = words.iter().filter_map(|w| w["word"].as_str()).collect();
        assert!(
            flagged.iter().any(|w| w.eq_ignore_ascii_case("cirtuit")),
            "expected 'cirtuit' to be flagged, got: {:?}",
            flagged
        );
        assert!(
            flagged.iter().any(|w| w.eq_ignore_ascii_case("conected")),
            "expected 'conected' to be flagged, got: {:?}",
            flagged
        );

        // "breaker" should NOT be flagged (it's in the agent dictionary)
        assert!(
            !flagged.iter().any(|w| w.eq_ignore_ascii_case("breaker")),
            "expected 'breaker' to be whitelisted by agent dict, got: {:?}",
            flagged
        );

        // At least one flagged word should have suggestions — except from a
        // bare Linux wordlist, which can tell a word is unknown but has no
        // way to suggest one without the hunspell CLI.
        let has_suggestions = words.iter().any(|w| {
            w["suggestions"]
                .as_array()
                .map(|a| !a.is_empty())
                .unwrap_or(false)
        });
        assert!(
            has_suggestions || sp["backend"] == "linux_system",
            "expected at least one word to have suggestions"
        );

        // Summary should reflect unrecognized words
        assert!(
            audit["summary"]["unrecognized_words_count"]
                .as_u64()
                .unwrap()
                >= 2,
            "expected at least 2 unrecognized words in summary"
        );
    } else {
        // System speller not available (e.g. CI without spell-check service)
        // Just verify the response structure is well-formed
        assert!(audit["unrecognized_words"].is_array());
        eprintln!(
            "System spellcheck not available (backend: {}), skipping content assertions",
            sp["backend"]
        );
    }
}
