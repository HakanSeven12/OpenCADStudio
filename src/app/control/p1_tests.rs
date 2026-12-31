//! Integration tests for the P1/P2 automation operations — template flows,
//! close, sysvar, layouts/page setups, cross-document copy, groups,
//! selection sets, per-page plotting, where filters and hatch readout.

#![cfg(test)]

use crate::app::OpenCADStudio;
use serde_json::{json, Value};
use crate::ui::window::wblock::WblockMsg;
use crate::ui::properties::PropMsg;
use crate::command::result::DocumentEdit;
use crate::ui::messages::HistoryMsg;

/// An id that no open document of `app` has. Document ids come from one
/// counter for the whole test process, so a fixed number can be the id of
/// a document the test itself opened when other tests ran first.
fn missing_document_id(app: &OpenCADStudio) -> u64 {
    app.tabs.iter().map(|tab| tab.id).max().unwrap_or(0) + 1
}

/// EXPLODE breaks a multileader on the sheet as the sheet draws it, as the
/// representation of the scale the sheet stores, even with a viewport onto
/// the model at 1:50 picked along with it.
#[test]
fn a_multileader_on_the_sheet_explodes_where_the_sheet_draws_it() {
    use document::entities::multileader::TextAttachmentPointType;
    use document::entities::MultiLeader;
    use document::types::Vector3;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    let (at_1, at_50, viewport) = a_sheet_with_a_1_50_viewport(&mut app);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    let note = document
        .add_entity_to_layout(
            EntityType::MultiLeader(Box::new(MultiLeader::with_text(
                "NOTE",
                Vector3::new(10.0, 5.0, 0.0),
                vec![Vector3::ZERO],
            ))),
            "Layout1",
        )
        .unwrap();
    let place = |document: &mut document::Document, x: f64| {
        if let Some(EntityType::MultiLeader(leader)) = document.get_entity_mut(note) {
            leader.context.text_location.x = x;
            // With a plane of its own, and attached by the edge that faces its
            // leader, its text stays where it is stored in any font.
            leader.context.base_point = Vector3::new(10.0, 5.0, 0.0);
            leader.context.text_attachment_point = TextAttachmentPointType::TopLeft;
        }
    };
    // Its text at x = 10 at 1:1, its own representation; at x = 500 at 1:50.
    assert!(crate::scene::annotative::create_annotation_context(document, note, at_1));
    place(document, 500.0);
    assert!(crate::scene::annotative::create_annotation_context(document, note, at_50));
    place(document, 10.0);
    scene.bump_geometry();
    scene.replace_selection([viewport, note].into_iter().collect());
    let _ = app.dispatch_command("EXPLODE");

    let document = &app.tabs[i].scene.session.document;
    assert!(document.get_entity(note).is_none(), "the multileader is exploded");
    let texts: Vec<f64> = document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::MText(text) if text.value == "NOTE" => Some(text.insertion_point.x),
            _ => None,
        })
        .collect();
    assert!(
        !texts.is_empty() && texts.iter().all(|x| (x - 10.0).abs() < 1e-6),
        "its text lands where the sheet draws it, at x = 10: {texts:?}"
    );
}

/// EXPLODE and XPLODE read the scale the sheet stores as often for many
/// objects on the sheet as for one.
#[test]
fn exploding_objects_on_the_sheet_reads_its_scale_once() {
    use crate::scene::annotative::SHEET_SCALE_LOOKUPS;
    use document::entities::{LwPolyline, LwVertex};
    use document::types::Vector2;
    use document::EntityType;

    let lookups = |command: &str, count: usize| -> usize {
        let mut app = OpenCADStudio::new_for_test();
        work_on_a_sheet_storing(&mut app, "1:1", 1.0);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let polylines: Vec<_> = (0..count)
            .map(|row| {
                let y = 10.0 * row as f64;
                let mut polyline = LwPolyline::new();
                polyline.vertices = [(0.0, y), (10.0, y), (10.0, y + 5.0)]
                    .into_iter()
                    .map(|(x, y)| LwVertex::new(Vector2::new(x, y)))
                    .collect();
                scene
                    .session
                    .document
                    .add_entity_to_layout(EntityType::LwPolyline(polyline), "Layout1")
                    .unwrap()
            })
            .collect();
        scene.bump_geometry();
        scene.replace_selection(polylines.into_iter().collect());
        SHEET_SCALE_LOOKUPS.with(|lookups| lookups.set(0));
        let _ = app.run_command_line(command);
        let lookups = SHEET_SCALE_LOOKUPS.with(std::cell::Cell::get);
        assert!(
            !app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .any(|entity| matches!(entity, EntityType::LwPolyline(_))),
            "{command} breaks every polyline"
        );
        lookups
    };
    for command in ["EXPLODE", "XPLODE COLOR 1"] {
        assert_eq!(
            lookups(command, 30),
            lookups(command, 1),
            "{command} reads the sheet's scale as often for 30 objects as for one"
        );
    }
}


/// The Properties palette shows a dimension on the sheet as the sheet draws it,
/// even with a viewport onto the model at 1:50 picked along with it: its text
/// where the representation of the scale the sheet stores puts it.
#[test]
fn the_properties_of_a_dimension_on_the_sheet_show_what_the_sheet_draws() {
    use crate::entities::common::parse_shown_number;
    use crate::scene::model::object::PropValue;
    use document::types::Vector3;
    use glam::DVec3;

    let mut app = OpenCADStudio::new_for_test();
    let (at_1, at_50, viewport) = a_sheet_with_a_1_50_viewport(&mut app);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    let dimension = document
        .add_entity_to_layout(
            crate::modules::annotate::linear_dim::linear_dimension_entity(
                DVec3::new(50.0, 50.0, 0.0),
                DVec3::new(250.0, 50.0, 0.0),
                DVec3::new(150.0, 100.0, 0.0),
                DVec3::X,
                None,
            ),
            "Layout1",
        )
        .unwrap();
    let place_text = |document: &mut document::Document, y: f64| {
        let base = document
            .get_entity_mut(dimension)
            .and_then(crate::entities::dimension::as_dimension_mut)
            .expect("the dimension")
            .base_mut();
        base.text_middle_point = Vector3::new(150.0, y, 0.0);
        base.text_user_positioned = true;
    };
    // Its text at y = 120 at 1:1, its own representation; at y = 300 at 1:50.
    place_text(document, 120.0);
    assert!(crate::scene::annotative::create_annotation_context(document, dimension, at_1));
    place_text(document, 300.0);
    assert!(crate::scene::annotative::create_annotation_context(document, dimension, at_50));
    place_text(document, 120.0);
    scene.bump_geometry();
    scene.replace_selection([viewport, dimension].into_iter().collect());
    app.refresh_properties();
    let group = app.tabs[i]
        .properties
        .selection_groups
        .iter()
        .find(|group| group.handles == [dimension])
        .cloned()
        .expect("a group of the dimension alone");
    let _ = app.update(crate::app::Message::Prop(PropMsg::SelectionGroupChanged(group)));

    let shown: Vec<Option<f64>> = app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|section| section.props.iter())
        .filter(|row| row.field == "text_y")
        .map(|row| match &row.value {
            PropValue::EditNumber(text, _) | PropValue::EditText(text) => parse_shown_number(text),
            _ => None,
        })
        .collect();
    assert!(
        !shown.is_empty() && shown.iter().all(|y| y.is_some_and(|y| (y - 120.0).abs() < 1e-6)),
        "the panel shows the text the sheet draws, at y = 120: {shown:?}"
    );
}


/// A new drawing worked on in Layout1's paper space, whose sheet stores 1:1
/// and holds a viewport onto the model at 1:50. Answers the 1:1 and 1:50
/// scales and that viewport.
fn a_sheet_with_a_1_50_viewport(
    app: &mut OpenCADStudio,
) -> (document::Handle, document::Handle, document::Handle) {
    use crate::scene::annotative::ensure_scale_object;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;

    let at_1 = work_on_a_sheet_storing(app, "1:1", 1.0);
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    let at_50 = ensure_scale_object(document, &Scale::new("1:50", 1.0, 50.0));
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.view_height = 5000.0;
    let viewport = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Layout1")
        .unwrap();
    document.set_viewport_annotation_scale(viewport, at_50);
    (at_1, at_50, viewport)
}

/// An object on the sheet shows its grips where the sheet draws it, as the
/// representation of the scale the sheet stores, even with a viewport onto
/// the model at 1:50 picked along with it.
#[test]
fn the_grips_of_an_object_on_the_sheet_sit_where_the_sheet_draws_it() {
    use document::entities::Text;
    use document::EntityType;

    let mut app = OpenCADStudio::new_for_test();
    let (at_1, at_50, viewport) = a_sheet_with_a_1_50_viewport(&mut app);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    let mut note = Text::new();
    note.value = "NOTE".to_string();
    note.height = 2.5;
    let note = document
        .add_entity_to_layout(EntityType::Text(Box::new(note)), "Layout1")
        .unwrap();
    let place = |document: &mut document::Document, x: f64| {
        if let Some(EntityType::Text(text)) = document.get_entity_mut(note) {
            text.insertion_point.x = x;
        }
    };
    // At x = 0 at 1:1, its own representation; at x = 500 at 1:50.
    assert!(crate::scene::annotative::create_annotation_context(document, note, at_1));
    place(document, 500.0);
    assert!(crate::scene::annotative::create_annotation_context(document, note, at_50));
    place(document, 0.0);
    scene.bump_geometry();
    scene.replace_selection([viewport, note].into_iter().collect());

    let grips = app.entity_grips_for(i, note).expect("the note's grips");
    let at = grips
        .iter()
        .find(|grip| grip.id == 0)
        .expect("its insertion grip")
        .world;
    assert!(
        at.x.abs() < 1e-9,
        "the grip sits on the note the sheet draws, at x = 0; it sits at x = {}",
        at.x
    );
}


/// A new drawing worked on in Layout1's paper space, whose sheet stores the
/// scale `name`: one paper unit to `drawing` units. Answers that scale.
fn work_on_a_sheet_storing(app: &mut OpenCADStudio, name: &str, drawing: f64) -> document::Handle {
    use crate::scene::annotative::ensure_scale_object;
    use document::entities::Viewport;
    use document::objects::Scale;
    use document::EntityType;

    app.automation_op(r#"{"op":"new"}"#);
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.set_current_layout("Layout1".to_string());
    let document = &mut scene.session.document;
    let mut sheet = Viewport::new();
    sheet.id = 1;
    sheet.width = 420.0;
    sheet.height = 297.0;
    sheet.view_height = 297.0;
    let sheet = document
        .add_entity_to_layout(EntityType::Viewport(Box::new(sheet)), "Layout1")
        .unwrap();
    ensure_scale_object(document, &Scale::new("1:1", 1.0, 1.0));
    let scale = ensure_scale_object(document, &Scale::new(name, 1.0, drawing));
    document.set_viewport_annotation_scale(sheet, scale);
    scale
}

/// A dimension on a sheet that stores 1:100 is drawn at paper size: its text
/// grip sits on the text the sheet draws, and sliding the text along the
/// dimension line leaves the line where it is.
#[test]
fn a_dimension_on_a_1_100_sheet_keeps_its_text_grip_on_the_drawn_text() {
    use glam::{DVec2, DVec3};

    let mut app = OpenCADStudio::new_for_test();
    let at_100 = work_on_a_sheet_storing(&mut app, "1:100", 100.0);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let document = &mut scene.session.document;
    // Text above the dimension line, and a line that follows its text.
    for style in document.dim_styles.iter_mut() {
        style.dimtxt = 2.5;
        style.dimgap = 0.625;
        style.dimexe = 5.0;
        style.dimtad = 1;
        style.dimtmove = 0;
    }
    let dimension = document
        .add_entity_to_layout(
            crate::modules::annotate::linear_dim::linear_dimension_entity(
                DVec3::ZERO,
                DVec3::new(4000.0, 0.0, 0.0),
                DVec3::new(2000.0, 100.0, 0.0),
                DVec3::X,
                None,
            ),
            "Layout1",
        )
        .unwrap();
    assert!(crate::scene::annotative::create_annotation_context(document, dimension, at_100));
    // Layout1 shows every scale, so the dimension is drawn whatever scale the
    // sheet is taken to draw at.
    scene.set_annotation_all_visible(true);
    scene.bump_geometry();

    let (mut low, mut high) = (DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY));
    let wires = scene.entity_wires();
    for wire in wires
        .iter()
        .filter(|wire| crate::scene::Scene::handle_from_wire_name(&wire.name) == Some(dimension))
    {
        let text = wire.text_verts.iter().map(|vertex| vertex.pos);
        for [x, y, _] in wire.points.iter().copied().chain(text) {
            if x.is_finite() && y.is_finite() {
                let point = DVec2::new(f64::from(x), f64::from(y));
                low = low.min(point);
                high = high.max(point);
            }
        }
    }
    let grip = app
        .entity_grips_for(i, dimension)
        .expect("the dimension's grips")
        .iter()
        .find(|grip| grip.id == 3)
        .expect("its text grip")
        .world;
    let at = grip.truncate();
    assert!(
        at.cmpge(low - 1.0).all() && at.cmple(high + 1.0).all(),
        "the text grip sits on the dimension the sheet draws, within {low} to {high}; it sits at {at}"
    );

    app.tabs[i].scene.apply_grip(
        dimension,
        3,
        crate::scene::GripApply::Absolute(grip + DVec3::new(50.0, 0.0, 0.0)),
    );
    let line = match app.tabs[i].scene.session.document.get_entity(dimension) {
        Some(document::EntityType::Dimension(entity)) => entity.base().definition_point.y,
        _ => panic!("the dimension"),
    };
    assert!(
        (line - 100.0).abs() < 1e-6,
        "sliding the text along the dimension line leaves the line at y = 100; it is at y = {line}"
    );
}

/// Envelope mutation against the active document: fills `{doc}` with the
/// document_id read from state, like every external client must.
fn mutate(app: &mut OpenCADStudio, request: &str) -> Value {
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    let doc = state["document_id"].as_u64().unwrap();
    app.automation_op(&request.replacen("{doc}", &doc.to_string(), 1))
}

fn count_type(app: &mut OpenCADStudio, kind: &str) -> u64 {
    let q = app.automation_op(&format!(
        r#"{{"op":"query","type":"{kind}","detail":"summary"}}"#
    ));
    q["count"].as_u64().unwrap()
}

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

#[test]
fn entities_copy_to_another_open_document() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    // A second document with its own layer table.
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;

    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"cp1","document_id":{target},"handles":["{handle}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1);

    // Source keeps the original; the target holds the fresh copy.
    assert_eq!(count_type(&mut app, "Circle"), 1);
    app.active_tab = 1;
    assert_eq!(count_type(&mut app, "Circle"), 1);
    app.active_tab = 0;

    // A missing target is refused.
    let missing = missing_document_id(&app);
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"cp2","document_id":{missing},"handles":["01"]}}"#
    ));
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "document_closed");
}

/// The copy is recorded in the target before it lands there, so one undo in the
/// target takes the whole pasted set back and leaves the source drawing alone.
#[test]
fn a_copy_to_another_document_undoes_in_the_target_only() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 2"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"cu1","document_id":{target},"handles":["{handle}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);

    app.active_tab = 1;
    assert_eq!(count_type(&mut app, "Circle"), 1, "the copy landed");
    let _ = app.update(crate::app::Message::History(HistoryMsg::Undo));
    assert_eq!(
        count_type(&mut app, "Circle"),
        0,
        "one undo in the target takes the whole copy back"
    );
    app.active_tab = 0;
    assert_eq!(
        count_type(&mut app, "Circle"),
        1,
        "and the source keeps the entity it copied"
    );
}

#[test]
fn a_copied_block_reference_arrives_with_its_definition() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,6"}"#);
    let q = app.automation_op(r#"{"op":"query","detail":"summary"}"#);
    let joined = q["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
        .collect::<Vec<_>>()
        .join(",");
    let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
        .as_u64()
        .unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"xd1","document_id":{doc},"name":"COPYME","base":[0,0,0],"handles":[{joined}]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let source = app.automation_op(r#"{"op":"query","type":"Insert","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"xd2","document_id":{target},"handles":["{source}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1);

    app.active_tab = 1;
    let record = app.tabs[1]
        .scene
        .session.document
        .block_records
        .iter()
        .find(|record| record.name == "COPYME");
    assert!(
        record.is_some(),
        "a copied reference must bring its definition: the target holds only {:?}",
        app.tabs[1]
            .scene
            .session.document
            .block_records
            .iter()
            .map(|record| record.name.clone())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        record
            .expect("the definition travelled")
            .entity_handles
            .len(),
        2,
        "and the definition arrives with the geometry it owns"
    );

    let copied = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#);
    assert_eq!(
        copied["entities"][0]["block"], "COPYME",
        "the moved reference keeps the authored name, not the source's anonymous representation"
    );

    let audit = app.automation_op(r#"{"op":"audit"}"#);
    let dangling: Vec<&Value> = audit["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|issue| issue["code"] == "missing_block")
        .collect();
    assert!(
        dangling.is_empty(),
        "the target must not be left with a reference to a record it does not have: {audit}"
    );
}

/// A copied reference whose definition holds another reference brings both
/// definitions, so the pasted block does not render with an empty member.
#[test]
fn a_copied_nested_reference_brings_both_definitions() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let line = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        [0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
        .as_u64()
        .unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"n1","document_id":{doc},"name":"INNER","base":[0,0,0],"handles":["{line}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let inner = app.automation_op(r#"{"op":"query","type":"Insert","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"n2","document_id":{doc},"name":"OUTER","base":[0,0,0],"handles":["{inner}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let outer = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#)["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["block"] == "OUTER")
        .and_then(|entity| entity["handle"].as_str())
        .expect("the OUTER reference")
        .to_owned();

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"n3","document_id":{target},"handles":["{outer}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);

    app.active_tab = 1;
    let names: Vec<String> = app.tabs[1]
        .scene
        .session.document
        .block_records
        .iter()
        .map(|record| record.name.clone())
        .collect();
    assert!(
        names.iter().any(|name| name == "OUTER") && names.iter().any(|name| name == "INNER"),
        "the target needs the outer definition and the one its member names: {names:?}"
    );
    let outer_record = app.tabs[1]
        .scene
        .session.document
        .block_records
        .iter()
        .find(|record| record.name == "OUTER")
        .expect("the outer record travelled");
    assert_eq!(outer_record.entity_handles.len(), 1);
    let member = app.tabs[1]
        .scene
        .session.document
        .get_entity(outer_record.entity_handles[0])
        .expect("the outer definition holds its member");
    let document::EntityType::Insert(member) = member else {
        panic!("the outer definition's member is not a reference: {member:?}");
    };
    assert_eq!(
        member.block_name, "INNER",
        "and that member names the definition the copy brought with it"
    );
    let audit = app.automation_op(r#"{"op":"audit"}"#);
    assert!(
        !audit["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "missing_block"),
        "the target holds every record the pasted reference names: {audit}"
    );
}

/// A document that holds a reference to a definition it does not have keeps
/// that reference when it is written and read back, so the missing record is
/// still visible to the server's own audit after a round trip rather than
/// being silently repaired or dropped on write.
#[test]
fn a_dangling_reference_survives_a_dxf_round_trip() {
    use document::entities::Insert;
    use document::types::Vector3;

    let mut doc = document::Document::new();
    doc.add_entity(document::EntityType::Insert(Box::new(Insert::new(
        "MISSING",
        Vector3::ZERO,
    ))))
    .expect("the seeded reference");
    let bytes = document::DxfWriter::new(&doc)
        .write_to_vec()
        .expect("the drawing writes");
    let reopened = document::DxfReader::from_reader(std::io::Cursor::new(bytes))
        .expect("the drawing reads")
        .read()
        .expect("the drawing opens");
    let reference = reopened
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Insert(insert) if insert.block_name == "MISSING" => {
                Some(insert.common.handle)
            }
            _ => None,
        })
        .expect("the reference is preserved on write");
    assert!(
        reopened.block_records.get("MISSING").is_none(),
        "and the record it names is still absent, so the defect is not hidden"
    );
    assert!(
        reopened.block_records.get("*Model_Space").is_some(),
        "while the records the drawing does have still travel, so the absence is not vacuous"
    );
    assert!(matches!(
        reopened.get_entity(reference),
        Some(document::EntityType::Insert(_))
    ));
}

/// A copied reference's attribute values point at a definition, and in the
/// target that is the definition the copy brought, not the handle the source
/// drawing gave it.
#[test]
fn a_copied_attribute_reference_points_at_the_targets_definition() {
    use document::entities::{AttributeDefinition, AttributeEntity, EntityType, Insert, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut definition = AttributeDefinition::new("TAG1".into(), "Tag one".into(), "first".into());
    definition.insertion_point = Vector3::new(2.0, 1.0, 0.0);
    app.tabs[0].scene.define_block_raw(
        "ATTR_BLOCK",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            )),
            EntityType::AttributeDefinition(Box::new(definition)),
        ],
    );
    let source_definition = app.tabs[0]
        .scene
        .session.document
        .block_records
        .get("ATTR_BLOCK")
        .expect("the definition was created")
        .entity_handles
        .iter()
        .copied()
        .find(|handle| {
            matches!(
                app.tabs[0].scene.session.document.get_entity(*handle),
                Some(EntityType::AttributeDefinition(_))
            )
        })
        .expect("the definition holds its attribute definition");

    let mut insert = Insert::new("ATTR_BLOCK", Vector3::ZERO);
    let mut attribute = AttributeEntity::new("TAG1".into(), "first".into());
    attribute.attdef_handle = source_definition;
    insert.attributes.push(attribute);
    let source = app.tabs[0]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(insert)))
        .expect("the seeded reference");

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    // Give the target a handle history of its own, so a source handle that
    // leaks into the copy cannot pass for a target handle by coincidence.
    for _ in 0..6 {
        app.tabs[1].scene.session.document.allocate_handle();
    }
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"at1","document_id":{target},"handles":["{:X}"]}}"#,
        source.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1);

    let doc = &app.tabs[1].scene.session.document;
    let record = doc
        .block_records
        .get("ATTR_BLOCK")
        .expect("the definition travelled");
    let target_definition = record
        .entity_handles
        .iter()
        .copied()
        .find(|handle| {
            matches!(doc.get_entity(*handle),
                Some(EntityType::AttributeDefinition(definition)) if definition.tag == "TAG1")
        })
        .expect("the copied definition holds a TAG1 definition");
    assert_ne!(
        target_definition, source_definition,
        "the target gives the definition its own handle"
    );
    let pasted = doc
        .entities()
        .find_map(|entity| match entity {
            EntityType::Insert(insert) if insert.block_name == "ATTR_BLOCK" => Some(insert),
            _ => None,
        })
        .expect("the reference arrived");
    assert_eq!(pasted.attributes.len(), 1, "the attribute value travelled");
    assert_eq!(pasted.attributes[0].tag, "TAG1");
    assert_eq!(
        pasted.attributes[0].attdef_handle, target_definition,
        "the value points at the definition in this drawing, not the handle the source gave it"
    );
}

/// A copied reference that shows its own evaluated copy brings both records —
/// the anonymous copy it displays and the dynamic definition it was evaluated
/// from — and keeps pointing at the definition in the target.
#[test]
fn a_copied_dynamic_reference_stays_dynamic_in_the_target() {
    use crate::scene::block_visibility;
    use document::entities::{EntityType, Insert, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "DYN",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_X,
        ))],
    );
    let reference = app.tabs[i]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new("DYN", Vector3::ZERO))))
        .expect("the seeded reference");
    let definition = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("DYN")
        .unwrap()
        .handle;
    let member = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get("DYN")
        .unwrap()
        .entity_handles[0];
    {
        let doc = &mut app.tabs[i].scene.session.document;
        let parameter = block_visibility::create(doc, definition, Vector3::ZERO).unwrap();
        block_visibility::add_state(doc, parameter, "Hidden", 0).unwrap();
        block_visibility::set_visible(doc, parameter, 1, &[member], false);
        block_visibility::finish_editing(doc, definition);
    }

    let name = app.tabs[i]
        .scene
        .visibility_representation(reference)
        .expect("the reference gets its own evaluated copy");
    assert!(name.starts_with("*U"), "and names it: {name}");

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    // Give the target a handle history of its own, so the source's record
    // handle cannot pass for the target's by coincidence.
    for _ in 0..6 {
        app.tabs[1].scene.session.document.allocate_handle();
    }
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"dy1","document_id":{target},"handles":["{:X}"]}}"#,
        reference.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1, "{r}");

    let doc = &app.tabs[1].scene.session.document;
    let pasted = doc
        .entities()
        .find_map(|entity| match entity {
            EntityType::Insert(insert) if insert.block_name == name => Some(insert.common.handle),
            _ => None,
        })
        .expect("the evaluated reference arrived");
    let names: Vec<&str> = doc
        .block_records
        .iter()
        .map(|record| record.name.as_str())
        .collect();
    assert!(
        names.contains(&"DYN"),
        "the dynamic definition travelled: {names:?}"
    );
    assert!(
        names.contains(&name.as_str()),
        "and so does the evaluated copy it displays: {names:?}"
    );
    let travelled = doc
        .block_records
        .get("DYN")
        .expect("the definition travelled")
        .handle;
    assert_ne!(
        travelled, definition,
        "the target defines it under its own handle"
    );
    assert_eq!(
        doc.dynamic_definition_for_insert(pasted),
        Some(travelled),
        "the reference still names the definition its copy was evaluated from, here in the target"
    );
    assert!(
        doc.block_representations
            .values()
            .any(|&block| block == travelled),
        "and the representation link is registered with this drawing"
    );
}

/// A copied definition whose member reference carries attribute values points
/// those values at the attribute definition inside the copied definition, not
/// at the handle the source drawing gave it.
#[test]
fn a_copied_definition_points_its_nested_attribute_at_its_definition() {
    use document::entities::{AttributeDefinition, AttributeEntity, EntityType, Insert, Line};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.tabs[0].scene.define_block_raw(
        "CHILD",
        Vector3::ZERO,
        vec![
            EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::UNIT_X)),
            EntityType::AttributeDefinition(Box::new(AttributeDefinition::new(
                "PART".into(),
                "Part".into(),
                "A1".into(),
            ))),
        ],
    );
    let child_definition = app.tabs[0]
        .scene
        .session.document
        .block_records
        .get("CHILD")
        .expect("the child definition was created")
        .entity_handles
        .iter()
        .copied()
        .find(|handle| {
            matches!(
                app.tabs[0].scene.session.document.get_entity(*handle),
                Some(EntityType::AttributeDefinition(_))
            )
        })
        .expect("the child holds its attribute definition");
    let mut child = Insert::new("CHILD", Vector3::ZERO);
    let mut attribute = AttributeEntity::new("PART".into(), "A1".into());
    attribute.attdef_handle = child_definition;
    child.attributes.push(attribute);
    let member = app.tabs[0]
        .scene
        .session.document
        .add_entity(EntityType::Insert(Box::new(child)))
        .expect("the seeded child reference");
    let doc = app.automation_op(r#"{"protocol":1,"op":"state"}"#)["document_id"]
        .as_u64()
        .unwrap();
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"block_define","request_id":"na1","document_id":{doc},"name":"OUTER","base":[0,0,0],"handles":["{:X}"]}}"#,
        member.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    let outer = app.automation_op(r#"{"op":"query","type":"Insert","detail":"full"}"#)["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entity| entity["block"] == "OUTER")
        .and_then(|entity| entity["handle"].as_str())
        .expect("the OUTER reference")
        .to_owned();

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    // Give the target a handle history of its own, so a source handle that
    // leaks into the copy cannot pass for a target handle by coincidence.
    for _ in 0..6 {
        app.tabs[1].scene.session.document.allocate_handle();
    }
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"na2","document_id":{target},"handles":["{outer}"]}}"#
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1, "{r}");

    let doc = &app.tabs[1].scene.session.document;
    let target_child = doc
        .block_records
        .get("CHILD")
        .expect("the child definition travelled")
        .entity_handles
        .iter()
        .copied()
        .find(|handle| {
            matches!(doc.get_entity(*handle),
                Some(EntityType::AttributeDefinition(definition)) if definition.tag == "PART")
        })
        .expect("the copied child holds its attribute definition");
    assert_ne!(
        target_child, child_definition,
        "the target gives the definition its own handle"
    );
    let outer_record = doc
        .block_records
        .get("OUTER")
        .expect("the outer definition travelled");
    let nested = outer_record
        .entity_handles
        .iter()
        .filter_map(|handle| match doc.get_entity(*handle) {
            Some(EntityType::Insert(insert)) if insert.block_name == "CHILD" => Some(insert),
            _ => None,
        })
        .next()
        .expect("the outer definition holds the child reference");
    assert_eq!(nested.attributes.len(), 1, "the attribute value travelled");
    assert_eq!(
        nested.attributes[0].attdef_handle, target_child,
        "the value points at the definition in this drawing, not the handle the source gave it"
    );
}

/// A copied raster has to arrive registered in the target the way an
/// interactive paste registers it: the target's own definition of its file,
/// plus the reactor that links image and definition both ways. A copy that
/// lands only the entity leaves the target holding an image no object graph
/// points at.
#[test]
fn a_copied_image_arrives_registered_in_the_target() {
    use document::objects::{ImageDefinition, ObjectType};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let definition = app.tabs[0].scene.session.document.allocate_handle();
    let mut image_definition = ImageDefinition::with_dimensions("fx.bmp", 8, 8);
    image_definition.handle = definition;
    app.tabs[0]
        .scene
        .session.document
        .objects
        .insert(definition, ObjectType::ImageDefinition(image_definition));
    let mut image =
        document::entities::RasterImage::new("fx.bmp", document::types::Vector3::ZERO, 8.0, 8.0);
    image.definition_handle = Some(definition);
    let source = app.tabs[0]
        .scene
        .session.document
        .add_entity(document::EntityType::RasterImage(Box::new(image)))
        .expect("the seeded image");

    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(99));
    let target = app.tabs[1].id;
    let r = app.automation_op(&format!(
        r#"{{"protocol":1,"op":"entities_copy_to","request_id":"xi1","document_id":{target},"handles":["{:X}"]}}"#,
        source.value()
    ));
    assert_eq!(r["ok"], true, "{}", r["error"]);
    assert_eq!(r["result"]["count"], 1);

    let doc = &app.tabs[1].scene.session.document;
    let pasted = doc
        .entities()
        .find(|entity| matches!(entity, document::EntityType::RasterImage(_)))
        .map(|entity| entity.common().handle)
        .expect("the copied image is missing from the target");
    let Some(document::EntityType::RasterImage(image)) = doc.get_entity(pasted) else {
        unreachable!();
    };
    let Some(definition) = image
        .definition_handle
        .and_then(|handle| doc.objects.get(&handle))
    else {
        panic!("the copied image points at no definition of its file");
    };
    assert!(
        matches!(definition, ObjectType::ImageDefinition(found) if found.file_name == "fx.bmp"),
        "the target must hold a definition of the copied file"
    );
    let Some(reactor) = image.definition_reactor_handle else {
        panic!("the copied image is not registered with its definition");
    };
    let Some(ObjectType::ImageDefinitionReactor(object)) = doc.objects.get(&reactor) else {
        panic!("the reactor object is missing from the target");
    };
    assert_eq!(object.owner, pasted);
    assert_eq!(object.image_handle, pasted);
    let Some(ObjectType::ImageDefinition(found)) =
        doc.objects.get(&image.definition_handle.unwrap())
    else {
        unreachable!();
    };
    assert!(
        found.reactors.contains(&reactor),
        "the definition lists the reactor of the image that was copied in"
    );
}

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
        assert!(sp["backend"].as_str().unwrap().len() > 0);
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

/// The protocol envelope a bridge supplies, for the operations the
/// automation surface does not carry (a grip drag lives in the control
/// surface only).
fn control(app: &mut OpenCADStudio, mut op: Value) -> Value {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
    let state = app.control_state();
    op["protocol"] = json!(1);
    op["document_id"] = state["document_id"].clone();
    op["revision"] = state["revision"].clone();
    op["client_id"] = json!("test");
    op["request_id"] = json!(format!("p1-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed)));
    let (response, task) = app.control_request(op);
    let _ = app.drive_headless_task(task);
    response
}

/// A line end from the `geometry` query, as (x, y).
fn line_point(entity: &Value, key: &str) -> (f64, f64) {
    let p = entity[key].as_array().expect("the line reports both ends");
    (p[0].as_f64().expect("x"), p[1].as_f64().expect("y"))
}

/// Whether a point is within solver tolerance of where it was drawn.
fn stays(p: (f64, f64), want: (f64, f64)) -> bool {
    (p.0 - want.0).abs() < 1e-9 && (p.1 - want.1).abs() < 1e-9
}

/// A fixed entity must not move under a grip drag: the constraint that
/// reports itself applied has to hold the geometry where it was drawn.
#[test]
fn a_fixed_entity_resists_a_grip_drag() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[10,5,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "a fixed line stays where it was drawn: {q}"
    );
}

/// A command transform must leave a fixed entity where it was, and say why.
#[test]
fn a_fixed_entity_resists_a_move() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    let moved = app.automation_op(r#"{"op":"run","cmd":"MOVE 0,0,0 5,5,0"}"#);
    assert_eq!(moved["ok"], json!(false), "{moved}");
    assert!(
        moved["error"]
            .as_str()
            .unwrap_or_default()
            .contains("fixed constraint"),
        "the refusal names the constraint: {moved}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "a fixed line stays put: {q}"
    );

    // The panel edits the current selection, which the command's completion
    // cleared; pick the line again to reach the same refusal through the
    // panel's own commit.
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    app.refresh_properties();
    let before = app.command_line.history.len();
    let _ = app.update(crate::app::Message::Prop(PropMsg::GeomInput {
        field: "start_x",
        value: "5".to_owned(),
    }));
    let _ = app.update(crate::app::Message::Prop(PropMsg::GeomCommit("start_x")));
    let refusal: Vec<_> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(
        refusal.iter().any(|text| text.contains("fixed constraint")),
        "the panel says why it ignored the edit: {refusal:?}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "the refused panel edit left the line put: {q}"
    );
}

/// A fixed object holds the whole selection: the free object is not moved
/// alone and the command is reported as refused.
#[test]
fn a_move_holds_the_whole_selection_when_one_object_is_fixed() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 20,0 30,0"}"#);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handles: Vec<String> = q["entities"]
        .as_array()
        .expect("two lines")
        .iter()
        .map(|entity| entity["handle"].as_str().expect("handle").to_owned())
        .collect();
    assert_eq!(handles.len(), 2, "{q}");
    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{}"]}}"#,
        handles[0]
    ));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{}","{}"]}}"#,
        handles[0], handles[1]
    ));
    let moved = app.automation_op(r#"{"op":"run","cmd":"MOVE 0,0,0 5,5,0"}"#);
    assert_eq!(moved["ok"], json!(false), "{moved}");
    assert!(
        moved["error"]
            .as_str()
            .unwrap_or_default()
            .contains("fixed constraint"),
        "the refusal names the constraint: {moved}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let placed = [((0.0, 0.0), (10.0, 0.0)), ((20.0, 0.0), (30.0, 0.0))];
    for (entity, (start, end)) in q["entities"]
        .as_array()
        .expect("two lines")
        .iter()
        .zip(placed)
    {
        assert!(
            stays(line_point(entity, "start"), start) && stays(line_point(entity, "end"), end),
            "neither line left its place: {q}"
        );
    }
}

/// Bounds alignment moves whole objects, so it answers the same refusal.
#[test]
fn a_fixed_entity_resists_bounds_alignment() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 20,0 30,0"}"#);
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handles: Vec<String> = q["entities"]
        .as_array()
        .expect("two lines")
        .iter()
        .map(|entity| entity["handle"].as_str().expect("handle").to_owned())
        .collect();
    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{}"]}}"#,
        handles[0]
    ));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");
    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{}","{}"]}}"#,
        handles[0], handles[1]
    ));

    let aligned = app.automation_op(r#"{"op":"run","cmd":"ALIGNLEFT"}"#);
    assert_eq!(aligned["ok"], json!(false), "{aligned}");
    assert!(
        aligned["error"]
            .as_str()
            .unwrap_or_default()
            .contains("fixed constraint"),
        "the refusal names the constraint: {aligned}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let placed = [((0.0, 0.0), (10.0, 0.0)), ((20.0, 0.0), (30.0, 0.0))];
    for (entity, (start, end)) in q["entities"]
        .as_array()
        .expect("two lines")
        .iter()
        .zip(placed)
    {
        assert!(
            stays(line_point(entity, "start"), start) && stays(line_point(entity, "end"), end),
            "neither line left its place: {q}"
        );
    }
}

/// The panel's boolean and choice rows that reshape a curve answer the same
/// refusal as its numeric rows.
#[test]
fn a_fixed_curve_resists_a_boolean_and_a_choice() {
    use document::entities::{Polyline2D, Spline, Vertex2D};
    use document::types::Vector3;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let mut polyline = Polyline2D::new();
    polyline
        .vertices
        .push(Vertex2D::new(Vector3::new(0.0, 0.0, 0.0)));
    polyline
        .vertices
        .push(Vertex2D::new(Vector3::new(10.0, 0.0, 0.0)));
    let polyline_handle = app
        .commit_entity_handle(document::EntityType::Polyline2D(Box::new(polyline)))
        .expect("the polyline commits");
    let mut spline = Spline::new();
    spline.control_points = vec![
        Vector3::new(0.0, 5.0, 0.0),
        Vector3::new(3.0, 8.0, 0.0),
        Vector3::new(6.0, 2.0, 0.0),
        Vector3::new(9.0, 5.0, 0.0),
    ];
    spline.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    spline.weights = vec![1.0; 4];
    let spline_handle = app
        .commit_entity_handle(document::EntityType::Spline(Box::new(spline.clone())))
        .expect("the spline commits");
    for handle in [polyline_handle, spline_handle] {
        app.automation_op(&format!(
            r#"{{"op":"select","handles":["{:X}"]}}"#,
            handle.value()
        ));
        let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
        assert_eq!(fixed["ok"], json!(true), "{fixed}");
    }

    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{:X}"]}}"#,
        polyline_handle.value()
    ));
    app.refresh_properties();
    let before = app.command_line.history.len();
    let _ = app.update(crate::app::Message::Prop(PropMsg::BoolToggle("pl2_closed")));
    let said: Vec<_> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(
        said.iter().any(|text| text.contains("fixed constraint")),
        "the Closed toggle says why it was ignored: {said:?}"
    );
    match app.tabs[app.active_tab]
        .scene
        .session.document
        .get_entity(polyline_handle)
    {
        Some(document::EntityType::Polyline2D(polyline)) => {
            assert!(!polyline.is_closed(), "the fixed polyline stayed open");
        }
        other => panic!("the polyline is still there: {other:?}"),
    }

    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{:X}"]}}"#,
        spline_handle.value()
    ));
    app.refresh_properties();
    let before = app.command_line.history.len();
    let _ = app.update(crate::app::Message::Prop(PropMsg::GeomChoiceChanged {
        field: "spline_method",
        value: "Control Vertices".to_owned(),
    }));
    let said: Vec<_> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(
        said.iter().any(|text| text.contains("fixed constraint")),
        "the Method choice says why it was ignored: {said:?}"
    );
    match app.tabs[app.active_tab]
        .scene
        .session.document
        .get_entity(spline_handle)
    {
        Some(document::EntityType::Spline(after)) => {
            assert_eq!(
                after.control_points, spline.control_points,
                "the fixed spline kept its points"
            );
        }
        other => panic!("the spline is still there: {other:?}"),
    }
}

/// A property write must not move a fixed entity, and must say why.
#[test]
fn a_fixed_entity_resists_a_property_write() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    let written = control(
        &mut app,
        json!({"op":"property","field":"start_x","value":5.0}),
    );
    assert_eq!(written["ok"], json!(false), "{written}");
    assert!(
        written["error"]
            .as_str()
            .unwrap_or_default()
            .contains("fixed constraint"),
        "the refusal names the constraint: {written}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "a fixed line stays put: {q}"
    );
}

/// A stretch that would move a fixed object is refused with the reason, and
/// the object keeps the coordinates it had.
#[test]
fn a_fixed_entity_resists_a_stretch() {
    use crate::command::CmdResult;

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let printed = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#);
    let handle = printed["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    app.automation_op(&format!(r#"{{"op":"select","handles":["{handle}"]}}"#));
    let fixed = app.automation_op(r#"{"op":"run","cmd":"GCFIX"}"#);
    assert_eq!(fixed["ok"], json!(true), "{fixed}");

    let before = app.command_line.history.len();
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::StretchEntities {
        handles: vec![document::Handle::new(
            u64::from_str_radix(&handle, 16).unwrap(),
        )],
        whole: Vec::new(),
        areas: vec![crate::command::StretchArea::box_world(
            glam::DVec3::new(-1.0, -1.0, 0.0),
            glam::DVec3::new(11.0, 1.0, 0.0),
        )],
        excluded_points: Vec::new(),
        delta: glam::DVec3::new(0.0, 5.0, 0.0),
    }));
    app.drive_headless_task(task).unwrap();
    let said: Vec<_> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(
        said.iter().any(|text| text.contains("fixed constraint")),
        "the stretch says why it moved nothing: {said:?}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    assert!(
        stays(line_point(entity, "start"), (0.0, 0.0))
            && stays(line_point(entity, "end"), (10.0, 0.0)),
        "a fixed line stays put through a stretch: {q}"
    );
}

/// A constraint command solves the whole network, so a command can move
/// geometry it never named. The completion says so and names the entity,
/// instead of leaving the operator to find the movement on the drawing.
#[test]
fn a_constraint_command_names_geometry_the_network_moves() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,50 10,50"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut short = None;
    for entity in drawn["entities"].as_array().expect("the two lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        if line_point(entity, "end").0 > 100.0 {
            long = Some(handle);
        } else {
            short = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let short = short.expect("the other line");
    // A span that no longer matches its line: the next solve has work to do,
    // and the line is not a participant of the constraint being added.
    app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::DistanceX,
            vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
            Some(DrivingValue::Literal(100.0)),
        );

    let before = app.command_line.history.len();
    let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddParametricConstraint {
        kind: ConstraintKind::Horizontal,
        refs: vec![ParametricRef::whole(short)],
        driving_param: None,
        label: "Horizontal constraint",
    }));
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    assert!(
        q["entities"].as_array().unwrap().iter().any(|entity| {
            (line_point(entity, "end").0 - line_point(entity, "start").0 - 100.0).abs() < 1e-6
        }),
        "the network corrected the line nobody named: {q}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {long}."
        )),
        "the completion names the line the network moved, and only it: {said:?}"
    );
}

/// The dedicated Horizontal command solves the same network, so it owes the
/// operator the same warning when the solve lands on geometry it never named.
#[test]
fn a_horizontal_command_names_geometry_the_network_moves() {
    use crate::command::{CmdResult, HorizontalConstraintSelection};
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,50 30,60"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the two lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        if line_point(entity, "end").0 > 100.0 {
            long = Some(handle);
        } else {
            slanted = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let slanted = slanted.expect("the slanted line");
    app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::DistanceX,
            vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
            Some(DrivingValue::Literal(100.0)),
        );

    let before = app.command_line.history.len();
    let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddHorizontalConstraint {
        kind: ConstraintKind::Horizontal,
        selection: HorizontalConstraintSelection::Reference(ParametricRef::whole(slanted)),
        direction: document::types::Vector3::new(1.0, 0.0, 0.0),
        label: "Horizontal",
    }));
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        said.contains(&"Horizontal constraint applied.".to_string()),
        "the command completes: {said:?}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {long}."
        )),
        "the dedicated command reports the line the network moved: {said:?}"
    );
}

/// A command that runs the solve for its own edit stays quiet about the
/// geometry that solve moves; the report belongs to constraint additions.
#[test]
fn a_move_command_does_not_report_geometry_the_solve_moves() {
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,50 30,60"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the two lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        if line_point(entity, "end").0 > 100.0 {
            long = Some(handle);
        } else {
            slanted = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let slanted = slanted.expect("the slanted line");
    let set = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::DistanceX,
        vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
        Some(DrivingValue::Literal(100.0)),
    );
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(slanted)],
        None,
    );

    app.automation_op(&format!(r#"{{"op":"select","handles":["{long:X}"]}}"#));
    let before = app.command_line.history.len();
    let moved = app.automation_op(r#"{"op":"run","cmd":"MOVE 0,0,0 0,10,0"}"#);
    assert_eq!(moved["ok"], json!(true), "{moved}");
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        !said
            .iter()
            .any(|text| text.contains("constraint network moved")),
        "a move command does not report the network's work: {said:?}"
    );
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let levelled = q["entities"].as_array().unwrap().iter().any(|entity| {
        let start = line_point(entity, "start");
        let end = line_point(entity, "end");
        (start.1 - end.1).abs() < 1e-6 && (start.0 - end.0).abs() < 50.0
    });
    assert!(
        levelled,
        "the solve ran and levelled the slanted line the command never named: {q}"
    );
}

/// A converted dimensional constraint is enforced by the drag that moves its
/// participant, not by some later constraint command that happens to walk the
/// network. The span is back at its constrained value before the drag ends;
/// which end the solver holds is the separate datum question.
#[test]
fn a_converted_constraint_clamps_the_grip_that_moves_it() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let dimension = app.tabs[i].scene.add_entity(
        crate::modules::annotate::linear_dim::linear_dimension_entity(
            glam::DVec3::ZERO,
            glam::DVec3::new(40.0, 0.0, 0.0),
            glam::DVec3::new(20.0, 10.0, 0.0),
            glam::DVec3::X,
            None,
        ),
    );
    app.tabs[i]
        .scene
        .attach_dimension_association(dimension, vec![Some(line), Some(line)]);
    app.tabs[i].scene.select_entity(dimension, false);
    let _ = app.dispatch_command("DCCONVERTAPPLY");
    assert!(
        app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .is_some_and(|set| set
                .constraints
                .iter()
                .any(|constraint| constraint.kind == ConstraintKind::DistanceX)),
        "the dimension converts to a driving horizontal span"
    );

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,0,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    let (start, end) = (line_point(entity, "start"), line_point(entity, "end"));
    assert!(
        (end.0 - start.0 - 40.0).abs() < 1e-6,
        "the converted constraint holds the measured span through the drag itself: {q}"
    );
}

/// The same constraint holds when an axis relation owns the line's direction:
/// the drag cannot stretch the span the dimension owns either.
#[test]
fn a_converted_constraint_clamps_the_grip_that_moves_a_level_line() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    app.tabs[i]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(line)],
            None,
        );
    let dimension = app.tabs[i].scene.add_entity(
        crate::modules::annotate::linear_dim::linear_dimension_entity(
            glam::DVec3::ZERO,
            glam::DVec3::new(40.0, 0.0, 0.0),
            glam::DVec3::new(20.0, 10.0, 0.0),
            glam::DVec3::X,
            None,
        ),
    );
    app.tabs[i]
        .scene
        .attach_dimension_association(dimension, vec![Some(line), Some(line)]);
    app.tabs[i].scene.select_entity(dimension, false);
    let _ = app.dispatch_command("DCCONVERTAPPLY");

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,10,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    let (start, end) = (line_point(entity, "start"), line_point(entity, "end"));
    assert!(
        (end.0 - start.0 - 40.0).abs() < 1e-6,
        "the converted constraint holds the span the drag cannot stretch: {q}"
    );
    assert!(
        (end.1 - start.1).abs() < 1e-6,
        "the level relation still holds after the drag: {q}"
    );
}

/// A created constraint's annotation is complete across a save: it measures
/// the span the constraint was given, and the written file carries the
/// anonymous block the live document leaves to the writer. Reopening resolves
/// the dimension back to model space.
#[test]
fn a_created_dimension_is_a_complete_record_across_a_save() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.automation_op(r#"{"op":"run","cmd":"LINE 700,200 700,240"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceY,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::new(700.0, 200.0, 0.0),
        second_point: glam::DVec3::new(700.0, 240.0, 0.0),
        location: glam::DVec3::new(740.0, 220.0, 0.0),
        axis: glam::DVec3::Y,
        direction: None,
        name: "d1".to_string(),
        expression: "40".to_string(),
        renamed: false,
        label: "Vertical distance constraint",
    }));
    app.drive_headless_task(task).unwrap();

    let set = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing has a constraint set");
    let id = set
        .constraints
        .iter()
        .find(|constraint| {
            matches!(&constraint.driving_param, Some(DrivingValue::Named(name)) if name == "d1")
        })
        .map(|constraint| constraint.id)
        .expect("the created constraint is driven by the name it was given");
    let dimension = set
        .dimensions
        .get(&id)
        .copied()
        .expect("the constraint drives a dimension");
    let record = |document: &document::Document| {
        let document::EntityType::Dimension(printed) = document
            .get_entity(dimension)
            .expect("the dimension is in the document")
        else {
            panic!("the constraint's dimension is a dimension");
        };
        (
            printed.base().actual_measurement,
            printed.base().block_name.clone(),
            printed.base().common.entity_mode,
        )
    };
    let (measured, block, mode) = record(&app.tabs[i].scene.session.document);
    assert!(
        (measured - 40.0).abs() < 1e-6,
        "the annotation measures the span the constraint was given: {measured}"
    );
    assert!(
        block.starts_with("*D"),
        "the live record names the annotation block it draws: {block:?}"
    );
    assert_eq!(
        mode,
        Some(2),
        "a dimension created in model space is a model-space record"
    );
    let live = app.tabs[i]
        .scene
        .session.document
        .block_records
        .get(&block)
        .expect("the live document holds the block the dimension names");
    assert!(
        !live.entity_handles.is_empty(),
        "the live annotation block holds the exploded geometry"
    );

    // The document prepared the way a worker save prepares it before writing.
    let document = app.tabs[i].scene.document_for_save_with(crate::io::xref::strip_resolved_xref_content);
    let version = document.version;
    let prepared = crate::io::prepare_document_for_save(document, version);
    let bytes = document::DxfWriter::new(&prepared).write_to_vec().unwrap();
    let reopened = document::DxfReader::from_reader(std::io::Cursor::new(bytes))
        .unwrap()
        .read()
        .unwrap();
    let (saved_measured, saved_block, saved_mode) = record(&reopened);
    assert!(
        (saved_measured - 40.0).abs() < 1e-6,
        "the measured span survives the save: {saved_measured}"
    );
    assert!(
        saved_block.starts_with("*D"),
        "the save bakes the annotation block: {saved_block:?}"
    );
    assert_eq!(
        saved_mode,
        Some(2),
        "reopening resolves the dimension to model space"
    );
    let annotation = reopened
        .block_records
        .get(&saved_block)
        .expect("the baked block is in the reopened document");
    assert!(
        !annotation.entity_handles.is_empty(),
        "the annotation block holds the exploded geometry"
    );
}

/// A dimensional constraint added by the constraint command owns the span its
/// value names, so the grip that moves one of its participants is clamped by
/// that drag rather than by whatever constraint command walks the network next.
/// Which end the solver holds is the separate datum question.
#[test]
fn a_created_constraint_clamps_the_grip_that_moves_it() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let constraint = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing has a constraint set")
        .constraints
        .iter()
        .find(|constraint| constraint.kind == ConstraintKind::DistanceX)
        .expect("the command added a horizontal span");
    // The form the clamp keys on: one entity's own two point markers, driven by a
    // named value, and enabled.
    assert_eq!(constraint.refs.len(), 2, "both ends are the participants");
    assert!(
        constraint
            .refs
            .iter()
            .all(|reference| reference.entity == line && reference.marker.is_some()),
        "and they are markers of the line the command was aimed at: {:?}",
        constraint.refs
    );
    assert!(
        constraint.enabled && constraint.driving_param.is_some(),
        "and it is the driving one: {:?}",
        constraint.driving_param
    );
    let span = |app: &OpenCADStudio| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(entity) = document.get_entity(line).unwrap() else {
            unreachable!("the participant is still a line");
        };
        entity.end.x - entity.start.x
    };
    assert!(
        (span(&app) - 100.0).abs() < 1e-6,
        "the value the constraint names sizes the line it was drawn on: {}",
        span(&app)
    );

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,10,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    let (start, end) = (line_point(entity, "start"), line_point(entity, "end"));
    assert!(
        (end.1 - 10.0).abs() < 1e-3,
        "the drag still moved the end off the axis it was aimed at: {q}"
    );
    assert!(
        (end.0 - start.0 - 100.0).abs() < 1e-6,
        "and the created constraint holds its own span through the drag: {q}"
    );
}

/// The clamp belongs to the constraint, not to the geometry it once sized: once
/// the constraint is deleted, the same grip on the same line answers to the
/// point it is dragged to. The line keeps the length it had at the delete — a
/// constraint going away does not resize what it was holding — but holding it
/// any further would leave the line unresizable by any editing route.
#[test]
fn a_deleted_constraint_stops_clamping_the_grip_that_moved_it() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let id = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing has a constraint set")
        .constraints
        .iter()
        .find(|constraint| constraint.kind == ConstraintKind::DistanceX)
        .expect("the command added a horizontal span")
        .id;
    let span = |app: &OpenCADStudio| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(entity) = document.get_entity(line).unwrap() else {
            unreachable!("the participant is still a line");
        };
        entity.end.x - entity.start.x
    };
    assert!(
        (span(&app) - 100.0).abs() < 1e-6,
        "the constraint is live, and sizing the line, before the delete: {}",
        span(&app)
    );

    app.delete_parametric_constraint(id);
    assert!(
        (span(&app) - 100.0).abs() < 1e-6,
        "the delete leaves the line at the constrained length it had, not the one it was drawn at: {}",
        span(&app)
    );

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,10,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = &q["entities"][0];
    let end = line_point(entity, "end");
    assert!(
        (end.0 - 80.0).abs() < 1e-3,
        "the deleted constraint no longer holds the line out to its own span: {q}"
    );
    assert!(
        (end.1 - 10.0).abs() < 1e-3,
        "and the end sits at the point the grip was released on: {q}"
    );
}

/// The delete command works on the selection: every constraint naming geometry in
/// the selection goes, and the constraints on geometry outside it are untouched.
/// Here the second line keeps its constraint and its size, while the constraint
/// removed from the first line stops clamping the next grip drag, which lands
/// where it is released rather than at the span the command deleted.
#[test]
fn the_delete_command_frees_the_grip_it_clamped() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    // A second line the selection will not touch, sized by its own constraint: the
    // command's reach is the selection, so this one has to survive.
    app.automation_op(r#"{"op":"run","cmd":"LINE 200,0 240,0"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let other = drawn["entities"]
        .as_array()
        .expect("two lines drawn")
        .iter()
        .find(|entity| entity["handle"].as_str() != Some(handle.as_str()))
        .map(|entity| {
            document::Handle::new(
                u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
            )
        })
        .expect("the second line");
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(other, 0),
        second: ParametricRef::point(other, 1),
        first_point: glam::DVec3::new(200.0, 0.0, 0.0),
        second_point: glam::DVec3::new(240.0, 0.0, 0.0),
        location: glam::DVec3::new(220.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d2".to_string(),
        expression: "60".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let span = |app: &OpenCADStudio, target: document::Handle| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let document::EntityType::Line(entity) = document.get_entity(target).unwrap() else {
            unreachable!("the participant is still a line");
        };
        entity.end.x - entity.start.x
    };
    assert!(
        (span(&app, line) - 100.0).abs() < 1e-6,
        "the constraint sizes the line before the command runs: {}",
        span(&app, line)
    );
    assert!(
        (span(&app, other) - 60.0).abs() < 1e-6,
        "and the other line is sized by its own constraint: {}",
        span(&app, other)
    );
    // Each constraint drew its own dimension and named its own parameter, so the
    // command's cleanup has something of both to remove — and something to spare.
    let (deleted_dimension, surviving_dimension) = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the drawing keeps its constraint set");
        let dimension = |entity: document::Handle| {
            set.constraints
                .iter()
                .filter(|constraint| constraint.refs.iter().any(|r| r.entity == entity))
                .find_map(|constraint| set.dimensions.get(&constraint.id).copied())
                .expect("a dimensional constraint draws a dimension")
        };
        (dimension(line), dimension(other))
    };
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1")
            && app.tabs[i].scene.named_parameters().contains("d2"),
        "both constraints drive a named parameter"
    );
    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("DELCONSTRAINT");
    assert!(
        (span(&app, line) - 100.0).abs() < 1e-6,
        "the command leaves the line the length the constraint had set: {}",
        span(&app, line)
    );
    let survivors = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing keeps its constraint set")
        .constraints
        .clone();
    assert_eq!(
        survivors.len(),
        1,
        "the constraint on the line outside the selection is the only survivor"
    );
    assert!(
        survivors
            .iter()
            .all(|constraint| constraint.refs.iter().all(|r| r.entity == other)),
        "and it is that line's own constraint"
    );
    assert!(
        (span(&app, other) - 60.0).abs() < 1e-6,
        "and the surviving constraint still sizes its line: {}",
        span(&app, other)
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(surviving_dimension)
            .is_some(),
        "the dimension the untouched constraint draws is not deleted with the other line's"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d2"),
        "and its parameter is still defined, because the constraint that reads it is still there"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(deleted_dimension)
            .is_none(),
        "and the deleted constraint's dimension goes with it"
    );
    assert!(
        !app.tabs[i].scene.named_parameters().contains("d1"),
        "and its parameter goes too, since nothing reads it any more"
    );

    let dragged = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle,"grip_id":1,"point":[80,10,0]}),
    );
    assert_eq!(dragged["ok"], json!(true), "{dragged}");
    let q = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let entity = q["entities"]
        .as_array()
        .expect("the read returns the drawn lines")
        .iter()
        .find(|row| row["handle"].as_str() == Some(handle.as_str()))
        .expect("the dragged line is still in the read");
    let end = line_point(entity, "end");
    assert!(
        (end.0 - 80.0).abs() < 1e-3,
        "and no deleted constraint holds the line out to its old span: {q}"
    );
    assert!(
        (end.1 - 10.0).abs() < 1e-3,
        "and the end sits at the point the grip was released on: {q}"
    );
}

/// Erasing geometry takes the constraints that named it, and with them the
/// dimension each constraint drew and the parameter it declared: leaving either
/// behind would draw a measurement over nothing and keep a name alive that
/// nothing reads.
#[test]
fn erasing_a_constrained_line_takes_its_constraint_and_its_dimension() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let dimension = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find_map(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    };
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "and declares a parameter"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(dimension).is_some(),
        "and the dimension it draws is in the drawing"
    );

    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("ERASE");

    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_none(),
        "the line is erased"
    );
    let (left, remembered) = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .map_or((0, 0), |set| (set.constraints.len(), set.dimensions.len()));
    assert_eq!(left, 0, "the constraint goes with the geometry it sized");
    assert_eq!(
        remembered, 0,
        "and the set stops pointing at the dimension it no longer has"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(dimension).is_none(),
        "and its dimension is not left drawn with no geometry to measure"
    );
    assert!(
        !app.tabs[i].scene.named_parameters().contains("d1"),
        "and the parameter it declared is not left behind for nothing to read"
    );

    app.automation_op(r#"{"op":"undo"}"#);
    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_some(),
        "undo brings the line back"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(dimension).is_some(),
        "with the dimension its constraint drew"
    );
    let (restored, remembered_again) = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .map_or((0, None), |set| {
            (
                set.constraints.len(),
                set.dimensions.values().copied().next(),
            )
        });
    assert_eq!(restored, 1, "and the constraint that sized it");
    assert_eq!(
        remembered_again,
        Some(dimension),
        "pointing again at the dimension it draws"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "and the parameter it declared"
    );
}

/// Erasing one of two lines that share a named parameter leaves the parameter
/// alone: the constraint on the line outside the selection still drives it, so
/// the purge must not read the name from the deleted constraint alone.
#[test]
fn erasing_one_of_two_lines_that_share_a_parameter_keeps_the_parameter() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    fn constrained(
        app: &mut OpenCADStudio,
        line: document::Handle,
        x: f64,
        name: &str,
        size: f64,
    ) -> document::Handle {
        let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::new(x, 0.0, 0.0),
            second_point: glam::DVec3::new(x + 40.0, 0.0, 0.0),
            location: glam::DVec3::new(x + 20.0, -10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: name.to_string(),
            expression: size.to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();
        let set = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find(|constraint| {
                matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(driven)) if driven == name
                )
            })
            .and_then(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    }

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let first = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        [0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&first, 16).unwrap());
    let deleted_dimension = constrained(&mut app, line, 0.0, "d1", 100.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 200,0 240,0"}"#);
    let other = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        .as_array()
        .expect("the read returns both lines")
        .iter()
        .find_map(|row| row["handle"].as_str().filter(|handle| **handle != first))
        .map(|handle| document::Handle::new(u64::from_str_radix(handle, 16).unwrap()))
        .expect("the second line has its own handle");
    let survivor_dimension = constrained(&mut app, other, 200.0, "d2", 60.0);
    // Adding or renaming rejects a duplicate, so sharing arises from loaded
    // data or from a block set naming a drawing-level parameter.
    {
        let scene = &mut app.tabs[i].scene;
        let set = scene
            .session.parametric_constraints
            .iter_mut()
            .find(|set| set.scope == ParametricScope::ModelSpace)
            .expect("the model-space set");
        let survivor = set
            .constraints
            .iter_mut()
            .find(|constraint| constraint.refs.iter().all(|r| r.entity == other))
            .expect("the second line's constraint");
        survivor.driving_param = Some(DrivingValue::Named("d1".to_string()));
        scene.named_parameters_mut().remove("d2");
    }
    let shared = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the model-space set")
        .constraints
        .iter()
        .find(|constraint| constraint.refs.iter().all(|r| r.entity == other))
        .and_then(|constraint| match &constraint.driving_param {
            Some(DrivingValue::Named(name)) => Some(name.clone()),
            _ => None,
        });
    assert_eq!(
        shared.as_deref(),
        Some("d1"),
        "both constraints drive d1 before the command runs"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "and d1 is defined before the command runs"
    );

    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("ERASE");

    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_none(),
        "the selected line is erased"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "the shared parameter stays, because the line outside the selection still drives it"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(deleted_dimension)
            .is_none(),
        "the erased line's dimension goes with it"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(survivor_dimension)
            .is_some(),
        "and the surviving line keeps the dimension it draws"
    );
    let survivors = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing keeps its constraint set")
        .constraints
        .clone();
    assert_eq!(
        survivors.len(),
        1,
        "only the second line's constraint stays"
    );
    assert!(
        survivors.iter().all(|constraint| {
            constraint.refs.iter().all(|r| r.entity == other)
                && matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(name)) if name == "d1"
                )
        }),
        "and it is the one that still drives the shared parameter"
    );
}

/// The dimension a constraint draws belongs to the constraint, not to the
/// user's layers: locking its layer does not keep it drawn over a line that is
/// gone.
#[test]
fn a_locked_layer_does_not_strand_the_dimension_of_an_erased_line() {
    use crate::command::CmdResult;
    use crate::scene::parametric_constraints::{
        ConstraintKind, ParametricRef, ParametricScope, DYNAMIC_DIMENSION_LAYER,
    };

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&handle, 16).unwrap());
    let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
        kind: ConstraintKind::DistanceX,
        first: ParametricRef::point(line, 0),
        second: ParametricRef::point(line, 1),
        first_point: glam::DVec3::ZERO,
        second_point: glam::DVec3::new(40.0, 0.0, 0.0),
        location: glam::DVec3::new(20.0, -10.0, 0.0),
        axis: glam::DVec3::X,
        direction: None,
        name: "d1".to_string(),
        expression: "100".to_string(),
        renamed: false,
        label: "Linear constraint",
    }));
    app.drive_headless_task(task).unwrap();
    let dimension = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find_map(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    };
    let dimension_layer = app.tabs[i]
        .scene
        .session.document
        .get_entity(dimension)
        .map(|entity| entity.common().layer.clone())
        .expect("the dimension is in the drawing");
    assert!(
        dimension_layer.eq_ignore_ascii_case(DYNAMIC_DIMENSION_LAYER),
        "the constraint draws its dimension on its own layer"
    );
    app.tabs[i]
        .scene
        .session.document
        .layers
        .get_mut(DYNAMIC_DIMENSION_LAYER)
        .expect("the constraint's layer exists")
        .lock();
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .layers
            .get(DYNAMIC_DIMENSION_LAYER)
            .is_some_and(|layer| layer.is_locked()),
        "and that layer is locked"
    );

    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("ERASE");

    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_none(),
        "the line is erased"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(dimension).is_none(),
        "and its dimension goes too, though its own layer is locked"
    );
}

/// The delete's cleanup drops a parameter only when nothing left reads it. Two
/// constraints share one name here, so the name offered by the deleted
/// constraint has to be checked against the surviving constraint, not only
/// against the one being removed.
#[test]
fn the_delete_command_keeps_a_parameter_a_surviving_constraint_still_drives() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    fn constrained(
        app: &mut OpenCADStudio,
        line: document::Handle,
        x: f64,
        name: &str,
        size: f64,
    ) -> document::Handle {
        let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::new(x, 0.0, 0.0),
            second_point: glam::DVec3::new(x + 40.0, 0.0, 0.0),
            location: glam::DVec3::new(x + 20.0, -10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: name.to_string(),
            expression: size.to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();
        let set = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find(|constraint| {
                matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(driven)) if driven == name
                )
            })
            .and_then(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    }

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let first = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        [0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&first, 16).unwrap());
    let deleted_dimension = constrained(&mut app, line, 0.0, "d1", 100.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 200,0 240,0"}"#);
    let other = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        .as_array()
        .expect("the read returns both lines")
        .iter()
        .find_map(|row| row["handle"].as_str().filter(|handle| **handle != first))
        .map(|handle| document::Handle::new(u64::from_str_radix(handle, 16).unwrap()))
        .expect("the second line has its own handle");
    let survivor_dimension = constrained(&mut app, other, 200.0, "d2", 60.0);
    // Both constraints name the same parameter. Adding or renaming rejects a
    // duplicate, so sharing arises from loaded data or from a block set naming
    // a drawing-level parameter; the cleanup has to notice it, because the name
    // comes from the deleted constraint while a constraint outside the
    // selection still drives it.
    {
        let scene = &mut app.tabs[i].scene;
        let set = scene
            .session.parametric_constraints
            .iter_mut()
            .find(|set| set.scope == ParametricScope::ModelSpace)
            .expect("the model-space set");
        let survivor = set
            .constraints
            .iter_mut()
            .find(|constraint| constraint.refs.iter().all(|r| r.entity == other))
            .expect("the second line's constraint");
        survivor.driving_param = Some(DrivingValue::Named("d1".to_string()));
        scene.named_parameters_mut().remove("d2");
    }
    let shared = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the model-space set")
        .constraints
        .iter()
        .find(|constraint| constraint.refs.iter().all(|r| r.entity == other))
        .and_then(|constraint| match &constraint.driving_param {
            Some(DrivingValue::Named(name)) => Some(name.clone()),
            _ => None,
        });
    assert_eq!(
        shared.as_deref(),
        Some("d1"),
        "both constraints drive d1 before the command runs"
    );
    assert!(
        !app.tabs[i].scene.named_parameters().contains("d2"),
        "and the parameter the setup retired is gone"
    );

    app.tabs[i].scene.select_entity(line, false);
    let _ = app.dispatch_command("DELCONSTRAINT");

    assert!(
        app.tabs[i].scene.named_parameters().contains("d1"),
        "the shared parameter stays, because the constraint outside the selection still drives it"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(deleted_dimension)
            .is_none(),
        "the deleted constraint's dimension still goes with it"
    );
    assert!(
        app.tabs[i]
            .scene
            .session.document
            .get_entity(survivor_dimension)
            .is_some(),
        "and the surviving constraint keeps the dimension it draws"
    );
    let survivors = app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the drawing keeps its constraint set")
        .constraints
        .clone();
    assert_eq!(
        survivors.len(),
        1,
        "only the second line's constraint stays"
    );
    assert!(
        survivors.iter().all(|constraint| {
            constraint.refs.iter().all(|r| r.entity == other)
                && matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(name)) if name == "d1"
                )
        }),
        "and it is the one that still drives the shared parameter"
    );
}

/// A constraint's dimension can be selected and erased on its own. The
/// constraint that sizes the line stays, but the set must stop pointing at the
/// handle that is gone, or a later block save rejects a dimension that is not
/// there.
#[test]
fn erasing_the_dimension_on_its_own_leaves_the_constraint_set_clean() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    fn constrained(
        app: &mut OpenCADStudio,
        line: document::Handle,
        y: f64,
        name: &str,
        expression: &str,
    ) -> document::Handle {
        let task = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddDimensionalConstraint {
            kind: ConstraintKind::DistanceX,
            first: ParametricRef::point(line, 0),
            second: ParametricRef::point(line, 1),
            first_point: glam::DVec3::new(0.0, y, 0.0),
            second_point: glam::DVec3::new(40.0, y, 0.0),
            location: glam::DVec3::new(20.0, y - 10.0, 0.0),
            axis: glam::DVec3::X,
            direction: None,
            name: name.to_string(),
            expression: expression.to_string(),
            renamed: false,
            label: "Linear constraint",
        }));
        app.drive_headless_task(task).unwrap();
        let set = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the constraint was added");
        set.constraints
            .iter()
            .find(|constraint| {
                matches!(
                    &constraint.driving_param,
                    Some(DrivingValue::Named(driven)) if driven == name
                )
            })
            .and_then(|constraint| set.dimensions.get(&constraint.id).copied())
            .expect("the constraint draws a dimension")
    }

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 40,0"}"#);
    let first = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        [0]["handle"]
        .as_str()
        .expect("the drawn line has a handle")
        .to_owned();
    let line = document::Handle::new(u64::from_str_radix(&first, 16).unwrap());
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,20 40,20"}"#);
    let other = app.automation_op(r#"{"op":"query","type":"Line","detail":"summary"}"#)["entities"]
        .as_array()
        .expect("the read returns both lines")
        .iter()
        .find_map(|row| row["handle"].as_str().filter(|handle| **handle != first))
        .map(|handle| document::Handle::new(u64::from_str_radix(handle, 16).unwrap()))
        .expect("the second line has its own handle");
    let erased = constrained(&mut app, line, 0.0, "d1", "100");
    let kept = constrained(&mut app, other, 20.0, "d2", "60");
    assert!(
        app.tabs[i].scene.session.document.get_entity(erased).is_some()
            && app.tabs[i].scene.session.document.get_entity(kept).is_some(),
        "both dimensions are drawn before one is erased"
    );

    app.tabs[i].scene.select_entity(erased, false);
    let _ = app.dispatch_command("ERASE");

    assert!(
        app.tabs[i].scene.session.document.get_entity(erased).is_none(),
        "the dimension goes when it is erased on its own"
    );
    assert!(
        app.tabs[i].scene.session.document.get_entity(line).is_some()
            && app.tabs[i].scene.session.document.get_entity(other).is_some(),
        "the lines it measured stay"
    );
    let (constraints, remembered) = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the set stays");
        (
            set.constraints.len(),
            set.dimensions.values().copied().collect::<Vec<_>>(),
        )
    };
    assert_eq!(constraints, 2, "and so do the constraints that size them");
    assert_eq!(
        remembered,
        vec![kept],
        "the set stops pointing at the dimension that is gone and keeps the other"
    );
    assert!(
        app.tabs[i].scene.named_parameters().contains("d1")
            && app.tabs[i].scene.named_parameters().contains("d2"),
        "and the parameters those constraints still read are kept"
    );

    app.automation_op(r#"{"op":"undo"}"#);
    assert!(
        app.tabs[i].scene.session.document.get_entity(erased).is_some(),
        "undo brings the erased dimension back"
    );
    let restored = {
        let set = app.tabs[i]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .expect("the set stays");
        set.dimensions.values().copied().collect::<Vec<_>>()
    };
    assert_eq!(
        restored.len(),
        2,
        "and the set points at both dimensions again"
    );
    assert!(
        restored.contains(&erased) && restored.contains(&kept),
        "the restored one and the one that never left"
    );
}

/// Auto-constraining a selection adds constraints the same way, so its
/// completion reports the geometry its solve moves outside the selection.
#[test]
fn auto_coincident_names_geometry_the_network_moves() {
    use crate::command::CmdResult;
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,80"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,200 30,210"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut upright = None;
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the three lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        let end = line_point(entity, "end");
        if end.0 > 100.0 {
            long = Some(handle);
        } else if end.0.abs() < 1e-6 {
            upright = Some(handle);
        } else {
            slanted = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let upright = upright.expect("the upright line");
    let slanted = slanted.expect("the slanted line");
    let set = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::DistanceX,
        vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
        Some(DrivingValue::Literal(100.0)),
    );
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(slanted)],
        None,
    );

    let before = app.command_line.history.len();
    let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddAutoCoincidentConstraints {
        handles: vec![long, upright],
    }));
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        said.iter()
            .any(|text| text.contains("coincident constraint(s) applied.")),
        "the command completes: {said:?}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {slanted}."
        )),
        "the completion names the line the network moved, and only it: {said:?}"
    );
}

/// The parallel command applies a follow-up result of its own once its second
/// line is placed. That result must not swallow the report the constraint
/// addition just queued.
#[test]
fn a_parallel_command_names_geometry_the_network_moves() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 100,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,20 100,40"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,200 30,210"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the three lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        if line_point(entity, "end").1 > 100.0 {
            slanted = Some(handle);
        }
    }
    let slanted = slanted.expect("the far slanted line");
    app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Horizontal,
            vec![ParametricRef::whole(slanted)],
            None,
        );

    let before = app.command_line.history.len();
    let _ = app.automation_op(r#"{"op":"run","cmd":"DCALIGNED"}"#);
    let _ = app.feed_active_cmd("2L");
    let _ = app.feed_active_cmd("50,0");
    let _ = app.feed_active_cmd("50,30");
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        said.iter()
            .any(|text| text.contains("Specify dimension line location")),
        "the command reaches its own placement prompt: {said:?}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {slanted}."
        )),
        "the completion names the line the network moved, and only it: {said:?}"
    );
}

/// The inference command adds constraints without a result, so it drains its
/// own report instead of leaving it for a later command to print.
#[test]
fn auto_constrain_names_geometry_the_network_moves() {
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 200,0"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,80"}"#);
    app.automation_op(r#"{"op":"run","cmd":"LINE 0,200 30,210"}"#);
    let drawn = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
    let mut long = None;
    let mut upright = None;
    let mut slanted = None;
    for entity in drawn["entities"].as_array().expect("the three lines") {
        let handle = document::Handle::new(
            u64::from_str_radix(entity["handle"].as_str().unwrap(), 16).unwrap(),
        );
        let end = line_point(entity, "end");
        if end.0 > 100.0 {
            long = Some(handle);
        } else if end.0.abs() < 1e-6 {
            upright = Some(handle);
        } else {
            slanted = Some(handle);
        }
    }
    let long = long.expect("the 200-long line");
    let upright = upright.expect("the upright line");
    let slanted = slanted.expect("the slanted line");
    let set = app.tabs[app.active_tab]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace);
    set.add(
        ConstraintKind::DistanceX,
        vec![ParametricRef::point(long, 0), ParametricRef::point(long, 1)],
        Some(DrivingValue::Literal(100.0)),
    );
    set.add(
        ConstraintKind::Horizontal,
        vec![ParametricRef::whole(slanted)],
        None,
    );

    app.automation_op(&format!(
        r#"{{"op":"select","handles":["{long:X}","{upright:X}"]}}"#
    ));
    let before = app.command_line.history.len();
    let inferred = app.automation_op(r#"{"op":"run","cmd":"AUTOCONSTRAIN"}"#);
    assert_eq!(inferred["ok"], json!(true), "{inferred}");
    let said: Vec<String> = app.command_line.history[before..]
        .iter()
        .map(|entry| entry.text.clone())
        .collect();
    assert!(
        said.iter()
            .any(|text| text.contains("constraint(s) applied")),
        "the command completes: {said:?}"
    );
    assert!(
        said.contains(&format!(
            "The constraint network moved 1 entity the command did not name: {slanted}."
        )),
        "the completion names the line the network moved, and only it: {said:?}"
    );
}

/// A block whose attributes an automation client fills by tag: WIDTH asks
/// for a value, CONST carries a fixed one.
fn define_attributed_block(app: &mut OpenCADStudio) {
    use document::entities::AttributeDefinition;
    use document::types::Vector3;
    let definition = |tag: &str, value: &str, at: Vector3| {
        let mut definition =
            AttributeDefinition::new(tag.to_string(), format!("{tag}:"), value.to_string());
        definition.insertion_point = at;
        definition.height = 1.0;
        definition
    };
    let mut constant = definition("CONST", "fixed", Vector3::new(0.0, 5.0, 0.0));
    constant.flags.constant = true;
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "TAGGED",
        Vector3::ZERO,
        vec![
            document::EntityType::AttributeDefinition(Box::new(definition(
                "WIDTH",
                "100",
                Vector3::new(2.0, 3.0, 0.0),
            ))),
            document::EntityType::AttributeDefinition(Box::new(constant)),
        ],
    );
}

/// `entities_create` placed an Insert without a way to give its attribute
/// values: the client had to ATTSYNC or patch `/attributes/N/value` by index
/// afterwards. The values now come in by tag, like `-INSERT` asks for them.
#[test]
fn entities_create_insert_takes_attribute_values_by_tag() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    define_attributed_block(&mut app);
    let created = mutate(
        &mut app,
        r#"{"protocol":1,"op":"entities_create","request_id":"attr-values","document_id":{doc},"entities":[
            {"type":"Insert","block":"TAGGED","position":[10,0],"attributes":{"width":"250"}}
        ]}"#,
    );
    assert_eq!(created["ok"], true, "{created}");
    let i = app.active_tab;
    let insert = app.tabs[i]
        .scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            document::EntityType::Insert(insert) if insert.block_name == "TAGGED" => {
                Some(insert.clone())
            }
            _ => None,
        })
        .expect("the reference was created");
    let values: Vec<(&str, &str)> = insert
        .attributes
        .iter()
        .map(|attribute| (attribute.tag.as_str(), attribute.value.as_str()))
        .collect();
    assert_eq!(values, vec![("WIDTH", "250"), ("CONST", "fixed")]);
    assert_eq!(
        insert.attributes[0].insertion_point,
        document::types::Vector3::new(12.0, 3.0, 0.0),
        "the attribute is placed by the reference"
    );
    assert!(insert
        .attributes
        .iter()
        .all(|attribute| !attribute.common.handle.is_null()));
}

#[test]
fn entities_create_insert_refuses_unknown_constant_and_non_text_attributes() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    define_attributed_block(&mut app);
    for (id, attributes, code) in [
        ("attr-unknown", r#"{"HEIGHT":"1"}"#, "unknown_attribute_tag"),
        (
            "attr-constant",
            r#"{"CONST":"other"}"#,
            "constant_attribute",
        ),
        (
            "attr-twice",
            r#"{"WIDTH":"1","width":"2"}"#,
            "invalid_attributes",
        ),
    ] {
        let refused = mutate(
            &mut app,
            &format!(
                r#"{{"protocol":1,"op":"entities_create","request_id":"{id}","document_id":{{doc}},"entities":[
                    {{"type":"Insert","block":"TAGGED","position":[0,0],"attributes":{attributes}}}
                ]}}"#
            ),
        );
        assert_eq!(refused["ok"], false, "{refused}");
        assert_eq!(refused["code"], code, "{refused}");
    }
    let spec =
        json!({"type":"Insert","block":"TAGGED","position":[0,0],"attributes":{"WIDTH":250}});
    assert!(crate::entity_creation::validate_entity(&spec, "").is_err());
    assert_eq!(count_type(&mut app, "Insert"), 0, "nothing was created");
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_undo_does_not_reissue_a_saved_linetype_handle() {
    use super::tests::request;
    use document::ifccad::{encode_ifccad_document, load_ifccad_bytes};
    use serde_json::json;

    let drawing = document::Ifccad
        .export_ifccad(&document::Document::new())
        .unwrap()
        .drawing;
    let encoded = encode_ifccad_document(&drawing).unwrap();
    let (loaded, session) = ocs_save::read_ifccad_for_edit(encoded.bytes()).unwrap();
    let session = session.expect("IFCCAD identity session");
    let mut app = OpenCADStudio::new_for_test();
    assert_eq!(request(&mut app, json!({"op":"new"}))["ok"], true);
    let tab = app.active_tab;
    app.tabs[tab].scene.session.document = loaded.document;
    app.tabs[tab].ifccad_session = Some(session.clone());

    let cmd = |app: &mut OpenCADStudio, command| {
        let reply = request(app, json!({"op":"run","cmd":command}));
        assert_eq!(reply["ok"], true, "{reply}");
    };
    let saved_pattern_id = |app: &OpenCADStudio, name| {
        let format = ocs_save::external_format("ifccad").unwrap();
        let bytes = ocs_save::write_external_for_edit(
            &app.tabs[tab].scene.session.document,
            format,
            true,
            Some(&session),
        )
        .unwrap();
        load_ifccad_bytes(&bytes, Default::default())
            .unwrap()
            .document()
            .line_patterns
            .iter()
            .find(|pattern| pattern.name.eq_ignore_ascii_case(name))
            .unwrap()
            .id
    };
    cmd(&mut app, "-LINETYPE CREATE FIRST 1,-1");
    let first_id = saved_pattern_id(&app, "FIRST");
    assert_eq!(request(&mut app, json!({"op":"undo"}))["ok"], true);
    assert!(app.tabs[tab]
        .scene
        .session.document
        .line_types
        .get("FIRST")
        .is_none());
    cmd(&mut app, "-LINETYPE CREATE SECOND 2,-2");
    assert_ne!(saved_pattern_id(&app, "SECOND"), first_id);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn native_xref_host_source_edit_grip_undo_and_offline_save() {
    use base64::Engine;
    use document::{EntityType, Vector3};
    let input = include_bytes!("../../../crates/ocs_save/tests/fixtures/xref.ifcx");
    let original = document::ifccad::load_ifccad_bytes(input, Default::default())
        .unwrap()
        .into_document();
    let (loaded, session) = ocs_save::read_ifccad_for_edit(input).unwrap();
    let session = session.unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document = loaded.document;
    crate::io::normalize_block_origins(&mut app.tabs[i].scene.session.document);
    app.tabs[i].ifccad_session = Some(session.clone());
    let handle = app.tabs[i]
        .scene
        .session.document
        .model_space_entities()
        .find_map(|e| matches!(e, EntityType::Insert(_)).then_some(e.common().handle))
        .unwrap();
    for endpoint in [12., 13.] {
        let mut source = document::Document::new();
        source.header.insertion_units = 6;
        source.header.model_space_insertion_base = Vector3::new(10., 20., 0.);
        source.header.fingerprint_guid = "{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}".into();
        source
            .add_entity(EntityType::Line(document::entities::Line::from_coords(
                10., 20., 0., endpoint, 20., 0.,
            )))
            .unwrap();
        let data = base64::engine::general_purpose::STANDARD
            .encode(document::DwgWriter::write_to_vec(&source).unwrap());
        let reply = control(
            &mut app,
            json!({"op":"xref_source_register","source_id":original.external_sources[0].id.0.to_string(),"file_name":"grondplan.dwg","data_base64":data}),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let doc = &app.tabs[i].scene.session.document;
        let owner = doc.block_records.get("grondplan").unwrap().handle;
        let line = doc
            .entities()
            .find_map(|e| match e {
                EntityType::Line(l) if l.common.owner_handle == owner => Some(l),
                _ => None,
            })
            .unwrap();
        assert_eq!(line.start, Vector3::ZERO);
        assert_eq!(line.end, Vector3::new(endpoint - 10., 0., 0.));
    }
    let reply = control(
        &mut app,
        json!({"op":"grip_drag","handle":handle.to_string(),"grip_id":0,"point":[11000,5000,0]}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    for op in ["undo", "redo"] {
        let reply = control(&mut app, json!({"op":op}));
        assert_eq!(reply["ok"], true, "{reply}");
    }
    let prepared = app.tabs[i].scene.document_for_save_with(crate::io::xref::strip_resolved_xref_content);
    let bytes = ocs_save::write_external_for_edit(
        &prepared,
        ocs_save::external_format("ifccad").unwrap(),
        false,
        Some(&session),
    )
    .unwrap();
    let saved = document::ifccad::load_ifccad_bytes(&bytes, Default::default())
        .unwrap()
        .into_document();
    assert_eq!(saved.external_sources, original.external_sources);
    assert_eq!(saved.model.entities.len(), original.model.entities.len());
    let native = saved
        .model
        .entities
        .iter()
        .filter_map(|e| e.as_native())
        .find_map(|e| match &e.kind {
            document::ifccad::IfccadEntityKind::Xref(x) => Some(x),
            _ => None,
        })
        .unwrap();
    for (actual, expected) in native
        .transform
        .placement
        .origin
        .iter()
        .zip([11000., 5000., 0.])
    {
        assert!(
            (actual - expected).abs() <= 0.001,
            "grip placement {actual} vs {expected}"
        );
    }
    assert_eq!(native.transform.scale, [500.; 3]);
    assert!(saved.blocks.is_empty());
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn ifccad_blocked_mline_survives_studio_edit_save_and_reopen() {
    use super::tests::request;
    use crate::app::{SaveContinuation, SavePurpose};
    use document::entities::{Line, MLine};
    use document::ifccad::{
        encode_ifccad_document, load_ifccad_bytes, IfccadLinePatternId, IfccadPreservationBinding,
        IfccadPreservationTarget,
    };
    use document::objects::{MLineStyle, MLineStyleElement, ObjectType, Scale};
    use document::tables::{Layer, LineType, LineTypeElement};
    use document::{Color, Document, EntityType, Vector3};
    use serde_json::json;

    fn live_mline(app: &OpenCADStudio) -> &MLine {
        let mut mlines = app.tabs[app.active_tab]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                EntityType::MLine(mline) => Some(mline),
                _ => None,
            });
        let mline = mlines.next().expect("live MLINE A");
        assert!(mlines.next().is_none(), "B must have no CAD geometry");
        mline
    }

    fn check_live_style(app: &OpenCADStudio) {
        let mline = live_mline(app);
        let document = &app.tabs[app.active_tab].scene.session.document;
        let Some(ObjectType::MLineStyle(style)) =
            document.objects.get(&mline.style_handle.unwrap())
        else {
            panic!("missing restored MLINESTYLE");
        };
        assert_eq!(style.name, "Wall edges");
        assert_eq!(style.elements.len(), 2);
        assert_eq!(style.elements[0].offset, -0.3);
        assert_eq!(style.elements[1].offset, 0.4);
        assert!(style
            .elements
            .iter()
            .all(|element| element.linetype == "Wall dash"));
        let pattern = document.line_types.get("Wall dash").unwrap();
        assert_eq!(pattern.pattern_length, 1.25);
        assert_eq!(
            pattern
                .elements
                .iter()
                .map(|entry| entry.length)
                .collect::<Vec<_>>(),
            [0.75, -0.5]
        );
    }

    let dir = std::env::temp_dir().join(format!("ocs-blocked-mline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("blocked-input.ifccad");
    let output = dir.join("blocked-output.ifccad");
    let mut source = Document::new();
    source.header.insertion_units = 4;
    let scale_dict = source.ensure_subdictionary("ACAD_SCALELIST");
    let mut scale = Scale::new("1:1", 1.0, 1.0);
    scale.handle = source.allocate_handle();
    scale.owner_handle = scale_dict;
    scale.is_unit_scale = true;
    let Some(ObjectType::Dictionary(dictionary)) = source.objects.get_mut(&scale_dict) else {
        panic!("missing fixture scale dictionary");
    };
    dictionary.insert("*A1".to_owned(), scale.handle);
    source
        .objects
        .insert(scale.handle, ObjectType::Scale(scale));
    source.header.current_annotation_scale = "1:1".into();
    crate::io::set_drawing_variable(&mut source, "CANNOSCALE", "1:1");
    let mut edited_layer = Layer::new("Edited MLINE");
    edited_layer.handle = source.allocate_handle();
    source.layers.add(edited_layer).unwrap();
    let mut pattern = LineType::new("Wall dash");
    pattern.handle = source.allocate_handle();
    pattern.elements = vec![LineTypeElement::dash(0.75), LineTypeElement::space(0.5)];
    pattern.pattern_length = 1.25;
    source.line_types.add(pattern).unwrap();
    let mut style = MLineStyle::new("Wall edges");
    style.handle = source.allocate_handle();
    style.owner = source.header.acad_mlinestyle_dict_handle;
    style.elements = vec![
        MLineStyleElement::full(-0.3, Color::ByLayer, "Wall dash"),
        MLineStyleElement::full(0.4, Color::ByLayer, "Wall dash"),
    ];
    let Some(ObjectType::Dictionary(dictionary)) = source.objects.get_mut(&style.owner) else {
        panic!("missing source MLINESTYLE dictionary");
    };
    dictionary.add_entry(&style.name, style.handle);
    let mut a = MLine::from_points(&[Vector3::new(2.0, 3.0, 0.0), Vector3::new(5.0, 3.0, 0.0)]);
    a.style_name.clone_from(&style.name);
    a.style_handle = Some(style.handle);
    source
        .objects
        .insert(style.handle, ObjectType::MLineStyle(style));
    let mut b_root = a.clone();
    b_root.translate(Vector3::new(10.0, 0.0, 0.0));
    source.add_entity(EntityType::MLine(Box::new(a))).unwrap();
    source.add_entity(EntityType::MLine(Box::new(b_root))).unwrap();
    source
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(1.0, 1.0, 0.0),
        )))
        .unwrap();
    let mut drawing = document::Ifccad.export_ifccad(&source).unwrap().drawing;
    drawing
        .line_patterns
        .retain(|pattern| pattern.name != "Wall dash");
    let b = drawing.model.entities[1].as_opaque().unwrap().clone();
    let missing = IfccadLinePatternId(250);
    drawing.id_counters.next_line_pattern_id = 251;
    let record = drawing
        .preservation
        .as_mut()
        .unwrap()
        .records
        .iter_mut()
        .find(|record| record.id == b.preservation_record_id)
        .unwrap();
    record.bindings.push(IfccadPreservationBinding {
        slot: "root-linetype".into(),
        source_key: "original-root-linetype".into(),
        target: IfccadPreservationTarget::LinePattern(missing),
    });
    let original_b = record.clone();
    let original_backing = drawing
        .preservation
        .as_ref()
        .unwrap()
        .records
        .iter()
        .find(|r| Some(r.id) == original_b.storage_backing)
        .unwrap()
        .clone();
    assert_eq!(drawing.preservation.as_ref().unwrap().records.len(), 3);
    std::fs::write(&input, encode_ifccad_document(&drawing).unwrap().bytes()).unwrap();

    let mut app = OpenCADStudio::new_for_test();
    let req = |app: &mut OpenCADStudio, request_json| {
        let result = request(app, request_json);
        assert_eq!(result["ok"], true, "{result}");
    };
    req(&mut app, json!({"op":"open","path":input}));
    check_live_style(&app);
    let original = live_mline(&app).vertices[0].position;
    let handle = live_mline(&app).common.handle;
    let tab = app.tabs[app.active_tab].id;
    let blocked = app.tabs[app.active_tab]
        .ifccad_session
        .as_ref()
        .unwrap()
        .blocked_entities();
    assert_eq!(blocked.len(), 1);
    assert_eq!(blocked[0].0, b.id);
    assert_eq!(original_backing.payload.as_ref().unwrap().version, 1);
    let i = app.active_tab;
    let wblock_dwg = dir.join("blocked-wblock.dwg");
    let wblock_ifccad = dir.join("blocked-wblock.ifccad");
    let history_before_wblock = app.command_line.history.len();
    let task = app.wblock_write(
        i,
        crate::modules::insert::block_cmdline::WblockSource::Drawing,
        wblock_dwg.clone(),
        4,
    );
    app.drive_headless_task(task).unwrap();
    assert!(!wblock_dwg.exists());
    assert!(app.command_line.history[history_before_wblock..]
        .iter()
        .any(|entry| { entry.text.contains("retained IFCCAD content") }));
    let task = app.wblock_write(
        i,
        crate::modules::insert::block_cmdline::WblockSource::Drawing,
        wblock_ifccad.clone(),
        4,
    );
    app.drive_headless_task(task).unwrap();
    let bytes = std::fs::read(&wblock_ifccad).unwrap();
    let file = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    assert!(file
        .document()
        .preservation
        .as_ref()
        .unwrap()
        .records
        .contains(&original_b));
    std::fs::remove_file(wblock_ifccad).unwrap();
    req(
        &mut app,
        json!({"op":"select","handles":[format!("{handle:X}")]}),
    );
    req(
        &mut app,
        json!({"op":"property","field":"layer","value":"Edited MLINE"}),
    );
    assert_eq!(live_mline(&app).common.layer, "Edited MLINE");
    req(&mut app, json!({"op":"run","cmd":"MOVE 0,0,0 10,4,0"}));
    let moved = original + Vector3::new(10.0, 4.0, 0.0);
    assert_eq!(live_mline(&app).vertices[0].position, moved);
    req(&mut app, json!({"op":"undo"}));
    assert_eq!(live_mline(&app).vertices[0].position, original);
    req(&mut app, json!({"op":"redo"}));
    assert_eq!(live_mline(&app).vertices[0].position, moved);

    req(&mut app, json!({"op":"new"}));
    assert_ne!(app.tabs[app.active_tab].id, tab);
    assert!(app.tabs[app.active_tab].ifccad_session.is_none());
    let i = app
        .tabs
        .iter()
        .position(|drawing| drawing.id == tab)
        .unwrap();
    let task = app.queue_native_save(
        i,
        output.clone(),
        document::DxfVersion::AC1032,
        SavePurpose::SaveAs,
        SaveContinuation::None,
        true,
        true,
    );
    app.drive_headless_task(task).unwrap();
    let saved = std::fs::read(&output).expect("queued Studio save");
    let file = load_ifccad_bytes(&saved, Default::default()).unwrap();
    let saved = file.document();
    assert_eq!(saved.model.entities.len(), 3);
    assert!(saved.model.entities[0].as_opaque().is_some());
    assert_eq!(saved.model.entities[1].id(), b.id);
    assert!(saved.model.entities[2].as_native().is_some());
    assert!(saved
        .line_patterns
        .iter()
        .all(|pattern| pattern.id != missing));
    assert!(saved
        .preservation
        .as_ref()
        .unwrap()
        .records
        .contains(&original_b));
    drop(app);

    let mut reopened = OpenCADStudio::new_for_test();
    req(&mut reopened, json!({"op":"open","path":output}));
    check_live_style(&reopened);
    assert_eq!(live_mline(&reopened).vertices[0].position, moved);
    assert_eq!(live_mline(&reopened).common.layer, "Edited MLINE");
    req(&mut reopened, json!({"op":"save"}));
    let bytes = std::fs::read(&output).unwrap();
    let file = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    assert!(file
        .document()
        .preservation
        .as_ref()
        .unwrap()
        .records
        .contains(&original_b));
    let no_live_mline = |app: &OpenCADStudio| {
        let tab = &app.tabs[app.active_tab];
        assert!(tab
            .scene
            .session.document
            .entities()
            .all(|entity| !matches!(entity, EntityType::MLine(_))));
        let blocked = tab.ifccad_session.as_ref().unwrap().blocked_entities();
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].0, b.id);
    };
    let handle = live_mline(&reopened).common.handle;
    req(
        &mut reopened,
        json!({"op":"select","handles":[format!("{handle:X}")]}),
    );
    req(&mut reopened, json!({"op":"run","cmd":"ERASE"}));
    no_live_mline(&reopened);
    req(&mut reopened, json!({"op":"undo"}));
    check_live_style(&reopened);
    assert_eq!(live_mline(&reopened).vertices[0].position, moved);
    assert_eq!(live_mline(&reopened).common.layer, "Edited MLINE");
    req(&mut reopened, json!({"op":"redo"}));
    no_live_mline(&reopened);
    let native = reopened.tabs[reopened.active_tab]
        .scene
        .session.document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Line(line) => Some(line.common.handle),
            _ => None,
        })
        .unwrap();
    req(
        &mut reopened,
        json!({"op":"select","handles":[format!("{native:X}")]}),
    );
    req(&mut reopened, json!({"op":"run","cmd":"MOVE 0,0,0 8,0,0"}));
    req(
        &mut reopened,
        json!({"op":"run","cmd":"-LINETYPE CREATE FENCE Fence 1.5,-0.25,0,-0.75"}),
    );
    req(&mut reopened, json!({"op":"save"}));
    drop(reopened);
    let bytes = std::fs::read(&output).unwrap();
    let file = load_ifccad_bytes(&bytes, Default::default()).unwrap();
    let saved = file.document();
    assert_eq!(saved.model.entities.len(), 2);
    assert_eq!(saved.model.entities[0].as_opaque().unwrap().id, b.id);
    assert!(saved.model.entities[1].as_native().is_some());
    assert!(saved
        .line_patterns
        .iter()
        .any(|pattern| pattern.name.eq_ignore_ascii_case("FENCE") && pattern.id.0 > missing.0));
    assert_eq!(
        saved.preservation.as_ref().unwrap().records,
        [original_backing, original_b]
    );
    let mut reopened = OpenCADStudio::new_for_test();
    req(&mut reopened, json!({"op":"open","path":output}));
    no_live_mline(&reopened);
    assert!(reopened.tabs[reopened.active_tab]
        .scene
        .session.document
        .entities()
        .any(|entity| {
            matches!(entity, EntityType::Line(line) if line.start == Vector3::new(8.0, 0.0, 0.0))
        }));
    drop(reopened);
    for path in [&input, &output] {
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_file(output.with_extension("bak"));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn xref_placement_all_owners_refresh_graphics_grips_history_and_offline_save() {
    use crate::scene::render_graph::{BlockRoot, BlockRootRole, RenderSceneGraph, SceneRoot};
    use base64::Engine;
    use document::{ifccad::*, EntityType, Vector3};
    fn drawn(doc: &document::Document, owner: document::Handle) -> Vec<(Vector3, Vector3)> {
        let depths = Default::default();
        let graph = RenderSceneGraph::new(doc, None, None, true, &depths);
        let mut points = vec![];
        graph.walk_root(
            SceneRoot::Block(BlockRoot {
                record: owner,
                role: if owner == doc.header.model_space_block_handle {
                    BlockRootRole::ModelSpace
                } else {
                    BlockRootRole::PaperSpace
                },
            }),
            |_, _| true,
            |entity, context| {
                if context
                    .insert_path
                    .iter()
                    .any(|i| i.block_name.starts_with("grondplan"))
                {
                    if let EntityType::Line(l) = entity {
                        points.push((
                            context.transform.apply(l.start),
                            context.transform.apply(l.end),
                        ));
                    }
                }
            },
        );
        points
    }
    let input = include_bytes!("../../../crates/ocs_save/tests/fixtures/xref-placement.ifcx");
    let original = load_ifccad_bytes(input, Default::default())
        .unwrap()
        .into_document();
    let (loaded, session) = ocs_save::read_ifccad_for_edit(input).unwrap();
    let session = session.unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document = loaded.document;
    crate::io::normalize_block_origins(&mut app.tabs[i].scene.session.document);
    app.tabs[i].ifccad_session = Some(session.clone());
    let model = app.tabs[i].scene.session.document.header.model_space_block_handle;
    let papers: Vec<_> = app.tabs[i]
        .scene
        .session.document
        .block_records
        .iter()
        .filter(|b| b.is_paper_space())
        .map(|b| b.handle)
        .collect();
    assert_eq!(papers.len(), 2);
    let mut previous = None;
    let mut last_source = String::new();
    for endpoint in [12., 13.] {
        let mut source = document::Document::new();
        source.header.insertion_units = 6;
        source.header.model_space_insertion_base = Vector3::new(10., 20., 0.);
        source.header.fingerprint_guid = "{E5B4A9AF-CF20-4FC9-A30F-FFB20FD987E1}".into();
        source
            .add_entity(EntityType::Line(document::entities::Line::from_coords(
                10., 20., 0., endpoint, 20., 0.,
            )))
            .unwrap();
        let paper = source
            .block_records
            .iter()
            .find(|b| b.is_paper_space())
            .unwrap()
            .handle;
        let mut hidden = document::entities::Line::from_coords(9999., 9999., 0., 10000., 9999., 0.);
        hidden.common.owner_handle = paper;
        source.add_entity(EntityType::Line(hidden)).unwrap();
        let data = base64::engine::general_purpose::STANDARD
            .encode(document::DwgWriter::write_to_vec(&source).unwrap());
        last_source = data.clone();
        let reply = control(
            &mut app,
            json!({"op":"xref_source_register","source_id":"1","file_name":"Detail.dwg","data_base64":data}),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let doc = &app.tabs[i].scene.session.document;
        let now = drawn(doc, model);
        assert_eq!(now.len(), 3, "two local occurrences plus direct Model");
        for p in &papers {
            assert_eq!(drawn(doc, *p).len(), 1, "source Paper must not propagate");
        }
        let direct = now.iter().find(|(p, _)| (p.x - 10.).abs() < 1e-8).unwrap();
        assert!(
            (direct.0 - Vector3::new(10., 20., 30.)).length() < 1e-8,
            "source base subtracted once: {direct:?}"
        );
        let want = Vector3::new(
            10. + 2. * (endpoint - 10.) * 0.5f64.cos(),
            20.,
            30. - 2. * (endpoint - 10.) * 0.5f64.sin(),
        );
        assert!((direct.1 - want).length() < 1e-8, "{direct:?} != {want:?}");
        if let Some(old) = previous {
            assert_ne!(
                now, old,
                "refresh must change dependent occurrence graphics"
            );
        }
        previous = Some(now);
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|e| match e {
            EntityType::Insert(x)
                if (x.common.owner_handle == model
                    && (x.block_name == "grondplan" || x.block_name == "LOCAL"))
                    || papers.contains(&x.common.owner_handle) =>
            {
                Some(x.common.handle)
            }
            _ => None,
        })
        .collect();
    assert_eq!(handles.len(), 5);
    for handle in handles {
        let owner = app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .unwrap()
            .common()
            .owner_handle;
        let layout = if owner == model {
            "Model".into()
        } else {
            app.tabs[i]
                .scene
                .session.document
                .block_records
                .iter()
                .find(|b| b.handle == owner)
                .and_then(|b| app.tabs[i].scene.session.document.objects.get(&b.layout))
                .and_then(|o| {
                    if let document::objects::ObjectType::Layout(l) = o {
                        Some(l.name.clone())
                    } else {
                        None
                    }
                })
                .unwrap()
        };
        let reply = control(&mut app, json!({"op":"layout_activate","name":layout}));
        assert_eq!(reply["ok"], true, "{reply}");
        // Headless tests have no real window to initialize the viewport dimensions.
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600., 800.);
        let before = drawn(&app.tabs[i].scene.session.document, owner);
        let bounds = |doc: &document::Document| {
            crate::scene::convert::tess::entity_bounds_in(doc, doc.get_entity(handle).unwrap())
        };
        let before_bounds = bounds(&app.tabs[i].scene.session.document);
        let reply = control(
            &mut app,
            json!({"op":"grip_drag","handle":handle.to_string(),"grip_id":0,"point":[15,20,30]}),
        );
        assert_eq!(reply["ok"], true, "{reply}");
        let moved = drawn(&app.tabs[i].scene.session.document, owner);
        assert_ne!(before, moved);
        let moved_bounds = bounds(&app.tabs[i].scene.session.document);
        assert_ne!(
            before_bounds, moved_bounds,
            "occurrence bounds must move with grips"
        );
        let reply = control(&mut app, json!({"op":"undo"}));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(drawn(&app.tabs[i].scene.session.document, owner), before);
        assert_eq!(bounds(&app.tabs[i].scene.session.document), before_bounds);
        let reply = control(&mut app, json!({"op":"redo"}));
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(drawn(&app.tabs[i].scene.session.document, owner), moved);
        assert_eq!(bounds(&app.tabs[i].scene.session.document), moved_bounds);
    }
    let prepared = app.tabs[i].scene.document_for_save_with(crate::io::xref::strip_resolved_xref_content);
    let bytes = ocs_save::write_external_for_edit(
        &prepared,
        ocs_save::external_format("ifccad").unwrap(),
        false,
        Some(&session),
    )
    .unwrap();
    let saved = load_ifccad_bytes(&bytes, Default::default())
        .unwrap()
        .into_document();
    assert_eq!(saved.external_sources, original.external_sources);
    assert_eq!(saved.blocks.len(), original.blocks.len());
    assert_eq!(saved.model.entities.len(), original.model.entities.len());
    assert_eq!(saved.paper_layouts.len(), 2);
    let expected_model = drawn(&app.tabs[i].scene.session.document, model);
    let name = |doc: &document::Document, handle| {
        let record = doc
            .block_records
            .iter()
            .find(|b| b.handle == handle)
            .unwrap();
        let document::objects::ObjectType::Layout(layout) =
            doc.objects.get(&record.layout).unwrap()
        else {
            panic!()
        };
        layout.name.clone()
    };
    let expected_paper: Vec<_> = papers
        .iter()
        .map(|p| {
            (
                name(&app.tabs[i].scene.session.document, *p),
                drawn(&app.tabs[i].scene.session.document, *p),
            )
        })
        .collect();
    let (offline, next) = ocs_save::read_ifccad_for_edit(&bytes).unwrap();
    let again = ocs_save::write_external_for_edit(
        &offline.document,
        ocs_save::external_format("ifccad").unwrap(),
        false,
        next.as_ref(),
    )
    .unwrap();
    let read = load_ifccad_bytes(&again, Default::default()).unwrap();
    assert_eq!(read.document().external_sources, saved.external_sources);

    // Sources are absent on reopen. Binding again must reproduce edited graphics,
    // including normalized local-block origins, rather than just source metadata.
    let mut reopened = OpenCADStudio::new_for_test();
    reopened.automation_op(r#"{"op":"new"}"#);
    let j = reopened.active_tab;
    reopened.tabs[j].scene.session.document = offline.document;
    crate::io::normalize_block_origins(&mut reopened.tabs[j].scene.session.document);
    reopened.tabs[j].ifccad_session = next;
    let reply = control(
        &mut reopened,
        json!({"op":"xref_source_register","source_id":"1","file_name":"Detail.dwg","data_base64":last_source}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let doc = &reopened.tabs[j].scene.session.document;
    let compare = |actual: Vec<(Vector3, Vector3)>, expected: &Vec<(Vector3, Vector3)>| {
        assert_eq!(actual.len(), expected.len());
        for ((a, b), (c, d)) in actual.iter().zip(expected) {
            assert!(
                (*a - *c).length() < 1e-9 && (*b - *d).length() < 1e-9,
                "offline/rebound graphics differ: {actual:?} != {expected:?}"
            );
        }
    };
    compare(
        drawn(doc, doc.header.model_space_block_handle),
        &expected_model,
    );
    for owner in doc.block_records.iter().filter(|b| b.is_paper_space()) {
        let key = name(doc, owner.handle);
        let expected = &expected_paper.iter().find(|(n, _)| *n == key).unwrap().1;
        compare(drawn(doc, owner.handle), expected);
    }
}

#[test]
fn read_only_blocks_wblock_node_graph_save_and_allows_plot() {
    let mut app = OpenCADStudio::new_headless(true);
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();

    let wblock_out = std::env::temp_dir().join(format!("ocs_ro_wb_{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&wblock_out);
    let wb_escaped = wblock_out.to_string_lossy().replace('\\', "\\\\");
    let wb_resp = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"ro-wb","document_id":{{doc}},"path":"{wb_escaped}","handles":["{handle}"]}}"#
        ),
    );
    assert_eq!(wb_resp["ok"], false, "{wb_resp}");
    assert_eq!(wb_resp["code"], "read_only", "{wb_resp}");
    assert!(!wblock_out.exists(), "wblock must not create files in read-only mode");

    let ocg_out = std::env::temp_dir().join(format!("ocs_ro_ng_{}.ocg", std::process::id()));
    let _ = std::fs::remove_file(&ocg_out);
    let ocg_escaped = ocg_out.to_string_lossy().replace('\\', "\\\\");
    let ng_resp = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"node_graph","request_id":"ro-ng","document_id":{{doc}},"action":"save","path":"{ocg_escaped}"}}"#
        ),
    );
    assert_eq!(ng_resp["ok"], false, "{ng_resp}");
    assert_eq!(ng_resp["code"], "read_only", "{ng_resp}");
    assert!(!ocg_out.exists(), "node_graph save must not create .ocg in read-only mode");

    // GUI and command-line write entry points are also blocked under --read-only.
    let err_before = app.command_line.error_revision;
    let _ = app.update(crate::app::Message::Wblock(WblockMsg::Save("*".to_string())));
    assert_ne!(app.command_line.error_revision, err_before);

    let err_before = app.command_line.error_revision;
    let _ = app.on_wblock_save_result_some("*".to_string(), wblock_out.clone());
    assert_ne!(app.command_line.error_revision, err_before);
    assert!(!wblock_out.exists());

    let err_before = app.command_line.error_revision;
    let _ = app.dispatch_command("WBLOCK");
    assert_ne!(app.command_line.error_revision, err_before);
    assert!(app.dialogs.wblock.is_none());

    let err_before = app.command_line.error_revision;
    let _ = app.on_graph(crate::ui::node_graph::GraphMsg::Save);
    assert_ne!(app.command_line.error_revision, err_before);

    // Maintainer Decision #3: PDF/SVG plot exports remain allowed in --read-only.
    let pdf_out = std::env::temp_dir().join(format!("ocs_ro_plot_{}.pdf", std::process::id()));
    let _ = std::fs::remove_file(&pdf_out);
    let pdf_escaped = pdf_out.to_string_lossy().replace('\\', "\\\\");
    let plot_resp = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"plot","request_id":"ro-plot","document_id":{{doc}},"path":"{pdf_escaped}"}}"#
        ),
    );
    assert_eq!(plot_resp["ok"], true, "{plot_resp}");
    assert!(pdf_out.is_file());
    let _ = std::fs::remove_file(&pdf_out);
}

#[test]
fn wblock_requires_overwrite_when_destination_exists() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 2"}"#);
    let handle = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#)
        ["entities"][0]["handle"]
        .as_str()
        .unwrap()
        .to_owned();

    let out = std::env::temp_dir().join(format!("ocs_wb_overwrite_{}.dxf", std::process::id()));
    std::fs::write(&out, b"keep").unwrap();
    let escaped = out.to_string_lossy().replace('\\', "\\\\");

    let refused = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-ow-1","document_id":{{doc}},"path":"{escaped}","handles":["{handle}"]}}"#
        ),
    );
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["code"], "destination_exists", "{refused}");
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");

    let allowed = mutate(
        &mut app,
        &format!(
            r#"{{"protocol":1,"op":"wblock","request_id":"wb-ow-2","document_id":{{doc}},"path":"{escaped}","overwrite":true,"handles":["{handle}"]}}"#
        ),
    );
    assert_eq!(allowed["ok"], true, "{allowed}");
    assert_ne!(std::fs::read(&out).unwrap(), b"keep");
    let _ = std::fs::remove_file(&out);
}

#[test]
fn legacy_automation_op_blocks_mutations_when_disabled() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.control.enabled = false;

    for req_line in [
        r#"{"op":"run","cmd":"CIRCLE 0,0 1"}"#,
        r#"{"op":"new"}"#,
        r#"{"op":"undo"}"#,
        r#"{"op":"select","clear":true}"#,
        r#"{"op":"text_replace","find":"a","replace":"b"}"#,
    ] {
        let resp = app.automation_op(req_line);
        assert_eq!(resp["ok"], false, "{req_line}: {resp}");
        assert_eq!(resp["code"], "disabled", "{req_line}: {resp}");
    }

    let read_resp = app.automation_op(r#"{"op":"layers"}"#);
    assert_eq!(read_resp["ok"], true, "{read_resp}");
}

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

#[path = "polyline_preservation_tests.rs"]
mod polyline_preservation_tests;
