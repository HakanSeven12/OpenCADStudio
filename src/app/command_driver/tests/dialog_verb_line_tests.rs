use super::super::*;

#[test]
fn bclose_takes_save_or_discard_on_its_line() {
    use document::{types::Vector3, EntityType};

    for (line, left, circles) in [
        ("BCLOSE S", 2, 0),
        ("BC _Save", 2, 0),
        ("BCLOSE D", 1, 0),
        ("BCLOSE S CIRCLE 50,50 3", 2, 1),
    ] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.define_block_raw(
            "VALVE",
            Vector3::ZERO,
            vec![EntityType::Line(document::Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))],
        );
        let _ = app.run_command_line("-BEDIT VALVE");
        assert!(app.tabs[i].active_block_edit_session().is_some());
        let _ = app.run_command_line("CIRCLE 3,0 2");

        let _ = app.run_command_line(line);

        assert!(app.tabs[i].active_block_edit_session().is_none(), "{line}: still open");
        assert_eq!(app.active_modal, None, "{line}");
        assert!(app.tabs[i].active_cmd.is_none(), "{line}: the word started a command");
        let document = &app.tabs[i].scene.session.document;
        let members = document.block_records.get("VALVE").unwrap().entity_handles.len();
        assert_eq!(members, left, "{line}");
        let model = document.block_records.get("*Model_Space").unwrap().handle;
        let drawn = document
            .entities()
            .filter(|e| matches!(e, EntityType::Circle(_)) && e.common().owner_handle == model)
            .count();
        assert_eq!(drawn, circles, "{line}");
    }
}

/// BLOCK, INSERT and TABLE open a window or palette by themselves; with
/// values on the line they are the command line forms.
#[test]
fn values_after_a_dialog_verb_go_to_its_command_line_form() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let run = |app: &mut OpenCADStudio, cmd: &str| {
        let reply = app.automation_op(&serde_json::json!({"op":"run","cmd":cmd}).to_string());
        assert!(app.active_modal.is_none(), "{cmd}: {reply:?}");
        let i = app.active_tab;
        assert!(app.tabs[i].active_cmd.is_none(), "{cmd}: {reply:?}");
    };
    run(&mut app, "CIRCLE 0,0 5");
    run(&mut app, "BLOCK Hole 0,0 ALL \"\"");
    run(&mut app, "INSERT Hole 40,20 1 1 0");
    run(&mut app, "_.insert Hole 60,20 1 1 0");
    run(&mut app, "TABLE 3 4 90,-5");
    let i = app.active_tab;
    let document = &app.tabs[i].scene.session.document;
    let at = |x: f64| {
        document.entities().any(|entity| {
            matches!(entity, document::EntityType::Insert(insert)
                if (insert.insert_point.x - x).abs() < 1e-9 && insert.insert_point.y == 20.0)
        })
    };
    assert!(at(40.0) && at(60.0));
    assert!(document
        .entities()
        .any(|entity| matches!(entity, document::EntityType::Table(_))));
    // Without values the verb still opens its window.
    let _ = app.run_command_line("BLOCK");
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::BlockDefinition));
}
