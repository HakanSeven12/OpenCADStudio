//! Roll sheets and the scales a sheet keeps.

use super::*;

#[test]
fn page_setup_set_roll_width_auto_computes_sheet_length() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"roll-e1","document_id":{doc},"layout":"Layout1","entities":[{"type":"Line","start":[0,0],"end":[1350,600]}]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");

    let ps = mutate(
        &mut app,
        r#"{"protocol":1,"op":"page_setup_set","request_id":"roll-ps1","document_id":{doc},"layout":"Layout1","roll_width":900,"roll_margin":25}"#,
    );
    assert_eq!(ps["ok"], true, "{ps}");
    // 1350 + 2*25 = 1400 mm length on a 900 mm roll.
    assert_eq!(
        ps["result"]["paper"],
        "UserDefinedMetric_(900.00_x_1400.00_MM)",
        "{ps}"
    );
}

/// The roll is measured as the layout shows its sheet: an annotative object
/// on it without the sheet's scale counts when that layout shows every scale,
/// even while the current layout filters them.
#[test]
fn page_setup_set_roll_width_measures_the_sheet_as_its_layout_shows_it() {
    use crate::scene::annotative::{create_annotation_context, ensure_scale_object};
    use document::entities::{Text, Viewport};
    use document::objects::Scale;
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"roll-anno-e1","document_id":{doc},"layout":"Layout1","entities":[{"type":"Line","start":[0,0],"end":[1350,600]}]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");
    {
        let scene = &mut app.tabs[app.active_tab].scene;
        assert_eq!(scene.session.current_layout, "Model");
        let document = &mut scene.session.document;
        // The current layout filters annotative objects.
        assert!(document.set_drawing_variable("ANNOALLVISIBLE", "0"));
        let mut sheet = Viewport::new();
        sheet.id = 1;
        sheet.width = 420.0;
        sheet.height = 297.0;
        sheet.view_height = 297.0;
        let sheet = document
            .add_entity_to_layout(EntityType::Viewport(Box::new(sheet)), "Layout1")
            .unwrap();
        let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
        let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
        document.set_viewport_annotation_scale(sheet, at_1);
        let mut text = Text::new();
        text.value = "X".to_string();
        text.insertion_point = Vector3::new(3000.0, 0.0, 0.0);
        text.height = 10.0;
        let text = document
            .add_entity_to_layout(EntityType::Text(Box::new(text)), "Layout1")
            .unwrap();
        assert!(create_annotation_context(document, text, at_50));
        // Layout1 shows every scale, set as on that layout.
        scene.with_transient_layout("Layout1", |scene| scene.set_annotation_all_visible(true));
        assert!(
            !scene.annotation_all_visible(),
            "the current layout still filters them"
        );
        scene.bump_geometry();
    }

    let ps = mutate(
        &mut app,
        r#"{"protocol":1,"op":"page_setup_set","request_id":"roll-anno-ps1","document_id":{doc},"layout":"Layout1","roll_width":900,"roll_margin":25}"#,
    );
    assert_eq!(ps["ok"], true, "{ps}");
    let length = ps["result"]["paper"]
        .as_str()
        .and_then(|paper| paper.strip_prefix("UserDefinedMetric_(900.00_x_"))
        .and_then(|rest| rest.strip_suffix("_MM)"))
        .and_then(|length| length.parse::<f64>().ok())
        .unwrap_or_else(|| panic!("a roll paper: {ps}"));
    assert!(
        length > 3000.0,
        "the text Layout1 shows counts in its length: {ps}"
    );
}

/// Layout1 holds a 1350 x 600 line and a sheet that stores 1:1, and the text
/// `contexts` places: (scale name, x) pairs, the first its own position.
fn roll_drawing_with_note(contexts: &[(&str, f64)]) -> OpenCADStudio {
    use crate::scene::annotative::{create_annotation_context, ensure_scale_object};
    use document::entities::{Text, Viewport};
    use document::objects::Scale;
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"roll-note-e1","document_id":{doc},"layout":"Layout1","entities":[{"type":"Line","start":[0,0],"end":[1350,600]}]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");
    let scene = &mut app.tabs[app.active_tab].scene;
    let document = &mut scene.session.document;
    let mut sheet = Viewport::new();
    sheet.id = 1;
    sheet.width = 420.0;
    sheet.height = 297.0;
    sheet.view_height = 297.0;
    let sheet = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(sheet)), "Layout1")
        .unwrap();
    let at_1 = ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    document.set_viewport_annotation_scale(sheet, at_1);
    let mut text = Text::new();
    text.value = "X".to_string();
    text.height = 10.0;
    let text = document
        .add_entity_to_layout(EntityType::Text(Box::new(text)), "Layout1")
        .unwrap();
    // The first context created is the text's own representation.
    for (name, x) in contexts {
        if let Some(EntityType::Text(text)) = document.get_entity_mut(text) {
            text.insertion_point = Vector3::new(*x, 0.0, 0.0);
        }
        let scale = crate::scene::annotative::scale_handle_by_name(document, name).unwrap();
        assert!(create_annotation_context(document, text, scale));
    }
    if let Some(EntityType::Text(text)) = document.get_entity_mut(text) {
        text.insertion_point = Vector3::new(contexts[0].1, 0.0, 0.0);
    }
    scene.bump_geometry();
    app
}

fn roll_length(app: &mut OpenCADStudio) -> (f64, serde_json::Value) {
    let ps = mutate(
        app,
        r#"{"protocol":1,"op":"page_setup_set","request_id":"roll-note-ps1","document_id":{doc},"layout":"Layout1","roll_width":900,"roll_margin":25}"#,
    );
    assert_eq!(ps["ok"], true, "{ps}");
    let length = ps["result"]["paper"]
        .as_str()
        .and_then(|paper| paper.strip_prefix("UserDefinedMetric_(900.00_x_"))
        .and_then(|rest| rest.strip_suffix("_MM)"))
        .and_then(|length| length.parse::<f64>().ok())
        .unwrap_or_else(|| panic!("a roll paper: {ps}"));
    (length, ps)
}

/// The usual settings: Model shows every annotative object and Layout1 filters
/// them. A note on the sheet without the sheet's scale is hidden there, so it
/// does not lengthen the roll.
#[test]
fn page_setup_set_roll_width_leaves_out_a_note_the_sheet_hides() {
    let mut app = roll_drawing_with_note(&[("1:50", 3000.0)]);
    assert!(app.tabs[app.active_tab].scene.annotation_all_visible());
    let (length, ps) = roll_length(&mut app);
    assert!(
        length < 3000.0,
        "the note Layout1 hides does not lengthen its roll: {ps}"
    );
}

/// The roll fits the note as the sheet draws it, at the sheet's 1:1, not as
/// the current annotation scale (1:50) would place it.
#[test]
fn page_setup_set_roll_width_measures_a_note_at_the_sheet_scale() {
    let mut app = roll_drawing_with_note(&[("1:1", 0.0), ("1:50", 3000.0)]);
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .header
        .current_annotation_scale = "1:50".to_string();
    let (length, ps) = roll_length(&mut app);
    assert!(
        length < 3000.0,
        "the roll fits the note where the sheet draws it: {ps}"
    );
}

/// Deleting the scale a sheet stores in the scale manager and closing it
/// without OK gives the sheet that scale back; so does undoing the deletion
/// after OK.
#[test]
fn the_scale_manager_gives_a_sheet_its_scale_back() {
    use crate::scene::annotative::ensure_scale_object;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let (sheet, at_50) = {
        let document = &mut app.tabs[i].scene.session.document;
        let mut sheet = Viewport::new();
        sheet.id = 1;
        sheet.width = 420.0;
        sheet.height = 297.0;
        sheet.view_height = 297.0;
        let sheet = document
            .add_entity_to_layout(EntityType::Viewport(Box::new(sheet)), "Layout1")
            .unwrap();
        let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
        ensure_scale_object(document, &Scale::new("1:100", 1.0, 100.0));
        document.set_viewport_annotation_scale(sheet, at_50);
        (sheet, at_50)
    };
    let stored = |app: &OpenCADStudio| {
        app.tabs[i]
            .scene
            .session
            .document
            .viewport_annotation_scale(sheet)
    };

    app.scale_stage_begin();
    assert!(app.tabs[i].scene.remove_scale("1:50"));
    app.scale_stage_mark();
    app.scale_stage_discard();
    assert_eq!(
        stored(&app),
        Some(at_50),
        "closing the scale manager without OK gives the sheet its scale back"
    );

    app.scale_stage_begin();
    assert!(app.tabs[i].scene.remove_scale("1:50"));
    app.scale_stage_mark();
    app.scale_stage_commit();
    app.scale_stage_discard();
    assert_ne!(stored(&app), Some(at_50));
    app.undo_active_tab();
    assert_eq!(
        stored(&app),
        Some(at_50),
        "undoing the deletion gives the sheet its scale back"
    );
}

/// Deleting the only scale a sheet stores in the scale manager and pressing OK
/// leaves the sheet's record no reference to the deleted scale.
#[test]
fn the_scale_manager_leaves_a_sheet_no_reference_to_a_deleted_scale() {
    use crate::scene::annotative::ensure_scale_object;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let (sheet, at_50) = {
        let document = &mut app.tabs[i].scene.session.document;
        let mut sheet = Viewport::new();
        sheet.id = 1;
        sheet.width = 420.0;
        sheet.height = 297.0;
        sheet.view_height = 297.0;
        let sheet = document
            .add_entity_to_layout(EntityType::Viewport(Box::new(sheet)), "Layout1")
            .unwrap();
        let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
        document.set_viewport_annotation_scale(sheet, at_50);
        (sheet, at_50)
    };

    app.scale_stage_begin();
    assert!(app.tabs[i].scene.remove_scale("1:50"));
    app.scale_stage_mark();
    app.scale_stage_commit();
    app.scale_stage_discard();
    let record = app.tabs[i]
        .scene
        .session
        .document
        .xrecord(sheet, "ASDK_XREC_ANNOTATION_SCALE_INFO")
        .expect("the sheet keeps its record");
    assert!(
        record
            .object_references
            .iter()
            .all(|reference| reference.handle != at_50),
        "the sheet's record keeps no reference to the deleted scale"
    );
}


/// A viewport pasted (PASTECLIP) or copied (COPYTO) into another drawing
/// points its annotation scale at that drawing's scale of the same name, not
/// at the handle the scale has in the source; a drawing that owns no scales
/// keeps offering every standard one.
#[test]
fn a_viewport_pasted_into_another_drawing_keeps_its_scale_by_name() {
    use document::objects::{ObjectType, Scale};
    use document::{EntityType, Handle};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let source = app.active_tab;
    let document = &mut app.tabs[source].scene.session.document;
    let at_50 =
        crate::scene::annotative::ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 5000.0;
    let viewport = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Layout1")
        .unwrap();
    document.set_viewport_annotation_scale(viewport, at_50);

    // The name of the scale viewport `viewport` of drawing `i` keeps.
    let kept = |app: &OpenCADStudio, i: usize, viewport: Handle| {
        let document = &app.tabs[i].scene.session.document;
        document
            .viewport_annotation_scale(viewport)
            .and_then(|scale| match document.objects.get(&scale) {
                Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
                _ => None,
            })
    };
    // A new drawing on its paper layout, and how many scales it offers.
    let add_drawing = |app: &mut OpenCADStudio, n: usize| {
        app.tabs
            .push(crate::app::tab_document::DocumentTab::new_drawing(n));
        let i = app.tabs.len() - 1;
        app.tabs[i].scene.session.current_layout = "Layout1".to_string();
        (i, app.tabs[i].scene.scale_list().len())
    };

    app.copy_entities_to_clipboard(source, &[viewport], glam::DVec3::ZERO);
    let (target, offered) = add_drawing(&mut app, 99);
    app.active_tab = target;
    app.push_undo_snapshot(target, "PASTECLIP");
    let pasted = app.finalize_paste(target, None);
    assert_eq!(
        kept(&app, target, pasted[0]).as_deref(),
        Some("1:50"),
        "the pasted viewport keeps its 1:50"
    );
    assert_eq!(
        app.tabs[target].scene.scale_list().len(),
        offered,
        "the drawing pasted into still offers every standard scale"
    );

    let (target, offered) = add_drawing(&mut app, 100);
    let id = app.tabs[target].id;
    app.active_tab = source;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"vs1","document_id":{id},"handles":["{:X}"]}}"#,
        viewport.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let copied = app.tabs[target]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Viewport(viewport) => Some(viewport.common.handle),
            _ => None,
        })
        .expect("the viewport arrived");
    assert_eq!(
        kept(&app, target, copied).as_deref(),
        Some("1:50"),
        "the viewport copied over keeps its 1:50"
    );
    assert_eq!(
        app.tabs[target].scene.scale_list().len(),
        offered,
        "the drawing copied into still offers every standard scale"
    );
}

/// PASTEBLOCK of a viewport into a drawing that owns no scales: the block's
/// viewport keeps its scale by name, and the drawing still offers every
/// standard scale, not just that one.
#[test]
fn a_viewport_pasted_as_a_block_keeps_its_scale_and_the_standard_scales() {
    use document::objects::{ObjectType, Scale};
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let source = app.active_tab;
    let document = &mut app.tabs[source].scene.session.document;
    let at_50 =
        crate::scene::annotative::ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 5000.0;
    let viewport = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Layout1")
        .unwrap();
    document.set_viewport_annotation_scale(viewport, at_50);
    app.copy_entities_to_clipboard(source, &[viewport], glam::DVec3::ZERO);

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs.len() - 1;
    app.tabs[target].scene.session.current_layout = "Layout1".to_string();
    let offered = app.tabs[target].scene.scale_list().len();
    app.active_tab = target;
    let captures = app.copied.clipboard_deps.ext_objects.clone();
    let (roots, _) = app.recreate_clipboard_ext_roots(target, &captures);

    let document = &app.tabs[target].scene.session.document;
    let kept = roots.values().find_map(|root| {
        let Some(ObjectType::Dictionary(dictionary)) = document.objects.get(root) else {
            return None;
        };
        let record = dictionary.get("ASDK_XREC_ANNOTATION_SCALE_INFO")?;
        let Some(ObjectType::XRecord(record)) = document.objects.get(&record) else {
            return None;
        };
        match document.objects.get(&record.annotation_scale_handle()?) {
            Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
            _ => None,
        }
    });
    assert_eq!(kept.as_deref(), Some("1:50"), "the block's viewport keeps its 1:50");
    assert_eq!(
        app.tabs[target].scene.scale_list().len(),
        offered,
        "the drawing pasted into still offers every standard scale"
    );
}


/// LAYOUT Template into a drawing that owns no scales: the viewports the
/// layout brings keep their annotation scale, this drawing's scale of that
/// name, and the drawing keeps offering every standard scale.
#[test]
fn a_layout_from_a_template_keeps_the_scales_of_its_viewports() {
    use document::objects::{ObjectType, Scale};
    use document::EntityType;

    let mut template = document::Document::new();
    template.add_layout("Plan").unwrap();
    let at_50 = crate::scene::annotative::ensure_scale_object(
        &mut template,
        &Scale::new("1:50", 1.0, 50.0),
    );
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 5000.0;
    let viewport = template
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Plan")
        .unwrap();
    template.set_viewport_annotation_scale(viewport, at_50);
    let path = std::env::temp_dir()
        .join(format!("ocs_template_viewport_scales_{}.dxf", std::process::id()));
    let bytes = crate::io::save_to_bytes(&template, "dxf", document::DxfVersion::AC1032)
        .expect("save the template");
    std::fs::write(&path, bytes).unwrap();

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    assert!(
        !app.tabs[i].scene.session.has_own_scales(),
        "a new drawing owns no scales"
    );
    let offered = app.tabs[i].scene.scale_list().len();
    let task = app.insert_template_layouts(&path.to_string_lossy(), "Plan");
    app.drive_headless_task(task).unwrap();
    let _ = std::fs::remove_file(&path);

    let scene = &app.tabs[i].scene;
    let document = &scene.session.document;
    let (_, layout) = scene
        .session
        .find_layout(|name| name == "Plan")
        .expect("the layout from the template");
    let sheet = crate::scene::Scene::layout_sheet_viewport_handle(document, layout);
    let kept: Vec<Option<String>> = document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Viewport(viewport)
                if viewport.common.owner_handle == layout.block_record
                    && viewport.common.handle != sheet =>
            {
                Some(viewport.common.handle)
            }
            _ => None,
        })
        .map(|viewport| {
            document
                .viewport_annotation_scale(viewport)
                .and_then(|scale| match document.objects.get(&scale) {
                    Some(ObjectType::Scale(scale)) => Some(scale.name.clone()),
                    _ => None,
                })
        })
        .collect();
    assert_eq!(
        kept,
        vec![Some("1:50".to_string())],
        "the viewport from the template keeps its 1:50"
    );
    assert_eq!(
        scene.scale_list().len(),
        offered,
        "the drawing still offers every standard scale"
    );
}

#[test]
fn takeoff_exports_csv_and_json_to_output_path() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.control_request(json!({ "op": "new", "request_id": "to-exp-new" }));
    let doc_id = app.tabs[app.active_tab].id;
    let (create, _) = app.control_request(json!({
        "op": "entities_create",
        "document_id": doc_id,
        "request_id": "to-exp-create",
        "entities": [
            { "type": "Line", "start": [0.0, 0.0, 0.0], "end": [12.0, 0.0, 0.0], "layer": "WALLS" },
            { "type": "LwPolyline", "vertices": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]], "closed": true, "layer": "FLOOR_AREA" }
        ]
    }));
    assert_eq!(create["ok"], true, "create failed: {create}");

    let dir = std::env::temp_dir().join(format!("ocs-takeoff-exp-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let csv_path = dir.join("boq.csv");
    let json_path = dir.join("boq.json");

    let (csv_resp, _) = app.control_request(json!({
        "op": "takeoff",
        "output_path": csv_path.to_string_lossy()
    }));
    assert_eq!(csv_resp["ok"], true, "csv takeoff failed: {csv_resp}");
    assert_eq!(csv_resp["exported_format"], "csv");
    assert_eq!(csv_resp["group_count"], 2);
    assert!(csv_resp.get("groups").is_none());
    let csv_text = std::fs::read_to_string(&csv_path).expect("read csv");
    assert!(csv_text.starts_with("layer,type,block,count,total_length,total_area\n"));
    assert!(csv_text.contains("FLOOR_AREA,"));
    assert!(csv_text.contains("WALLS,Line,,1,12.000000,0.000000"));

    let (json_resp, _) = app.control_request(json!({
        "op": "takeoff",
        "output_path": json_path.to_string_lossy(),
        "format": "json"
    }));
    assert_eq!(json_resp["ok"], true, "json takeoff failed: {json_resp}");
    assert_eq!(json_resp["exported_format"], "json");
    let json_val: Value =
        serde_json::from_str(&std::fs::read_to_string(&json_path).expect("read json"))
            .expect("parse json");
    assert_eq!(json_val["totals"]["count"], 2);
    assert_eq!(json_val["groups"].as_array().unwrap().len(), 2);

    let _ = std::fs::remove_dir_all(&dir);
}
