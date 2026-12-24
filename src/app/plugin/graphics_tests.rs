use super::*;
use crate::app::plugin_host::HostSession;
use crate::app::OpenCADStudio;
use ocs_plugin_api::ops::{OpApply, OpItem, OP_GRAPHICS_CLEAR, OP_GRAPHICS_SET};

const PLUGIN: &str = "marks.test";

fn invoke(app: &mut OpenCADStudio, op_id: &str, items: &[Value]) -> Vec<Result<Value, String>> {
    let request = OpRequest {
        request_id: 1,
        op_id: op_id.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items: items
            .iter()
            .enumerate()
            .map(|(at, args)| OpItem { item_id: at as u32, args_json: args.to_string() })
            .collect(),
    };
    let tab = app.active_tab;
    let mut host = HostSession::new(app, tab);
    let mut context = OpContext { plugin_id: PLUGIN, session: &mut host };
    let response = crate::plugin::ops::invoke(&mut context, &request).expect("served");
    assert_eq!(response.undo_step, None);
    response
        .results
        .into_iter()
        .map(|result| match result.outcome {
            OpItemOutcome::Applied { summary_json } => {
                Ok(serde_json::from_str(&summary_json).unwrap())
            }
            OpItemOutcome::Rejected { code, .. } => Err(code),
        })
        .collect()
}

/// A drawing with a horizontal polyline, and its handle.
fn drawing() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("PLINE 0,0 1000,0 ");
    let owner = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .find(|e| matches!(e, EntityType::LwPolyline(_)))
        .expect("the polyline")
        .common()
        .handle;
    (app, owner)
}

fn mark(owner: Handle) -> Value {
    serde_json::json!({
        "owner": format!("{:X}", owner.value()),
        "mode": "append",
        "parts": [
            {"kind":"line","a":[1000,0,0],"b":[850,150,0]},
            {"kind":"line","a":[1000,0,0],"b":[1000,350,0]},
            {"kind":"line","a":[1000,350,0],"b":[1800,350,0]},
            {"kind":"text","at":[1400,500,0],"anchor":"middle_center",
             "value":"+2,500","height":175,"style":"Standard"}
        ]
    })
}

fn wires(app: &OpenCADStudio) -> Vec<crate::scene::WireModel> {
    app.tabs[app.active_tab].scene.entity_wires().iter().cloned().collect()
}

/// The mark draws and is picked as the polyline, reaches ZOOM Extents, and the
/// drawing stays as it was: no entity, undo step, revision or modified mark.
#[test]
fn a_mark_is_part_of_its_object_and_leaves_the_drawing_clean() {
    let (mut app, owner) = drawing();
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    let state = |app: &OpenCADStudio| {
        let tab = &app.tabs[i];
        (
            tab.dirty,
            tab.edit_revision,
            tab.history.undo_stack.len(),
            tab.scene.session.document.entities().count(),
        )
    };
    let (before, bare) = (state(&app), wires(&app).len());
    assert_eq!(invoke(&mut app, OP_GRAPHICS_SET, &[mark(owner)])[0].as_ref().unwrap()["changed"], true);
    assert_eq!(state(&app), before);

    let drawn = wires(&app);
    assert!(drawn.len() > bare, "{} and {bare}", drawn.len());
    let name = owner.value().to_string();
    assert!(drawn.iter().all(|wire| wire.name == name), "every wire is the polyline's");
    assert!(drawn.iter().any(|wire| !wire.text_verts.is_empty()), "the label");
    let (_, max) = app.tabs[i].scene.model_space_extents_exact().expect("extents");
    assert!((max.x - 1800.0).abs() < 1.0 && max.y > 500.0, "{max:?}");

    // A box round the label alone.
    let index = app.tabs[i].scene.entity_index();
    let found = index.tree.query_rect([1300.0, 400.0, 1500.0, 600.0]);
    assert!(found.contains(&owner), "the index finds the object by its label");
    drop(index);

    // The same again changes nothing; clearing takes all of it away.
    assert_eq!(invoke(&mut app, OP_GRAPHICS_SET, &[mark(owner)])[0].as_ref().unwrap()["changed"], false);
    assert_eq!(wires(&app).len(), drawn.len());
    let cleared = invoke(&mut app, OP_GRAPHICS_CLEAR, &[serde_json::json!({"all": true})]);
    assert_eq!(cleared[0].as_ref().unwrap()["cleared"], 1);
    assert_eq!(wires(&app).len(), bare);
    assert_eq!(state(&app), before);
}

/// Publishing after the plugins heard of the drawing's state is no change of
/// the drawing: they are not told of one, or they would publish for ever.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn publishing_is_not_announced_as_a_change() {
    let (mut app, owner) = drawing();
    app.notify_plugins_document_changed();
    let told = app.plugin_ui.last_plugin_document;
    invoke(&mut app, OP_GRAPHICS_SET, &[mark(owner)]);
    let tab = &app.tabs[app.active_tab];
    let now = Some((tab.id, tab.scene.epochs.geometry_epoch));
    assert_ne!(told, now, "the view is drawn again");
    assert_eq!(app.plugin_ui.last_plugin_document, now);
}

/// Parts in paper units grow with the annotation scale about their anchor.
#[test]
fn paper_parts_follow_the_annotation_scale() {
    let (mut app, owner) = drawing();
    let i = app.active_tab;
    let args = serde_json::json!({
        "owner": format!("{:X}", owner.value()),
        "paper_anchor": [1000, 0, 0],
        "parts": [{"kind":"line","a":[0,0,0],"b":[0,5,0]}]
    });
    invoke(&mut app, OP_GRAPHICS_SET, &[args]);
    let common = app.tabs[i].scene.session.document.get_entity(owner).unwrap().common().clone();
    let store = &app.tabs[i].scene.session.visibility.attached_graphics;
    for scale in [1.0, 75.0] {
        let parts = store.entities(&common, scale);
        let [EntityType::Line(line)] = parts.as_slice() else { panic!("a line") };
        assert_eq!(line.start, Vector3::new(1000.0, 0.0, 0.0));
        assert_eq!(line.end, Vector3::new(1000.0, 5.0 * scale, 0.0));
    }
}

#[test]
fn what_cannot_be_shown_is_refused_with_a_reason() {
    let (mut app, owner) = drawing();
    let owner_text = format!("{:X}", owner.value());
    let bare = wires(&app).len();
    let part = |part: Value| serde_json::json!({"owner": owner_text, "parts": [part]});
    for (args, code) in [
        (serde_json::json!({"owner": "FFFFFF", "parts": []}), "UnknownHandle"),
        (serde_json::json!({"owner": owner_text}), "InvalidRequest"),
        (serde_json::json!({"owner": owner_text, "parts": [], "mode": "replace"}), "InvalidRequest"),
        (serde_json::json!({"owner": owner_text, "parts": [], "expected_rev": 999}), "StaleRevision"),
        (part(serde_json::json!({"kind": "ring"})), "InvalidPart"),
        (part(serde_json::json!({"kind": "line", "a": [0, 0]})), "InvalidPart"),
        (part(serde_json::json!({"kind": "circle", "center": [0, 0], "radius": 0})), "InvalidPart"),
        (part(serde_json::json!({"kind": "fill", "points": [[0, 0], [1, 1]]})), "InvalidPart"),
        (part(serde_json::json!({"kind": "text", "at": [0, 0], "value": "a", "height": 1, "anchor": "up"})), "InvalidPart"),
    ] {
        // The good item beside it is not applied either.
        let answers = invoke(&mut app, OP_GRAPHICS_SET, &[args.clone(), mark(owner)]);
        assert_eq!(answers[0], Err(code.to_owned()), "{args}");
        assert_eq!(answers[1], Err("NotApplied".to_owned()));
    }
    assert_eq!(wires(&app).len(), bare);
}

/// An erased object takes its marks off the screen, and undo brings both back.
#[test]
fn an_erased_object_shows_nothing_until_undo() {
    let (mut app, owner) = drawing();
    invoke(&mut app, OP_GRAPHICS_SET, &[mark(owner)]);
    let shown = wires(&app).len();
    let _ = app.run_command_line("ERASE ALL ");
    assert!(wires(&app).is_empty());
    let _ = app.run_command_line("U");
    assert_eq!(wires(&app).len(), shown);
}
