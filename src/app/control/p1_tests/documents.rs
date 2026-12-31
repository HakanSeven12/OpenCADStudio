//! Documents, system variables, layouts and templates.

use super::*;

#[test]
fn query_where_filters_on_entity_properties() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 1"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 20,0 5"}"#);
    // radius > 2 keeps only the big circle (the filter runs over
    // RFC 6901 property paths, same operators as records).
    let q = app.automation_op(
        r#"{"op":"query","type":"Circle","detail":"geometry","where":[{"path":"/radius","op":"gt","value":2}]}"#,
    );
    assert_eq!(q["ok"], true, "{}", q["error"]);
    assert_eq!(q["count"], 1);
    assert_eq!(q["entities"][0]["radius"], 5.0);

    // An invalid pointer is refused up front, as is an unknown operator.
    let q = app.automation_op(
        r#"{"op":"query","type":"Circle","where":[{"path":"radius","op":"eq","value":1}]}"#,
    );
    assert_eq!(q["ok"], false);
    let q = app.automation_op(
        r#"{"op":"query","type":"Circle","where":[{"path":"/radius","op":"between","value":1}]}"#,
    );
    assert_eq!(q["ok"], false);
}

#[test]
fn close_op_guards_dirty_documents_and_discards() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 1,1"}"#);

    // Dirty without discard: refused.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"close","request_id":"cl0","document_id":{doc}}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "document_dirty");

    // Discard closes the tab (single tab → replaced by a fresh drawing).
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"close","request_id":"cl1","document_id":{doc},"discard":true}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["closed"], true);
    assert_eq!(
        app.tabs[app.active_tab].scene.session.document.entities().count(),
        0
    );

    // Unknown document id: document_closed.
    let missing = missing_document_id(&app);
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"close","request_id":"cl2","document_id":{missing}}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "document_closed");
}

#[test]
fn sysvar_round_trips_and_refuses_unknowns() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"sv1","document_id":{doc},"set":{{"ltscale":2.5,"mirrtext":0}}}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let header = &app.tabs[app.active_tab].scene.session.document.header;
    assert!((header.linetype_scale - 2.5).abs() < 1e-9);
    assert!(!header.mirror_text);

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"sv2","document_id":{doc},"get":["ltscale","mirrtext"]}}"#
    ));
    assert_eq!(r["result"]["values"]["ltscale"], 2.5);
    assert_eq!(r["result"]["values"]["mirrtext"], 0);

    // clayer only accepts an existing layer.
    mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"sv2b","document_id":{doc},"entities":[{"type":"Point","location":[0,0],"layer":"Walls"}]}"#,
    );
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"sv3","document_id":{doc},"set":{{"clayer":"Walls"}}}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(
        app.tabs[app.active_tab]
            .scene
            .session.document
            .header
            .current_layer_name,
        "Walls"
    );
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"sv4","document_id":{doc},"set":{{"clayer":"NOPE"}}}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "invalid_sysvar_value");

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"sv5","document_id":{doc},"set":{{"not_a_sysvar":1}}}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "unknown_sysvar");
}

#[test]
fn sysvar_reads_the_active_spaces_constraint_status() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"cs0","document_id":{doc},"get":["constraintstatus"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let status = &r["result"]["values"]["constraintstatus"];
    assert_eq!(status["scope"], "*Model_Space");
    assert_eq!(status["constraint_count"], 0);
    assert_eq!(status["enabled_count"], 0);
    // The solver has not run yet, so the derived figure is not known.
    assert_eq!(status["dof"], Value::Null);

    let i = app.active_tab;
    let line = app.tabs[i]
        .scene
        .session.document
        .entities()
        .next()
        .expect("one line")
        .common()
        .handle;
    {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set_mut(ParametricScope::ModelSpace);
        set.add(
            ConstraintKind::Vertical,
            vec![ParametricRef::whole(line)],
            None,
        );
        set.add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
        set.constraints.last_mut().expect("just added").enabled = false;
        set.dof = Some(7);
    }

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"cs1","document_id":{doc},"get":["CONSTRAINTSTATUS"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let status = &r["result"]["values"]["constraintstatus"];
    assert_eq!(status["constraint_count"], 2);
    // A suppressed constraint still counts as present, but not as live.
    assert_eq!(status["enabled_count"], 1);
    assert_eq!(status["dof"], 7);

    // Computed, so there is nothing to write.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"cs2","document_id":{doc},"set":{{"CONSTRAINTSTATUS":1}}}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "unknown_sysvar");
}

#[test]
fn sysvar_reads_a_block_definitions_constraint_status_while_editing_it() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let i = app.active_tab;
    let line = app.tabs[i]
        .scene
        .session.document
        .entities()
        .next()
        .expect("one line")
        .common()
        .handle;
    let defined = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"csb-def","document_id":{doc},"name":"STATUS_DEF","base":[0,0,0],"handles":["{:X}"]}}"#,
        line.value()
    ));
    assert_eq!(defined["ok"], true, "{defined}");
    let definition = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("STATUS_DEF")
        .expect("new definition")
        .handle;
    app.tabs[i].scene.block_edit.block_edit_block = Some(definition);
    {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set_mut(ParametricScope::Block(definition));
        set.add(
            ConstraintKind::Fixed,
            vec![ParametricRef::whole(line)],
            None,
        );
        set.dof = Some(2);
    }

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"csb0","document_id":{doc},"get":["constraintstatus"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let status = &r["result"]["values"]["constraintstatus"];
    assert_eq!(status["scope"], "STATUS_DEF");
    assert_eq!(status["constraint_count"], 1);
    assert_eq!(status["enabled_count"], 1);
    assert_eq!(status["dof"], 2);

    // Leaving the editor reads model space, whose own set is untouched.
    app.tabs[i].scene.block_edit.block_edit_block = None;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"csb1","document_id":{doc},"get":["constraintstatus"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let status = &r["result"]["values"]["constraintstatus"];
    assert_eq!(status["scope"], "*Model_Space");
    assert_eq!(status["constraint_count"], 0);
}

#[test]
fn sysvar_batches_validate_atomically_and_undo_as_one_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"sv-atomic-layer","document_id":{doc},"entities":[{"type":"Point","location":[0,0],"layer":"Walls"}]}"#,
    );
    let i = app.active_tab;
    // Isolate this operation's dirty/history assertions from the layer setup.
    app.tabs[i].dirty = false;
    let history_before = app.tabs[i].history.undo_stack.len();

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"sv-atomic-ok","document_id":{doc},"set":{{"ltscale":2.5,"clayer":"Walls"}}}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(
        app.tabs[i].scene.session.document.header.current_layer_name,
        "Walls"
    );
    assert_eq!(app.tabs[i].scene.session.document.header.linetype_scale, 2.5);
    assert_eq!(app.tabs[i].active_layer, "Walls");
    assert_eq!(app.tabs[i].layers.current_layer, "Walls");
    assert_eq!(app.ribbon.active_layer, "Walls");
    assert!(app.tabs[i].dirty);
    assert_eq!(app.tabs[i].history.undo_stack.len(), history_before + 1);

    // A bad later value must not leak the valid earlier value or an undo entry.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"sysvar","request_id":"sv-atomic-bad","document_id":{doc},"set":{{"ltscale":9.0,"clayer":"NOPE"}}}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "invalid_sysvar_value");
    assert_eq!(app.tabs[i].scene.session.document.header.linetype_scale, 2.5);
    assert_eq!(
        app.tabs[i].scene.session.document.header.current_layer_name,
        "Walls"
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), history_before + 1);

    // One undo restores both header variables and all current-layer mirrors.
    app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!(app.tabs[i].scene.session.document.header.linetype_scale, 1.0);
    assert_eq!(app.tabs[i].scene.session.document.header.current_layer_name, "0");
    assert_eq!(app.tabs[i].active_layer, "0");
    assert_eq!(app.tabs[i].layers.current_layer, "0");
    assert_eq!(app.ribbon.active_layer, "0");
}

/// A layout created without a viewport gets none from its page setup, nor
/// when it is opened (#6249); one that says nothing of it still does.
#[test]
fn a_layout_created_without_a_viewport_keeps_none() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    app.set_layout_create_viewport(false);
    for (name, asked) in [("A", r#","viewport":false"#), ("B", "")] {
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"layout_create","request_id":"c{name}","document_id":{doc},"name":"{name}"{asked}}}"#
        ));
        assert_eq!(r["ok"], true, "{r}");
    }
    app.set_layout_create_viewport(true);
    for (name, expected) in [("A", 0), ("B", 1)] {
        let r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"page_setup_set","request_id":"p{name}","document_id":{doc},"layout":"{name}","paper":"ISO_A3_(420.00_x_297.00_MM)","orientation":"Landscape"}}"#
        ));
        assert_eq!(r["ok"], true, "{r}");
        let _ = app.update(crate::ui::message::Message::Layout(crate::ui::messages::LayoutMsg::Switch(
            name.into(),
        )));
        assert_eq!(app.tabs[i].scene.viewport_count(), expected, "{name}");
    }
}

#[test]
fn layout_create_and_page_setup_configure_sheets() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"layout_create","request_id":"lc1","document_id":{doc},"name":"PLAN"}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert!(r["result"]["layouts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n == "PLAN"));

    // Duplicate refused.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"layout_create","request_id":"lc2","document_id":{doc},"name":"PLAN"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "layout_exists");
    let initial = app.automation_op(r#"{"op":"page_setup_get","layout":"PLAN"}"#);
    assert_eq!(initial["page_setup"]["scale"]["fit"], false);

    // Page setup on the new layout: A4 landscape, fit, centered.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps1","document_id":{doc},"layout":"PLAN","paper":"ISO_A4_(210.00_x_297.00_MM)","orientation":"landscape","fit":true,"center":true}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let ps = app.tabs[app.active_tab]
        .scene
        .session.plot_settings_for("PLAN")
        .expect("stored page setup");
    assert!(ps.paper_size.contains("ISO_A4"));
    assert!(ps.flags.plot_centered);
    assert!(ps.flags.use_standard_scale);

    let read = app.automation_op(r#"{"protocol":1,"op":"page_setup_get","layout":"pLaN"}"#);
    assert_eq!(read["ok"], true, "{}", read["error"]);
    assert_eq!(read["layout"], "PLAN");
    assert_eq!(read["page_setup"]["orientation"], "landscape");
    assert_eq!(read["page_setup"]["rotation"], 90);
    assert_eq!(read["page_setup"]["center"], true);
    assert!(read["page_setup"]["paper"]
        .as_str()
        .unwrap()
        .contains("ISO_A4"));

    // Every advertised field is applied, and an orientation-only write keeps
    // the rest of the stored setup intact.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps1b","document_id":{doc},"layout":"plan","orientation":"portrait","scale":"1:50","center":false,"offset_x":12.5,"offset_y":-4.0,"area":"window","window":[1,2,30,40]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let read = app.automation_op(r#"{"op":"page_setup_get","layout":"PLAN"}"#);
    assert_eq!(read["page_setup"]["orientation"], "portrait");
    assert_eq!(read["page_setup"]["scale"]["numerator"], 1.0);
    assert_eq!(read["page_setup"]["scale"]["denominator"], 50.0);
    assert_eq!(read["page_setup"]["scale"]["fit"], false);
    assert_eq!(read["page_setup"]["center"], false);
    assert_eq!(read["page_setup"]["offset_x"], 12.5);
    assert_eq!(read["page_setup"]["offset_y"], -4.0);
    assert_eq!(read["page_setup"]["area"], "window");
    assert_eq!(read["page_setup"]["window"], json!([1.0, 2.0, 30.0, 40.0]));
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps1c","document_id":{doc},"layout":"PLAN","orientation":"landscape"}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let read = app.automation_op(r#"{"op":"page_setup_get","layout":"PLAN"}"#);
    assert_eq!(read["page_setup"]["orientation"], "landscape");
    assert_eq!(read["page_setup"]["offset_x"], 12.5);
    assert_eq!(read["page_setup"]["area"], "window");

    // Orientation is effective orientation, not just the rotation code: a
    // natively landscape medium needs no quarter turn for landscape output.
    let i = app.active_tab;
    let mut native_landscape = app.tabs[i].scene.session.plot_settings_for("PLAN").unwrap();
    native_landscape.paper_width = 297.0;
    native_landscape.paper_height = 210.0;
    native_landscape.rotation = document::objects::PlotRotation::None;
    assert!(app.tabs[i]
        .scene
        .set_layout_plot_settings("PLAN", &native_landscape));
    let read = app.automation_op(r#"{"op":"page_setup_get","layout":"PLAN"}"#);
    assert_eq!(read["page_setup"]["orientation"], "landscape");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps-natural-portrait","document_id":{doc},"layout":"PLAN","orientation":"portrait"}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let read = app.automation_op(r#"{"op":"page_setup_get","layout":"PLAN"}"#);
    assert_eq!(read["page_setup"]["orientation"], "portrait");
    assert_eq!(read["page_setup"]["rotation"], 90);
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps-natural-landscape","document_id":{doc},"layout":"PLAN","orientation":"landscape"}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let read = app.automation_op(r#"{"op":"page_setup_get","layout":"PLAN"}"#);
    assert_eq!(read["page_setup"]["orientation"], "landscape");
    assert_eq!(read["page_setup"]["rotation"], 0);

    // Window validation is identical without MCP's pre-dispatch schema.
    let history_before = app.tabs[i].history.undo_stack.len();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps-window-required","document_id":{doc},"layout":"PLAN","area":"window"}}"#
    ));
    assert_eq!(r["code"], "window_required");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps-window-invalid","document_id":{doc},"layout":"PLAN","window":[0,0,0,10]}}"#
    ));
    assert_eq!(r["code"], "invalid_window");
    assert_eq!(app.tabs[i].history.undo_stack.len(), history_before);

    // Bad scale string refused; unknown layout refused.
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps2","document_id":{doc},"layout":"PLAN","scale":"nonsense"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "invalid_scale");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"page_setup_set","request_id":"ps3","document_id":{doc},"layout":"GHOST"}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "layout_missing");
}

#[test]
fn layout_lifecycle_is_case_insensitive_undoable_and_passive() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_create","request_id":"life-create","document_id":{doc},"name":"PLAN"}"#,
    );
    assert_eq!(created["ok"], true, "{}", created["error"]);
    assert_eq!(app.tabs[i].scene.session.current_layout, "Model");

    app.tabs[i].dirty = false;
    let before_doc = app.tabs[i].scene.session.document.clone();
    let before_undo = app.tabs[i].history.undo_stack.len();
    let before_revision = app.tabs[i].edit_revision;
    let listing = app.automation_op(r#"{"protocol":1,"op":"layouts"}"#);
    assert_eq!(listing["ok"], true);
    assert_eq!(listing["current"], "Model");
    assert!(listing["layouts"].as_array().unwrap().iter().any(|layout| {
        layout["name"] == "PLAN" && layout["current"] == false && layout["model"] == false
    }));
    assert!(listing["layouts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|layout| layout["name"] == "Model" && layout["model"] == true));
    assert_eq!(app.tabs[i].scene.session.document, before_doc);
    assert_eq!(app.tabs[i].history.undo_stack.len(), before_undo);
    assert_eq!(app.tabs[i].edit_revision, before_revision);
    let setup_before_activation = app.automation_op(r#"{"op":"page_setup_get","layout":"PLAN"}"#);
    let entities_before_activation = app.tabs[i].scene.session.document.entities().count();
    assert!(!app.tabs[i].dirty);

    let activated = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_activate","request_id":"life-activate","document_id":{doc},"name":"pLaN"}"#,
    );
    assert_eq!(activated["ok"], true, "{}", activated["error"]);
    assert_eq!(activated["result"]["current"], "PLAN");
    assert_eq!(app.tabs[i].scene.session.current_layout, "PLAN");
    assert_eq!(app.tabs[i].history.undo_stack.len(), before_undo);
    assert!(!app.tabs[i].dirty);
    assert_eq!(
        app.tabs[i].scene.session.document.entities().count(),
        entities_before_activation
    );
    assert_eq!(
        app.automation_op(r#"{"op":"page_setup_get","layout":"PLAN"}"#),
        setup_before_activation
    );

    let rename = r#"{"protocol":1,"op":"layout_rename","request_id":"life-rename","document_id":{doc},"name":"plan","new_name":"Floor Plan"}"#;
    let renamed = mutate(&mut app, rename);
    assert_eq!(renamed["ok"], true, "{}", renamed["error"]);
    assert_eq!(renamed["result"]["new_name"], "Floor Plan");
    assert_eq!(app.tabs[i].scene.session.current_layout, "Floor Plan");
    assert_eq!(app.tabs[i].history.undo_stack.len(), before_undo + 1);
    let dictionary = app.tabs[i].scene.session.document.header.acad_layout_dict_handle;
    let dictionary = match &app.tabs[i].scene.session.document.objects[&dictionary] {
        document::objects::ObjectType::Dictionary(dictionary) => dictionary,
        other => panic!("expected ACAD_LAYOUT dictionary, got {other:?}"),
    };
    assert!(dictionary
        .entries
        .iter()
        .any(|(key, _)| key == "Floor Plan"));
    assert!(!dictionary.entries.iter().any(|(key, _)| key == "PLAN"));

    // Replaying the same request id returns the cached result without another
    // history entry or document write.
    let replayed = mutate(&mut app, rename);
    assert_eq!(replayed, renamed);
    assert_eq!(app.tabs[i].history.undo_stack.len(), before_undo + 1);

    let undone = app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!(undone["ok"], true, "{}", undone["error"]);
    assert_eq!(app.tabs[i].scene.session.current_layout, "PLAN");
    assert!(app.tabs[i]
        .scene
        .layout_names()
        .contains(&"PLAN".to_string()));
    assert!(!app.tabs[i]
        .scene
        .layout_names()
        .contains(&"Floor Plan".to_string()));

    let case_renamed = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_rename","request_id":"life-case-rename","document_id":{doc},"name":"PLAN","new_name":"plan"}"#,
    );
    assert_eq!(case_renamed["ok"], true, "{}", case_renamed["error"]);
    assert_eq!(case_renamed["result"]["current"], "plan");
    assert!(app.automation_op(r#"{"op":"undo"}"#)["ok"] == true);
    assert_eq!(app.tabs[i].scene.session.current_layout, "PLAN");

    let renamed = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_rename","request_id":"life-rename-again","document_id":{doc},"name":"PLAN","new_name":"Floor Plan"}"#,
    );
    assert_eq!(renamed["ok"], true, "{}", renamed["error"]);
    let before_delete = app.tabs[i].history.undo_stack.len();
    let deleted = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_delete","request_id":"life-delete","document_id":{doc},"name":"fLOOR pLAN"}"#,
    );
    assert_eq!(deleted["ok"], true, "{}", deleted["error"]);
    assert_eq!(deleted["result"]["deleted"], "Floor Plan");
    assert_eq!(deleted["result"]["current"], "Model");
    assert_eq!(app.tabs[i].scene.session.current_layout, "Model");
    assert_eq!(app.tabs[i].history.undo_stack.len(), before_delete + 1);
    assert!(app.automation_op(r#"{"op":"undo"}"#)["ok"] == true);
    assert_eq!(app.tabs[i].scene.session.current_layout, "Floor Plan");

    for (op, request_id, extra) in [
        (
            "layout_rename",
            "life-model-rename",
            r#","new_name":"Other""#,
        ),
        ("layout_delete", "life-model-delete", ""),
    ] {
        let response = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"{op}","request_id":"{request_id}","document_id":{{doc}},"name":"model"{extra}}}"#
            ),
        );
        assert_eq!(response["ok"], false);
        assert_eq!(response["code"], "layout_protected");
    }
    let missing = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_activate","request_id":"life-missing","document_id":{doc},"name":"GHOST"}"#,
    );
    assert_eq!(missing["code"], "layout_missing");
    let invalid = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_rename","request_id":"life-invalid","document_id":{doc},"name":"Floor Plan","new_name":"BAD/NAME"}"#,
    );
    assert_eq!(invalid["code"], "invalid_layout_name");
    let duplicate = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_rename","request_id":"life-duplicate","document_id":{doc},"name":"Floor Plan","new_name":"model"}"#,
    );
    assert_eq!(duplicate["code"], "layout_exists");
    let empty = mutate(
        &mut app,
        r#"{"protocol":1,"op":"layout_create","request_id":"life-empty","document_id":{doc},"name":"  "}"#,
    );
    assert_eq!(empty["code"], "name_required");
}

#[test]
fn renamed_layout_and_page_setup_survive_a_save_open_round_trip() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    assert_eq!(
        mutate(
            &mut app,
            r#"{"protocol":1,"op":"layout_create","request_id":"persist-create","document_id":{doc},"name":"PLAN"}"#,
        )["ok"],
        true
    );
    assert_eq!(
        mutate(
            &mut app,
            r#"{"protocol":1,"op":"layout_rename","request_id":"persist-rename","document_id":{doc},"name":"PLAN","new_name":"Floor Plan"}"#,
        )["ok"],
        true
    );
    assert_eq!(
        mutate(
            &mut app,
            r#"{"protocol":1,"op":"page_setup_set","request_id":"persist-setup","document_id":{doc},"layout":"Floor Plan","orientation":"landscape","offset_x":7.5,"area":"layout"}"#,
        )["ok"],
        true
    );
    // Opening the sheet marks it as initialized, just as an interactive
    // page-setup workflow does before the drawing is saved.
    assert_eq!(
        mutate(
            &mut app,
            r#"{"protocol":1,"op":"layout_activate","request_id":"persist-activate","document_id":{doc},"name":"Floor Plan"}"#,
        )["ok"],
        true
    );
    let path =
        std::env::temp_dir().join(format!("ocs_layout_roundtrip_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let path_text = path.to_string_lossy().replace('\\', "\\\\");
    let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{path_text}"}}"#));
    assert_eq!(saved["ok"], true, "{}", saved["error"]);
    let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{path_text}"}}"#));
    assert_eq!(opened["ok"], true, "{}", opened["error"]);
    let listing = app.automation_op(r#"{"op":"layouts"}"#);
    assert!(listing["layouts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|layout| layout["name"] == "Floor Plan"));
    assert!(!listing["layouts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|layout| layout["name"] == "PLAN"));
    let setup = app.automation_op(r#"{"op":"page_setup_get","layout":"floor plan"}"#);
    assert_eq!(setup["ok"], true, "{}", setup["error"]);
    assert_eq!(setup["layout"], "Floor Plan");
    assert_eq!(setup["page_setup"]["orientation"], "landscape", "{setup}");
    assert_eq!(setup["page_setup"]["offset_x"], 7.5, "{setup}");
    assert_eq!(setup["page_setup"]["area"], "layout", "{setup}");

    drop(app);
    let sidecar = path.with_file_name(format!(
        ".{}.ocs.lock",
        path.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(path);
}

/// $FINGERPRINTGUID says which drawing a file is: every new drawing has its
/// own, one started from a template too, and saving and opening keep it.
#[test]
fn every_new_drawing_has_a_fingerprint_of_its_own_and_keeps_it() {
    let mut app = OpenCADStudio::new_for_test();
    let fingerprint = |app: &OpenCADStudio| {
        app.tabs[app.active_tab].scene.session.document.header.fingerprint_guid.clone()
    };
    app.automation_op(r#"{"op":"new"}"#);
    let first = fingerprint(&app);
    assert_eq!((first.len(), first.starts_with('{')), (38, true), "{first}");
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);

    let files: Vec<_> = ["dwt", "dwg", "dxf"]
        .iter()
        .map(|ext| {
            let name = format!("ocs_fingerprint_{}.{ext}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let p = path.to_string_lossy().replace('\\', "\\\\");
            let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
            assert_eq!(saved["ok"], true, "{}", saved["error"]);
            (path, p)
        })
        .collect();
    for (_, p) in &files[1..] {
        app.automation_op(r#"{"op":"new"}"#);
        assert_ne!(fingerprint(&app), first);
        let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{p}"}}"#));
        assert_eq!(opened["ok"], true, "{}", opened["error"]);
        assert_eq!(fingerprint(&app), first, "{p}");
    }
    let applied = app.apply_template(&files[0].0.to_string_lossy());
    assert!(applied.is_ok(), "{applied:?}");
    assert_ne!(fingerprint(&app), first);

    drop(app);
    for (path, _) in files {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn new_from_template_and_dwt_save_round_trip() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let dwt = std::env::temp_dir().join(format!("ocs_tpl_{}.dwt", std::process::id()));
    let _ = std::fs::remove_file(&dwt);
    let p = dwt.to_string_lossy().replace('\\', "\\\\");
    let saved = app.automation_op(&format!(r#"{{"op":"save","path":"{p}"}}"#));
    assert_eq!(saved["ok"], true, "{}", saved["error"]);
    assert!(dwt.exists(), ".dwt file written");

    // A fresh template-based drawing carries the template's entities and
    // no source path, in a tab of its own (#5329). The read may race the
    // file-system rename on Windows.
    let tabs_before = app.tabs.len();
    let mut r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"new","request_id":"nt1","template":"{p}"}}"#
    ));
    for attempt in 0..5 {
        if r["ok"] == true {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        r = app.automation_op(&format!(
            r#"{{"protocol":1,"op":"new","request_id":"nt-retry-{attempt}","template":"{p}"}}"#
        ));
    }
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["total"], 1);
    assert!(app.tabs[app.active_tab].current_path.is_none());
    assert_eq!(app.tabs.len(), tabs_before + 1, "the saved drawing keeps its tab");

    drop(app);
    let sidecar = dwt.with_file_name(format!(
        ".{}.ocs.lock",
        dwt.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_file(sidecar);
    let _ = std::fs::remove_file(&dwt);
}

#[test]
fn wblock_with_template_base_keeps_template_tables() {
    // The template drawing carries layer TPL; the exported entity set lands
    // in a copy of that template so TPL survives (Catalog §2.1).
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"wt0","document_id":{doc},"entities":[{"type":"Line","start":[0,0],"end":[5,5],"layer":"TPL"}]}"#,
    );
    let tpl = std::env::temp_dir().join(format!("ocs_wbtpl_{}.dwg", std::process::id()));
    let _ = std::fs::remove_file(&tpl);
    let tp = tpl.to_string_lossy().replace('\\', "\\\\");
    assert_eq!(
        app.automation_op(&format!(r#"{{"op":"save","path":"{tp}"}}"#))["ok"],
        true
    );

    // A new drawing holds the one entity to export.
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 1,1 2"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    let out = std::env::temp_dir().join(format!("ocs_wb_out_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let op = out.to_string_lossy().replace('\\', "\\\\");
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"wblock","request_id":"wt1","document_id":{doc},"path":"{op}","template":"{tp}","handles":["{handle}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);

    // The export contains the circle AND the template's TPL layer.
    let opened = app.automation_op(&format!(r#"{{"op":"open","path":"{op}"}}"#));
    assert_eq!(opened["ok"], true);
    let layers = app.automation_op(r#"{"op":"layers"}"#);
    assert!(layers["layers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["name"] == "TPL"));
    drop(app);
    for path in [tpl, out] {
        let sidecar = path.with_file_name(format!(
            ".{}.ocs.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(sidecar);
        let _ = std::fs::remove_file(&path);
    }
}
