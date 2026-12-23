//! What a command changes as it ends belongs to its undo step.

use super::super::*;

/// PASTEBLOCK defines a block and places it: one UNDO takes both back, and
/// one REDO brings both.
#[test]
fn a_pasted_block_is_one_undo_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let count = |app: &OpenCADStudio| {
        let document = &app.tabs[i].scene.session.document;
        (
            document.block_records.iter().count(),
            document
                .entities()
                .filter(|entity| matches!(entity, document::EntityType::Insert(_)))
                .count(),
        )
    };
    let run = |app: &mut OpenCADStudio, line: &str| {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    };
    run(&mut app, "LINE 0,0 10,0 \"\"");
    run(&mut app, "COPYCLIP ALL \"\"");
    let (blocks, _) = count(&app);
    run(&mut app, "PASTEBLOCK 20,0");
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(count(&app), (blocks + 1, 1));
    app.undo_active_tab();
    assert_eq!(count(&app), (blocks, 0), "one undo takes back the insert and its block");
    app.redo_active_tab();
    assert_eq!(count(&app), (blocks + 1, 1));
}
