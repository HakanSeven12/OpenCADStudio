//! Selection, and what a block reference reports.

use super::*;

#[test]
fn select_clear_starts_empty_and_still_applies_the_filter() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,5 10,5"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);

    // `clear` means "start from an empty selection", not "select nothing":
    // the filter that follows must still reach the drawing.
    let r = app.automation_op(r#"{"op":"select","clear":true,"type":"Line"}"#);
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["selected"], 2, "{r}");

    let q = app.automation_op(r#"{"op":"query","type":"Circle"}"#);
    let circle = q["entities"][0]["handle"].as_str().unwrap().to_string();
    let r = app.automation_op(&format!(
        r#"{{"op":"select","clear":true,"handles":["{circle}"]}}"#
    ));
    assert_eq!(r["selected"], 1, "{r}");

    // With nothing to apply, `clear` alone still empties the selection.
    let r = app.automation_op(r#"{"op":"select","clear":true}"#);
    assert_eq!(r["selected"], 0, "{r}");
}

#[test]
fn select_window_uses_the_active_viewport_camera_and_model_geometry() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5000,2500 5"}"#);
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    scene.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    let mut vp = document::entities::Viewport::new();
    vp.id = 2;
    vp.center = document::types::Vector3::new(100., 80., 0.);
    vp.width = 120.;
    vp.height = 60.;
    vp.view_height = 60.;
    vp.view_target = document::types::Vector3::new(5000., 2500., 0.);
    vp.turn_on();
    let handle = scene.add_entity(document::EntityType::Viewport(Box::new(vp)));
    scene.session.active_viewport = Some(handle);
    assert!(scene.viewport_edit_frame((800., 600.)).is_some());

    for (window, crossing, expected) in [
        ([4990, 2490, 5010, 2510], false, 1),
        ([5003, 2503, 5012, 2512], false, 0),
        ([5003, 2503, 5012, 2512], true, 1),
    ] {
        let request = serde_json::json!({
            "op": "select", "clear": true, "window": window, "crossing": crossing,
        });
        let result = app.automation_op(&request.to_string());
        assert_eq!(result["selected"], expected, "{result}");
    }
}

/// A window selects what it wholly contains; `crossing` is the mirror box
/// that also takes what it only touches. Both came back empty for every
/// box, the containing one included.
#[test]
fn select_window_takes_what_it_contains_and_crossing_what_it_touches() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 5"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);

    let r = app.automation_op(r#"{"op":"select","clear":true,"window":[-10,-10,10,10]}"#);
    assert_eq!(r["selected"], 1, "window around the whole circle: {r}");

    let r = app.automation_op(r#"{"op":"select","clear":true,"window":[3,3,12,12]}"#);
    assert_eq!(r["selected"], 0, "window only grazing the circle: {r}");

    let r = app
        .automation_op(r#"{"op":"select","clear":true,"window":[3,3,12,12],"crossing":true}"#);
    assert_eq!(r["selected"], 1, "crossing box over the circle's edge: {r}");
}

/// The third ask of the same reading: a block reference had to be picked
/// with a viewport click because a scripted box found nothing in it.
#[test]
fn select_takes_a_block_reference_by_what_it_draws() {
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "SELECT_REF",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::new(10.0, 5.0, 0.0),
            Vector3::new(20.0, 10.0, 0.0),
        ))],
    );
    app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(Insert::new(
        "SELECT_REF".to_string(),
        Vector3::new(-40.0, 0.0, 0.0),
    ))));
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.tabs[i].scene.fit_all();

    let r = app.automation_op(r#"{"op":"select","clear":true,"window":[-31,4,-19,11]}"#);
    assert_eq!(
        r["selected"], 1,
        "a window over what the reference draws: {r}"
    );

    let r = app.automation_op(r#"{"op":"select","clear":true,"window":[-45,-6,-35,4]}"#);
    assert_eq!(
        r["selected"], 0,
        "a window around the insertion point alone, where nothing paints: {r}"
    );
}

/// The read path answers for a reference with the same box the shared
/// measurement gives: the definition's geometry carried through the
/// insertion transform, not the insertion point.
#[test]
fn the_entity_read_reports_a_reference_box_from_the_geometry_it_draws() {
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "READ_REF",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(20.0, 0.0, 0.0),
            )),
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(0.0, 10.0, 0.0),
            )),
        ],
    );
    let mut insert = Insert::new("READ_REF".to_string(), Vector3::new(100.0, 100.0, 0.0))
        .with_uniform_scale(2.0);
    insert.rotation = 30.0_f64.to_radians();
    app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));

    let r = app
        .automation_op(r#"{"op":"query","type":"INSERT","detail":"full","fields":["bounds"]}"#);
    let bounds = &r["entities"][0]["bounds"];
    let at = |path: &str, axis: usize| bounds[path][axis].as_f64().unwrap();
    assert!((at("min", 0) - 90.0).abs() < 1e-3, "box min x: {bounds}");
    assert!((at("min", 1) - 100.0).abs() < 1e-3, "box min y: {bounds}");
    assert!(
        (at("max", 0) - 134.641_016_2).abs() < 1e-3,
        "box max x: {bounds}"
    );
    assert!(
        (at("max", 1) - 137.320_508_1).abs() < 1e-3,
        "box max y: {bounds}"
    );
}

#[test]
fn block_reference_query_exposes_instance_attributes() {
    use document::entities::{AttributeEntity, EntityType, Insert};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut insert = Insert::new("A_CPT", Vector3::new(12.0, 34.0, 5.0));
    insert.common.layer = "Equipment".to_string();
    insert
        .attributes
        .push(AttributeEntity::simple("COMPANY", "BPH"));
    insert
        .attributes
        .push(AttributeEntity::simple("STATUS", "ACTIVE"));
    app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));

    let result = app
        .automation_op(r#"{"op":"query","type":"Insert","layer":"Equipment","detail":"full"}"#);
    assert_eq!(result["count"], 1);
    assert_eq!(result["entities"][0]["type"], "Block Reference");
    assert_eq!(result["entities"][0]["block"], "A_CPT");
    assert_eq!(
        result["entities"][0]["position"],
        serde_json::json!([12.0, 34.0, 5.0])
    );
    assert_eq!(result["entities"][0]["attributes"]["COMPANY"], "BPH");
    assert_eq!(result["entities"][0]["attributes"]["STATUS"], "ACTIVE");
    assert_eq!(
        result["entities"][0]["properties"]["attributes"][0]["value"],
        "BPH"
    );

    let selected = app.automation_op(r#"{"op":"select","type":"Insert"}"#);
    assert_eq!(selected["selected"], 1);
}

/// The measured target: a definition holding a line from `(0,0)` to
/// `(10,0)` and an attribute definition at `(2,1)` with height `0.2`,
/// inserted at `(20,5)` with scale `2` and rotation `30`, reports its
/// attribute child at `(22.4641, 8.73205)` with height `0.4` and rotation
/// `0.523599` — the child's own world values, not the definition's.
#[test]
fn a_reference_read_reports_its_attribute_children_in_world_coordinates() {
    use crate::command::CadCommand;
    use crate::modules::insert::insert_block::InsertBlockCommand;
    use crate::ui::window::insert_attr_dialog::InsertAttrMsg;
    use document::entities::{AttributeDefinition, EntityType, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.attribute_dialog = true;
    let mut attdef =
        AttributeDefinition::new("TAG1".to_string(), "Tag one".to_string(), String::new());
    attdef.insertion_point = Vector3::new(2.0, 1.0, 0.0);
    attdef.height = 0.2;
    app.tabs[i].scene.define_block_raw(
        "PARITY_CHILD",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )),
            EntityType::AttributeDefinition(Box::new(attdef)),
        ],
    );

    let mut cmd = InsertBlockCommand::classic_for_block(
        "PARITY_CHILD".to_string(),
        Vec::new(),
        String::new(),
    );
    let _ = cmd.on_point(glam::DVec3::new(20.0, 5.0, 0.0));
    let _ = cmd.on_text_input("2");
    let _ = cmd.on_text_input("2");
    let parked = cmd
        .on_text_input("30")
        .expect("the last prompt parks the placement on the attribute form");
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    let _ = app.apply_cmd_result(parked);
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::InsertAttributes),
        "the placement is parked on the attribute form"
    );
    let _ = app.update(Message::InsertAttrDialog(InsertAttrMsg::Ok));

    let result = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#);
    assert_eq!(
        result["count"], 1,
        "the placement wrote one reference: {result}"
    );
    let children = result["entities"][0]["attribute_children"]
        .as_array()
        .expect("the reference's attribute children");
    assert_eq!(children.len(), 1, "one child, as defined: {result}");
    let child = &children[0];
    assert_eq!(child["tag"], "TAG1");
    assert_eq!(child["normal"], serde_json::json!([0.0, 0.0, 1.0]));
    let position = child["position"].as_array().expect("the child position");
    let point: Vec<f64> = position.iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(
        (point[0] - 22.464102).abs() < 1e-4 && (point[1] - 8.732051).abs() < 1e-4,
        "the child is at {point:?}, expected (22.464102, 8.732051)"
    );
    assert!(
        (child["height"].as_f64().unwrap() - 0.4).abs() < 1e-9,
        "the insert's scale reaches the child's own height: {child}"
    );
    assert!(
        (child["rotation"].as_f64().unwrap() - std::f64::consts::FRAC_PI_6).abs() < 1e-5,
        "the child carries its own rotation, in radians: {child}"
    );
}
