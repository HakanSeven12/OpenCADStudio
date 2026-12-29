//! Annotative block references placed with INSERT: the scale they are
//! stored at and the scale record they get.

use super::*;
use crate::command::{CadCommand, CmdResult};
use crate::modules::insert::insert_block::InsertBlockCommand;
use crate::scene::annotative;
use document::objects::{ObjectType, Scale};
use document::types::Vector3;
use document::EntityType;

/// INSERT a 10-unit block at scale 1 with 1:50 current, through the
/// command and the host's commit, and return the placed reference.
fn place(annotative_block: bool) -> (OpenCADStudio, document::entities::Insert, document::Handle) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.attribute_dialog = false;
    let scale = annotative::ensure_scale_object(
        &mut app.tabs[i].scene.session.document,
        &Scale::new("1:50", 1.0, 50.0),
    );
    assert!(app.tabs[i].scene.set_annotation_scale_named("1:50").is_some());
    app.tabs[i].scene.define_block_raw(
        "MARK",
        Vector3::ZERO,
        vec![EntityType::Line(document::entities::Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        ))],
    );
    let definition = app.tabs[i].scene.session.document.block_records.get("MARK").unwrap().handle;
    crate::scene::block_metadata::set_annotation_flags(
        &mut app.tabs[i].scene.session.document,
        definition,
        annotative_block,
        false,
    );

    let mut cmd =
        InsertBlockCommand::classic_for_block("MARK".to_string(), Vec::new(), String::new());
    let _ = cmd.on_point(glam::DVec3::new(100.0, 100.0, 0.0));
    let _ = cmd.on_text_input("1");
    let _ = cmd.on_text_input("1");
    assert!(matches!(
        cmd.on_text_input("0"),
        Some(CmdResult::Request(HostRequest::AttreqNeeded { .. }))
    ));
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    let _ = app.apply_cmd_result(CmdResult::Request(HostRequest::AttreqNeeded {
        block_name: "MARK".to_string(),
    }));
    let insert = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Insert(insert) if insert.block_name == "MARK" => Some(insert.clone()),
            _ => None,
        })
        .expect("the placed reference");
    (app, *insert, scale)
}

/// A reference to an annotative block placed at 1:50 shows straight away,
/// at the model size of that scale: the reference stores 50 for the scale
/// 1 typed, as the reference application does, and its one scale record,
/// for 1:50, is the default. It used to get no record, which hid it until
/// a regeneration, and then showed at the typed size.
#[test]
fn an_annotative_block_is_placed_at_the_current_annotation_scale() {
    let (app, insert, scale) = place(true);
    let document = &app.tabs[app.active_tab].scene.session.document;
    assert!((insert.x_scale() - 50.0).abs() < 1e-9, "x scale {}", insert.x_scale());
    assert!((insert.y_scale() - 50.0).abs() < 1e-9);
    assert_eq!(insert.insert_point, Vector3::new(100.0, 100.0, 0.0));

    let collection = annotative::annotation_scales_dict(document, insert.common.handle)
        .expect("the reference has a scale list");
    let records: Vec<_> = annotative::as_dict(document, collection)
        .unwrap()
        .entries
        .iter()
        .filter_map(|(_, leaf)| match document.objects.get(leaf) {
            Some(ObjectType::ObjectContextData(leaf)) => Some((leaf.scale, leaf.is_default)),
            _ => None,
        })
        .collect();
    assert_eq!(records, vec![(scale, true)]);
    assert!(!annotative::annotative_offscale_for(document, &insert.common, Some(scale), false));
}

#[test]
fn a_plain_block_keeps_the_typed_scale_and_gets_no_scale_record() {
    let (app, insert, _) = place(false);
    let document = &app.tabs[app.active_tab].scene.session.document;
    assert!((insert.x_scale() - 1.0).abs() < 1e-12);
    assert!(annotative::annotation_scales_dict(document, insert.common.handle).is_none());
}
