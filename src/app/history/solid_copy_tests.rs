//! UNDO of a copied solid takes every history record of the copy with it.

use crate::app::OpenCADStudio;
use document::Handle;
use std::collections::BTreeSet;

fn records(app: &OpenCADStudio) -> BTreeSet<Handle> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document.objects.iter().map(|(handle, _)| *handle).collect()
}

#[test]
fn undoing_a_solid_copy_leaves_no_history_records_behind() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("CYLINDER 0,0 7 17");
    let before = records(&app);

    let _ = app.run_command_line("COPY ALL \"\" 0,0 50,0 \"\"");
    let copied = records(&app);
    let solids = |app: &OpenCADStudio| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        document
            .entities()
            .filter(|entity| matches!(entity, document::EntityType::Solid3D(_)))
            .count()
    };
    assert_eq!(solids(&app), 2, "the solid was copied");
    assert!(copied.len() > before.len(), "the copy has its own history");

    app.undo_active_tab();
    assert_eq!(solids(&app), 1);
    assert_eq!(records(&app), before);

    app.redo_active_tab();
    assert_eq!(solids(&app), 2);
    assert_eq!(records(&app), copied);
}
