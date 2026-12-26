use super::{purge_pass, KINDS, REGAPPS};
use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::HistoryMsg;
use document::entities::Line;
use document::tables::AppId;
use document::types::Vector3;
use document::xdata::ExtendedDataRecord;
use document::{Document, EntityType, Handle};

fn fresh() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn register(doc: &mut Document, name: &str) -> Handle {
    let mut app = AppId::new(name);
    let handle = doc.allocate_handle();
    app.handle = handle;
    doc.app_ids.add(app).unwrap();
    handle
}

fn use_app(doc: &mut Document, name: &str) {
    let mut line = Line::from_points(Vector3::ZERO, Vector3::UNIT_X);
    line.common
        .extended_data
        .add_record(ExtendedDataRecord::new(name));
    doc.add_entity(EntityType::Line(line)).unwrap();
}

#[test]
fn purge_regapps_keeps_order_handles_and_xdata_across_undo_and_redo() {
    let mut app = fresh();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    for n in 0..4096 {
        register(doc, &format!("UNUSED_{n:04}"));
        if n == 128 {
            register(doc, "USED");
            use_app(doc, "USED");
        }
    }
    register(doc, "XREF|APP");
    let before = doc.app_ids.clone();
    let mut kinds = [false; KINDS];
    kinds[REGAPPS] = true;
    let names = &purge_pass(doc, &[], kinds, "")[REGAPPS];
    assert_eq!(names.len(), 4096);
    assert_eq!(names[0], "UNUSED_0000");
    assert_eq!(names[4095], "UNUSED_4095");

    let _ = app.dispatch_command("PURGE REGAPPS");
    let after = app.tabs[i].scene.session.document.app_ids.clone();
    assert_eq!(after.handle(), before.handle());
    assert!(after
        .iter()
        .eq(before.iter().filter(|a| !a.name.starts_with("UNUSED_"))));
    assert!(after.contains("ACAD") && after.contains("USED") && after.contains("XREF|APP"));

    // An empty second pass should not consume an undo step.
    let _ = app.dispatch_command("PURGE REGAPPS");
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(app.tabs[i].scene.session.document.app_ids, before);
    let _ = app.update(Message::History(HistoryMsg::Redo));
    assert_eq!(app.tabs[i].scene.session.document.app_ids, after);
}

#[test]
fn purge_regapps_filters_names_and_keeps_shared_users_and_metadata() {
    let mut app = fresh();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let shared = register(doc, "TARGET");
    register(doc, "OTHER");
    doc.app_ids.get_mut("OTHER").unwrap().handle = shared;
    register(doc, "METADATA");
    doc.set_object_xdata_record(shared, ExtendedDataRecord::new("METADATA"));
    let ambiguous = register(doc, "TARGET_AMBIGUOUS");
    register(doc, "USED");
    doc.app_ids.get_mut("USED").unwrap().handle = ambiguous;
    use_app(doc, "USED");
    register(doc, "ALSO");

    let _ = app.dispatch_command("PURGE REGAPPS tar*,ALSO");
    let doc = &app.tabs[i].scene.session.document;
    assert!(!doc.app_ids.contains("TARGET") && !doc.app_ids.contains("ALSO"));
    assert!(doc.app_ids.contains("OTHER") && doc.object_xdata(shared).is_some());
    assert!(doc.app_ids.contains("TARGET_AMBIGUOUS") && doc.app_ids.contains("USED"));
}

#[test]
fn purge_regapps_releases_nested_xdata_in_one_undo_step() {
    let mut app = fresh();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let owner = register(doc, "UNUSED");
    register(doc, "NESTED_APP");
    doc.set_object_xdata_record(owner, ExtendedDataRecord::new("NESTED_APP"));
    let before = doc.app_ids.clone();

    let _ = app.dispatch_command("PURGE REGAPPS");
    let doc = &app.tabs[i].scene.session.document;
    assert!(doc.object_xdata(owner).is_none());
    assert!(!doc.app_ids.contains("UNUSED") && !doc.app_ids.contains("NESTED_APP"));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    let doc = &app.tabs[i].scene.session.document;
    assert!(doc.object_xdata(owner).is_some());
    assert_eq!(doc.app_ids, before);
    let _ = app.update(Message::History(HistoryMsg::Redo));
    let doc = &app.tabs[i].scene.session.document;
    assert!(doc.object_xdata(owner).is_none());
    assert!(!doc.app_ids.contains("UNUSED") && !doc.app_ids.contains("NESTED_APP"));
}
