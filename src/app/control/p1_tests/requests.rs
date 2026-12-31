//! Layout targets, file input and viewport requests.

use super::*;

#[test]
fn layout_targeting_isolates_reads_and_writes_without_switching_tabs() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    assert_eq!(
        app.tabs[app.active_tab].scene.session.current_layout,
        "Model"
    );

    // Create overlapping entities in Model and Layout1 without switching active layout.
    let m_create = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"lt-m1","document_id":{doc},"layout":"Model","entities":[{"type":"Circle","center":[10,10],"radius":5},{"type":"Text","position":[10,10],"height":2,"value":"SHARED_TAG"}]}"#,
    );
    assert_eq!(m_create["ok"], true, "{m_create}");
    let p_create = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"lt-p1","document_id":{doc},"layout":"Layout1","entities":[{"type":"Circle","center":[10,10],"radius":3},{"type":"Text","position":[10,10],"height":2,"value":"SHARED_TAG"}]}"#,
    );
    assert_eq!(p_create["ok"], true, "{p_create}");
    assert_eq!(
        app.tabs[app.active_tab].scene.session.current_layout,
        "Model",
        "layout-targeted entities_create must not switch the active tab"
    );

    let p_circle = p_create["result"]["handles"][0].as_str().unwrap().to_string();

    // Query with overlapping bounds + layout returns only Layout1 entities.
    let q = app.automation_op(
        r#"{"op":"query","layout":"Layout1","type":"Circle","bounds":[0,0,20,20],"detail":"geometry"}"#,
    );
    assert_eq!(q["ok"], true, "{q}");
    assert_eq!(q["count"], 1, "{q}");
    assert_eq!(q["entities"][0]["handle"], p_circle);

    // text_search with layout returns only Layout1 text.
    let ts = app.automation_op(r#"{"op":"text_search","find":"SHARED_TAG","layout":"Layout1"}"#);
    assert_eq!(ts["ok"], true, "{ts}");
    assert_eq!(ts["count"], 1, "{ts}");
    assert_eq!(
        ts["matches"][0]["handle"],
        p_create["result"]["handles"][1]
    );

    // entities_set, entities_transform, and set_properties reject wrong_layout.
    let bad_set = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_set","request_id":"lt-bs","document_id":{{doc}},"layout":"Model","handles":["{p_circle}"],"color":1}}"#
        ),
    );
    assert_eq!(bad_set["ok"], false, "{bad_set}");
    assert_eq!(bad_set["code"], "wrong_layout", "{bad_set}");

    let bad_xform = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"lt-bx","document_id":{{doc}},"layout":"Model","handles":["{p_circle}"],"action":"move","vector":[5,0]}}"#
        ),
    );
    assert_eq!(bad_xform["ok"], false, "{bad_xform}");
    assert_eq!(bad_xform["code"], "wrong_layout", "{bad_xform}");

    let bad_props = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"set_properties","request_id":"lt-bp","document_id":{{doc}},"collection":"entities","layout":"Model","handle":"{p_circle}","updates":[{{"path":"/radius","value":4.0}}]}}"#
        ),
    );
    assert_eq!(bad_props["ok"], false, "{bad_props}");
    assert_eq!(bad_props["code"], "wrong_layout", "{bad_props}");

    // entities_transform copy in Layout1 while Model is active places the copy in Layout1.
    let copy = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_transform","request_id":"lt-cp","document_id":{{doc}},"layout":"Layout1","handles":["{p_circle}"],"action":"copy","vector":[10,0]}}"#
        ),
    );
    assert_eq!(copy["ok"], true, "{copy}");
    assert_eq!(
        app.tabs[app.active_tab].scene.session.current_layout,
        "Model"
    );
    let q_after = app.automation_op(r#"{"op":"query","layout":"Layout1","type":"Circle"}"#);
    assert_eq!(q_after["count"], 2, "{q_after}");
}

#[test]
fn entities_create_loads_entities_from_json_file() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let dir = std::env::temp_dir().join(format!("ocs-entities-file-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let arr_path = dir.join("entities_arr.json");
    let obj_path = dir.join("entities_obj.json");
    std::fs::write(
        &arr_path,
        r#"[{"type":"Circle","center":[1,2],"radius":3},{"type":"Line","start":[0,0],"end":[5,0]}]"#,
    )
    .unwrap();
    std::fs::write(
        &obj_path,
        r#"{"entities":[{"type":"Point","location":[9,9]}]}"#,
    )
    .unwrap();

    let esc_arr = arr_path.display().to_string().replace('\\', "\\\\");
    let r1 = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_create","request_id":"ef-1","document_id":{{doc}},"entities_file":"{esc_arr}"}}"#
        ),
    );
    assert_eq!(r1["ok"], true, "{r1}");
    assert_eq!(r1["result"]["created"], 2, "{r1}");

    let esc_obj = obj_path.display().to_string().replace('\\', "\\\\");
    let r2 = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_create","request_id":"ef-2","document_id":{{doc}},"layout":"Layout1","entities_file":"{esc_obj}"}}"#
        ),
    );
    assert_eq!(r2["ok"], true, "{r2}");
    assert_eq!(r2["result"]["created"], 1, "{r2}");

    // Supplying both entities and entities_file is refused.
    let both = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"entities_create","request_id":"ef-3","document_id":{{doc}},"entities":[{{"type":"Point","location":[0,0]}}],"entities_file":"{esc_obj}"}}"#
        ),
    );
    assert_eq!(both["ok"], false, "{both}");
    assert_eq!(both["code"], "invalid_request", "{both}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn set_properties_accepts_mtext_position_alias_and_viewport_layer_names() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"sp-mt1","document_id":{doc},"entities":[{"type":"MText","value":"Hi","position":[1,2],"layer":"Clutter"}]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");
    let mt_handle = created["result"]["handles"][0].as_str().unwrap().to_string();

    // Reposition MText via /position/x alias.
    let moved = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"set_properties","request_id":"sp-mt2","document_id":{{doc}},"collection":"entities","handle":"{mt_handle}","updates":[{{"path":"/position/x","value":42.5}}]}}"#
        ),
    );
    assert_eq!(moved["ok"], true, "{moved}");
    let q = app.automation_op(&format!(
        r#"{{"op":"query","handles":["{mt_handle}"],"detail":"geometry"}}"#
    ));
    assert_eq!(q["entities"][0]["position"][0], 42.5, "{q}");

    // Add a Viewport on Layout1 and freeze "Clutter" by layer name.
    let clutter_handle = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .layers
        .get("Clutter")
        .unwrap()
        .handle;
    let vp_handle = {
        let mut vp = document::entities::Viewport::new();
        vp.id = 2;
        let h = app.tabs[app.active_tab]
            .scene
            .with_transient_layout("Layout1", |scene| {
                scene.add_entity(document::EntityType::Viewport(Box::new(vp)))
            });
        format!("{:X}", h.value())
    };
    let freeze = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"set_properties","request_id":"sp-vp1","document_id":{{doc}},"collection":"entities","handle":"{vp_handle}","updates":[{{"path":"/frozen_layers","value":["Clutter"]}}]}}"#
        ),
    );
    assert_eq!(freeze["ok"], true, "{freeze}");
    let vp_ent = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(document::Handle::new(
            u64::from_str_radix(&vp_handle, 16).unwrap(),
        ))
        .unwrap();
    match vp_ent {
        document::EntityType::Viewport(vp) => {
            assert_eq!(vp.frozen_layers, vec![clutter_handle]);
        }
        other => panic!("expected Viewport, got {other:?}"),
    }
}

#[test]
fn plot_ordered_layouts_writes_merged_multipage_pdf() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let add_l2 = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_create","request_id":"pl-l2","document_id":{doc},"name":"Layout2"}"#,
    );
    assert_eq!(add_l2["ok"], true, "{add_l2}");

    let dir = std::env::temp_dir().join(format!("ocs-plot-layouts-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let out_pdf = dir.join("ordered.pdf");
    let esc = out_pdf.display().to_string().replace('\\', "\\\\");

    let plotted = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"plot","request_id":"pl-1","document_id":{{doc}},"path":"{esc}","layouts":["Layout2","Layout1"]}}"#
        ),
    );
    assert_eq!(plotted["ok"], true, "{plotted}");
    assert_eq!(plotted["result"]["pages"], 2, "{plotted}");
    assert_eq!(
        plotted["result"]["layouts"],
        json!(["Layout2", "Layout1"]),
        "{plotted}"
    );
    let bytes = std::fs::read(&out_pdf).expect("merged PDF written");
    assert!(bytes.starts_with(b"%PDF-"));

    // Supplying both layout and layouts is refused.
    let both = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"plot","request_id":"pl-2","document_id":{{doc}},"path":"{esc}","layout":"Model","layouts":["Layout1"]}}"#
        ),
    );
    assert_eq!(both["ok"], false, "{both}");
    assert_eq!(both["code"], "invalid_request", "{both}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewport_create_on_an_existing_layer_keeps_the_model_block_cache() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let before = app.tabs[i].scene.active_block_cache_arc();
    let res = mutate(
        &mut app,
        r#"{"protocol":1,"op":"viewport_create","request_id":"vp-cache","document_id":{doc},"layout":"Layout1","rect":[10,20,210,120],"scale":"1:100","layer":"0"}"#,
    );
    assert_eq!(res["ok"], true, "{res}");
    assert!(app.tabs[i].dirty);
    assert_eq!(app.tabs[i].scene.session.current_layout, "Model");
    let after = app.tabs[i].scene.active_block_cache_arc();
    assert!(std::sync::Arc::ptr_eq(&before, &after));
}

#[test]
fn viewport_create_builds_locked_scaled_viewport_with_frozen_layers() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let _ = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"vp-seed","document_id":{doc},"entities":[{"type":"Point","location":[0,0],"layer":"Clutter"}]}"#,
    );

    let res = mutate(
        &mut app,
        r#"{"protocol":1,"op":"viewport_create","request_id":"vp-1","document_id":{doc},"layout":"Layout1","rect":[10,20,210,120],"model_center":[500,300],"scale":"1:100","locked":true,"layer":"VP_FRAME","freeze_layers":["Clutter"]}"#,
    );
    assert_eq!(res["ok"], true, "{res}");
    assert_eq!(
        app.tabs[app.active_tab].scene.session.current_layout,
        "Model",
        "viewport_create must not switch the active tab"
    );
    assert_eq!(res["result"]["layout"], "Layout1");
    assert_eq!(res["result"]["width"], 200.0);
    assert_eq!(res["result"]["height"], 100.0);
    assert_eq!(res["result"]["locked"], true);
    let h = document::Handle::new(
        u64::from_str_radix(res["result"]["handle"].as_str().unwrap(), 16).unwrap(),
    );
    let ent = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(h)
        .unwrap();
    match ent {
        document::EntityType::Viewport(vp) => {
            assert!((vp.custom_scale - 0.01).abs() < 1e-9);
            assert!((vp.view_height - 10_000.0).abs() < 1e-6);
            assert!(vp.status.locked);
            assert_eq!(vp.frozen_layers.len(), 1);
            assert_eq!(vp.common.layer, "VP_FRAME");
        }
        other => panic!("expected Viewport, got {other:?}"),
    }

    // Refuses Model space.
    let bad = mutate(
        &mut app,
        r#"{"protocol":1,"op":"viewport_create","request_id":"vp-2","document_id":{doc},"layout":"Model","rect":[0,0,10,10]}"#,
    );
    assert_eq!(bad["ok"], false, "{bad}");
    assert_eq!(bad["code"], "model_space_unsupported", "{bad}");
}

#[test]
fn block_import_copies_named_block_definition_from_external_file() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"bi-c1","document_id":{doc},"entities":[{"type":"Circle","center":[0,0],"radius":5,"layer":"LOGO_L"}]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");
    let ch = created["result"]["handles"][0].as_str().unwrap().to_string();
    let def = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"block_define","request_id":"bi-d1","document_id":{{doc}},"name":"ALM_LOGO","base":[0,0],"handles":["{ch}"]}}"#
        ),
    );
    assert_eq!(def["ok"], true, "{def}");

    let dir = std::env::temp_dir().join(format!("ocs-block-import-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let lib_path = dir.join("lib.dxf");
    let esc = lib_path.display().to_string().replace('\\', "\\\\");
    let saved = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"save","request_id":"bi-s1","document_id":{{doc}},"path":"{esc}","overwrite":true}}"#
        ),
    );
    assert_eq!(saved["ok"], true, "{saved}");

    // Open a fresh empty drawing and import ALM_LOGO as IMPORTED_LOGO.
    let mut dst = OpenCADStudio::new_for_test();
    dst.automation_op(r#"{"op":"new"}"#);
    let imported = mutate(
        &mut dst,
        &format!(
            r#"{{"protocol":1,"op":"block_import","request_id":"bi-i1","document_id":{{doc}},"source_path":"{esc}","source_block":"ALM_LOGO","target_block":"IMPORTED_LOGO"}}"#
        ),
    );
    assert_eq!(imported["ok"], true, "{imported}");
    assert_eq!(imported["result"]["target_block"], "IMPORTED_LOGO");
    assert!(
        dst.tabs[dst.active_tab]
            .scene
            .session
            .document
            .block_records
            .contains("IMPORTED_LOGO"),
        "IMPORTED_LOGO block definition should exist"
    );
    assert_eq!(
        count_type(&mut dst, "Insert"),
        0,
        "block_import must not leave a stray Insert behind"
    );

    // Importing again without overwrite is refused with block_exists.
    let dup = mutate(
        &mut dst,
        &format!(
            r#"{{"protocol":1,"op":"block_import","request_id":"bi-i2","document_id":{{doc}},"source_path":"{esc}","source_block":"ALM_LOGO","target_block":"IMPORTED_LOGO"}}"#
        ),
    );
    assert_eq!(dup["ok"], false, "{dup}");
    assert_eq!(dup["code"], "block_exists", "{dup}");

    let _ = std::fs::remove_dir_all(&dir);
}


#[test]
fn takeoff_and_check_clearances_return_grouped_metrics_and_overlaps() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"tk-1","document_id":{doc},"entities":[
            {"type":"Line","start":[0,0],"end":[10,0],"layer":"WALLS"},
            {"type":"Line","start":[10,0],"end":[10,5],"layer":"WALLS"},
            {"type":"Hatch","boundary":[[0,0],[10,0],[10,4],[0,4]],"solid":true,"layer":"ART_4_1"},
            {"type":"MText","value":"CLASH","position":[5,2],"height":2,"layer":"ANNO"},
            {"type":"MText","value":"CLEAR","position":[50,50],"height":2,"layer":"ANNO"}
        ]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");

    let to = app.control_request(json!({"op":"takeoff"})).0;
    assert_eq!(to["ok"], true, "{to}");
    assert_eq!(to["totals"]["count"], 5, "{to}");
    assert!((to["totals"]["total_length"].as_f64().unwrap() - 15.0).abs() < 1e-6, "{to}");
    assert!((to["totals"]["total_area"].as_f64().unwrap() - 40.0).abs() < 1e-6, "{to}");

    let cc = app
        .control_request(json!({
            "op":"check_clearances",
            "target_layers":["ANNO"],
            "obstacle_layers":["ART_4_1"],
            "margin":0.5
        }))
        .0;
    assert_eq!(cc["ok"], true, "{cc}");
    assert_eq!(cc["checked"], 2, "{cc}");
    assert_eq!(cc["overlap_count"], 1, "{cc}");
    assert_eq!(cc["overlaps"][0]["target"]["handle"], created["result"]["handles"][3]);
}
