//! UNDO of a copied or moved solid also takes back its history records.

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

/// A move also moves the recorded construction. UNDO has to take that back
/// too, or the next edit rebuilds the solid where the undone move had put it.
#[test]
fn undoing_a_solid_move_takes_its_history_back() {
    let cases = [
        ("BOX 0,0,0 10,20,5", "ROTATE3D ALL \"\" 0,0,0 10,0,0 90"),
        ("CYLINDER 0,0 7 17", "SCALE ALL \"\" 0,0 2"),
        ("WEDGE 0,0,0 10,20,5", "MIRROR ALL \"\" 0,0 0,10 Y"),
    ];
    for (create, edit) in cases {
        let run = |moved: bool| {
            let mut app = OpenCADStudio::new_for_test();
            let _ = app.automation_op(r#"{"op":"new"}"#);
            let _ = app.run_command_line(create);
            let operation = |app: &OpenCADStudio| {
                let document = &app.tabs[app.active_tab].scene.session.document;
                let solid = document
                    .entities()
                    .find(|entity| matches!(entity, document::EntityType::Solid3D(_)))
                    .expect("the solid");
                format!("{:?}", document.solid_history_operation(solid.common().handle))
            };
            let created = operation(&app);
            if moved {
                let _ = app.run_command_line("MOVE ALL \"\" 0,0,0 1000,2000,50");
                let after = operation(&app);
                assert_ne!(after, created, "{create}: the move moves the history");
                app.undo_active_tab();
                assert_eq!(operation(&app), created, "{create}: undo");
                app.redo_active_tab();
                assert_eq!(operation(&app), after, "{create}: redo");
                app.undo_active_tab();
                app.tabs[app.active_tab].scene.session.deselect_all();
            }
            let _ = app.run_command_line(edit);
            let edited = operation(&app);
            assert_ne!(edited, created, "{create}: {edit}");
            edited
        };
        assert_eq!(run(true), run(false), "{create}: {edit} after an undone move");
    }
}
