//! AUDIT on a drawing whose objects were erased or undone.

use crate::app::OpenCADStudio;

fn audit(app: &mut OpenCADStudio) -> String {
    let before = app.command_line.history_plain_text().len();
    let _ = app.run_command_line("AUDIT N");
    app.command_line.history_plain_text()[before..].to_string()
}

fn drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

/// AUDIT counted every erased object as an error that it could not fix.
#[test]
fn an_erased_or_undone_object_is_no_audit_error() {
    let mut app = drawing();
    let _ = app.run_command_line("CIRCLE 0,0 5");
    let _ = app.run_command_line("CIRCLE 20,0 5");
    let _ = app.automation_op(r#"{"op":"undo"}"#);
    let report = audit(&mut app);
    assert!(report.contains("Total errors found 0 fixed 0"), "{report}");

    let i = app.active_tab;
    let circle = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .next()
        .expect("the first circle")
        .common()
        .handle;
    app.tabs[i].scene.erase_entities(&[circle]);
    let report = audit(&mut app);
    assert!(report.contains("Total errors found 0 fixed 0"), "{report}");
}

/// A real error is still reported beside an erased object.
#[test]
fn audit_still_reports_a_lost_owner() {
    let mut app = drawing();
    let _ = app.run_command_line("CIRCLE 0,0 5");
    let _ = app.run_command_line("CIRCLE 20,0 5");
    let _ = app.automation_op(r#"{"op":"undo"}"#);
    let document = &mut app.tabs[app.active_tab].scene.session.document;
    let circle = document.entities().next().expect("the first circle").common().handle;
    document
        .get_entity_mut(circle)
        .expect("the first circle")
        .common_mut()
        .owner_handle = document::Handle::new(0xFFFF);
    let report = audit(&mut app);
    assert!(!report.contains("Total errors found 0"), "{report}");
}
