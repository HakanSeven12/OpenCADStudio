use super::*;
use crate::app::plugin_host::HostSession;
use crate::app::OpenCADStudio;
use ocs_plugin_api::ops::{OpApply, OpItem, OP_GRAPHICS_CLEAR, OP_GRAPHICS_SET};

const PLUGIN: &str = "marks.test";

fn invoke(app: &mut OpenCADStudio, op_id: &str, items: &[Value]) -> Vec<Result<Value, String>> {
    invoke_as(app, PLUGIN, op_id, items)
}

fn invoke_as(
    app: &mut OpenCADStudio,
    plugin_id: &str,
    op_id: &str,
    items: &[Value],
) -> Vec<Result<Value, String>> {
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
    let mut context = OpContext { plugin_id, session: &mut host };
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
        (serde_json::json!({"owner": owner_text, "parts": [], "mode": "hide"}), "InvalidRequest"),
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

/// A replacement hides the object's own line on screen, for a pick and in the
/// extents, until the mode goes back, the parts are cleared or the plugin ends.
#[test]
fn a_replacement_stands_in_for_the_objects_own_lines() {
    let (mut app, owner) = drawing();
    let i = app.active_tab;
    let bare = wires(&app).len();
    let item = |mode: &str| {
        serde_json::json!({
            "owner": format!("{:X}", owner.value()),
            "mode": mode,
            "parts": [{"kind":"line","a":[0,500,0],"b":[100,500,0]}]
        })
    };
    // The own line lies at y 0, the part at y 500.
    let own_line = |app: &OpenCADStudio| {
        let index = app.tabs[i].scene.entity_index();
        let found = index.tree.query_rect([400.0, -10.0, 600.0, 10.0]).contains(&owner);
        let (min, _) = app.tabs[i].scene.model_space_extents_exact().expect("extents");
        assert_eq!(found, min.y < 1.0, "picked and measured alike");
        found
    };
    let undo = app.tabs[i].history.undo_stack.len();
    for (mode, changed, shown) in [("append", true, true), ("replace", true, false), ("replace", false, false), ("append", true, true)] {
        assert_eq!(invoke(&mut app, OP_GRAPHICS_SET, &[item(mode)])[0].as_ref().unwrap()["changed"], changed, "{mode}");
        assert_eq!(wires(&app).len(), 1 + if shown { bare } else { 0 }, "{mode}");
        assert_eq!(own_line(&app), shown, "{mode}");
    }

    // One plugin at a time replaces an object; appending stays free, and a
    // refused request changes nothing.
    invoke(&mut app, OP_GRAPHICS_SET, &[item("replace")]);
    let other = "other.test";
    assert_eq!(invoke_as(&mut app, other, OP_GRAPHICS_SET, &[item("replace")])[0], Err("OwnerReplaced".to_owned()));
    let mut stale = item("append");
    stale["expected_rev"] = 999.into();
    assert_eq!(invoke(&mut app, OP_GRAPHICS_SET, &[stale])[0], Err("StaleRevision".to_owned()));
    assert!(!own_line(&app));
    assert!(invoke_as(&mut app, other, OP_GRAPHICS_SET, &[item("append")])[0].is_ok());
    assert_eq!(wires(&app).len(), 2);
    invoke_as(&mut app, other, OP_GRAPHICS_CLEAR, &[serde_json::json!({"all": true})]);

    // Taken away: by a clear, by empty parts.
    invoke(&mut app, OP_GRAPHICS_CLEAR, &[serde_json::json!({"all": true})]);
    assert!(own_line(&app));
    invoke(&mut app, OP_GRAPHICS_SET, &[item("replace")]);
    let mut empty = item("replace");
    empty["parts"] = serde_json::json!([]);
    invoke(&mut app, OP_GRAPHICS_SET, &[empty]);
    assert!(own_line(&app));
    assert_eq!(wires(&app).len(), bare);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
}

/// A mask hides what is drawn before its object and nothing drawn after it,
/// is no object of the drawing, and goes with the object's layer, an erase and
/// a clear.
#[test]
fn a_mask_lies_right_under_its_object() {
    let (mut app, owner) = drawing();
    let i = app.active_tab;
    let _ = app.run_command_line("LINE 0,-50 1000,50 ");
    let newest = |app: &OpenCADStudio| {
        let entities = app.tabs[i].scene.session.document.entities();
        entities.map(|entity| entity.common().handle).max_by_key(|handle| handle.value()).unwrap()
    };
    let above = newest(&app);
    let masks = |app: &OpenCADStudio| app.tabs[i].scene.wipeout_models_arc();
    let item = |points: Value| {
        serde_json::json!({
            "owner": format!("{:X}", owner.value()),
            "parts": [
                {"kind": "wipeout", "points": points},
                {"kind": "line", "a": [0, 10], "b": [60, 10]}
            ]
        })
    };
    let strip = serde_json::json!([[0, 0], [60, 0], [55, 10], [5, 10]]);
    let undo = app.tabs[i].history.undo_stack.len();
    assert!(masks(&app).is_empty());
    invoke(&mut app, OP_GRAPHICS_SET, &[item(strip.clone())]);

    let shown = masks(&app);
    let [mask] = shown.as_slice() else { panic!("one mask, not {}", shown.len()) };
    assert_eq!(mask.entity, Some(owner));
    let own = owner.value().to_string();
    let lines = wires(&app).iter().filter(|wire| wire.name == own).count();
    assert_eq!(lines, 2, "the object's line and the part's: the mask has no frame");
    let depths = app.tabs[i].scene.draw_depth_map();
    let depth = |handle: Handle| depths.get(&handle.value()).unwrap()[0];
    assert!(mask.draw_depth < depth(owner) && depth(owner) < depth(above));
    // The first object of the drawing: nothing lies between the two.
    assert!(depth(owner) - mask.draw_depth < (depth(above) - depth(owner)) / 2.0);
    let corner = |at: usize| {
        let [x, y] = mask.boundary[at];
        [mask.world_origin[0] + f64::from(x), mask.world_origin[1] + f64::from(y)]
    };
    assert!((corner(1)[0] - 60.0).abs() < 1e-3 && corner(1)[1].abs() < 1e-3, "{:?}", corner(1));
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo);

    // It goes with the object, and an undo brings both back.
    let _ = app.run_command_line("ERASE ALL ");
    assert!(masks(&app).is_empty());
    let _ = app.run_command_line("U");
    assert_eq!(masks(&app).len(), 1);
    app.tabs[i].scene.session.document.layers.get_mut("0").unwrap().freeze();
    app.tabs[i].scene.bump_geometry();
    assert!(masks(&app).is_empty(), "the layer is frozen");
    app.tabs[i].scene.session.document.layers.get_mut("0").unwrap().thaw();
    app.tabs[i].scene.bump_geometry();

    // Other points replace it; without one, and after a clear, nothing hides.
    invoke(&mut app, OP_GRAPHICS_SET, &[item(serde_json::json!([[0, 0], [90, 0], [0, 90]]))]);
    assert_eq!(masks(&app)[0].boundary.len(), 4, "three corners, closed");
    invoke(&mut app, OP_GRAPHICS_SET, &[mark(owner)]);
    assert!(masks(&app).is_empty());
    invoke(&mut app, OP_GRAPHICS_SET, &[item(strip)]);
    assert_eq!(masks(&app).len(), 1);
    invoke(&mut app, OP_GRAPHICS_CLEAR, &[serde_json::json!({"all": true})]);
    assert!(masks(&app).is_empty());

    // Neither a line, nor a bow tie, nor one with a colour is a mask.
    for part in [
        serde_json::json!({"kind": "wipeout", "points": [[0, 0], [5, 0]]}),
        serde_json::json!({"kind": "wipeout", "points": [[0, 0], [9, 9], [9, 0], [0, 9]]}),
        serde_json::json!({"kind": "wipeout", "points": [[0, 0], [9, 0], [9, 9]], "color": 1}),
        serde_json::json!({"kind": "wipeout", "points": [[0, 0, 0], [9, 0, 0], [9, 9, 1]]}),
    ] {
        let args = serde_json::json!({"owner": format!("{:X}", owner.value()), "parts": [part]});
        assert_eq!(invoke(&mut app, OP_GRAPHICS_SET, &[args]), [Err("InvalidPart".to_owned())]);
    }
}

/// A mask in paper units grows with the annotation scale of the view.
#[test]
fn a_paper_mask_follows_the_annotation_scale() {
    let (mut app, owner) = drawing();
    let i = app.active_tab;
    let args = serde_json::json!({
        "owner": format!("{:X}", owner.value()),
        "paper_anchor": [1000, 0, 0],
        "parts": [{"kind": "wipeout", "points": [[0, 0], [4, 0], [4, 2], [0, 2]]}]
    });
    invoke(&mut app, OP_GRAPHICS_SET, &[args]);
    let width = |app: &OpenCADStudio| {
        let masks = app.tabs[i].scene.wipeout_models_arc();
        let xs: Vec<f32> = masks[0].boundary.iter().map(|point| point[0]).collect();
        xs.iter().copied().fold(f32::MIN, f32::max) - xs.iter().copied().fold(f32::MAX, f32::min)
    };
    let scale = |app: &OpenCADStudio| app.tabs[i].scene.display_settings.annotation_scale;
    let before = scale(&app);
    assert!((width(&app) - 4.0 * before).abs() < 1e-2, "{} at {before}", width(&app));
    let _ = app.run_command_line("CANNOSCALE 1:50");
    let after = scale(&app);
    assert_ne!(before, after);
    assert!((width(&app) - 4.0 * after).abs() < 1e-1, "{} at {after}", width(&app));
}

/// #6046: a part has a lineweight of its own, and one without has the
/// object's.
#[test]
fn a_part_has_a_lineweight_of_its_own() {
    let (mut app, owner) = drawing();
    let i = app.active_tab;
    if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(owner) {
        entity.common_mut().line_weight = document::types::LineWeight::Value(35);
    }
    let frame = |weights: [Value; 3]| {
        let parts: Vec<Value> = weights
            .into_iter()
            .enumerate()
            .map(|(k, weight)| {
                let y = 1000.0 * (k + 1) as f64;
                let mut part = serde_json::json!({
                    "kind": "polyline", "points": [[0, y], [500, y], [500, y + 100.0]],
                });
                if !weight.is_null() {
                    part["lineweight"] = weight;
                }
                part
            })
            .collect();
        serde_json::json!({"owner": format!("{:X}", owner.value()), "mode": "replace", "parts": parts})
    };
    let set = |app: &mut OpenCADStudio, item: Value| invoke(app, OP_GRAPHICS_SET, &[item]).remove(0);
    set(&mut app, frame([0.15.into(), 0.6.into(), Value::Null])).expect("shown");
    let common = app.tabs[i].scene.session.document.get_entity(owner).unwrap().common().clone();
    let shown = app.tabs[i].scene.session.visibility.attached_graphics.entities(&common, 1.0);
    let weights: Vec<_> = shown.iter().map(|part| part.common().line_weight).collect();
    use document::types::LineWeight::Value as Hundredths;
    assert_eq!(weights, [Hundredths(15), Hundredths(60), Hundredths(35)]);
    // Drawn as wide as lines of those weights are.
    let mut drawn: Vec<(i64, f32)> = wires(&app)
        .iter()
        .filter(|wire| !wire.points.is_empty())
        .map(|wire| ((wire.points[0][1] / 1000.0).round() as i64, wire.line_weight_px))
        .collect();
    drawn.sort_by_key(|(row, _)| *row);
    let [(1, thin), (2, thick), (3, own)] = drawn[..] else { panic!("{drawn:?}") };
    assert!(thin < own && own < thick, "{drawn:?}");
    // Not one a drawing file has, and not for a fill.
    assert_eq!(set(&mut app, frame([0.61.into(), Value::Null, Value::Null])), Err("InvalidPart".into()));
    let fill = serde_json::json!({"owner": format!("{:X}", owner.value()), "mode": "append",
        "parts": [{"kind": "fill", "points": [[0, 0], [1, 0], [1, 1]], "lineweight": 0.15}]});
    assert_eq!(set(&mut app, fill), Err("InvalidPart".into()));
}

/// #6054: a sheet shows one object in viewports of several annotation scales,
/// each at its own whatever the Model tab has, and a scale can have parts of
/// its own.
#[test]
fn every_viewport_shows_the_parts_at_its_own_annotation_scale() {
    let (mut app, owner) = drawing();
    let i = app.active_tab;
    let stroke = |x: f64| serde_json::json!({"kind":"line","a":[x,0,0],"b":[x,4,0]});
    let mut item = serde_json::json!({
        "owner": format!("{:X}", owner.value()),
        "paper_anchor": [500, 0, 0],
        "parts": [stroke(0.0)],
    });
    // The views already share a set the object is drawn in.
    assert!(app.tabs[i].scene.model_base_wires(None).is_none());
    invoke(&mut app, OP_GRAPHICS_SET, std::slice::from_ref(&item)).remove(0).expect("shown");
    let scales = [50.0, 100.0].map(|units| {
        let document = &mut app.tabs[i].scene.session.document;
        let mut scale = document::objects::Scale::new(&format!("Test 1:{units}"), 1.0, units);
        scale.handle = document.allocate_handle();
        let handle = scale.handle;
        document.objects.insert(handle, document::objects::ObjectType::Scale(scale));
        (units, handle)
    });
    // How high the strokes are in a viewport, and how many there are.
    let shown = |app: &OpenCADStudio, (_, handle): (f64, Handle)| {
        let scene = &app.tabs[i].scene;
        let spec = scene.view_spec(scene.model_space_block_handle(), None, Some(handle), None, None);
        let set = scene.resident_wires_for(&spec);
        let strokes: Vec<f32> = set
            .wires
            .iter()
            .filter(|wire| !wire.points.is_empty())
            .map(|wire| (0..wire.points.len()).map(|k| wire.points[k][1]).fold(0.0, f32::max))
            .filter(|top| *top > 0.0)
            .collect();
        (strokes.iter().copied().fold(0.0, f32::max), strokes.len())
    };
    for model in [1.0, 50.0, 100.0] {
        app.tabs[i].scene.display_settings.annotation_scale = model;
        assert_eq!(scales.map(|scale| shown(&app, scale)), [(200.0, 1), (400.0, 1)], "{model}");
    }
    // What every view shares leaves the object to each view.
    let base = |app: &OpenCADStudio| {
        let (_, _, reached) = app.tabs[i].scene.model_base_wires(None).expect("a shared set");
        reached.contains(&owner)
    };
    assert!(base(&app));
    // More strokes at 1:50; every other scale keeps the common ones.
    item["scales"] = serde_json::json!([{"scale": 50, "parts": [stroke(0.0), stroke(2.0), stroke(4.0)]}]);
    invoke(&mut app, OP_GRAPHICS_SET, std::slice::from_ref(&item)).remove(0).expect("shown");
    assert_eq!(scales.map(|scale| shown(&app, scale)), [(200.0, 3), (400.0, 1)]);
    for wrong in [
        serde_json::json!([{"scale": 0, "parts": []}]),
        serde_json::json!([{"scale": 50, "parts": []}, {"scale": 50, "parts": []}]),
        serde_json::json!([{"parts": []}]),
    ] {
        item["scales"] = wrong;
        let refused = invoke(&mut app, OP_GRAPHICS_SET, std::slice::from_ref(&item)).remove(0);
        assert_eq!(refused, Err("InvalidRequest".into()));
    }
}
