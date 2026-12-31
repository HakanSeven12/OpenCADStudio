use super::super::*;
use document::entities::{Insert, Line};
use document::types::Vector3;
use document::EntityType;

#[test]
fn add_selected_on_a_reference_starts_an_insert_of_the_same_block() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "VALVE",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        ))],
    );
    let reference = app.tabs[i]
        .scene.session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new("VALVE", Vector3::ZERO))))
        .unwrap();
    app.tabs[i].scene.select_entity(reference, true);
    app.tabs[i].dirty = false;

    let _ = app.run_command_line("ADDSELECTED");

    assert!(app.command_line.last_error.is_none());
    let command = app.tabs[i]
        .active_cmd
        .as_ref()
        .expect("a new INSERT command was installed");
    assert_eq!(command.name(), "-INSERT");
    assert!(
        command.prompt().contains("Specify insertion point"),
        "the command is already at the placement step: {}",
        command.prompt()
    );
    // The name is pre-seeded: feeding the point completes placement with
    // a reference of the same definition (no name prompt is asked).
    let _ = app.feed_command(crate::command::StepInput::Point(
        glam::DVec3::new(20.0, 0.0, 0.0),
    ));
    let _ = app.feed_command(crate::command::StepInput::Enter);
    let _ = app.feed_command(crate::command::StepInput::Enter);
    let _ = app.feed_command(crate::command::StepInput::Enter);
    assert!(app.command_line.last_error.is_none());
    let placed = app.tabs[i]
        .scene.session.document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Insert(ins) => Some(ins.block_name.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        placed.iter().filter(|name| name.as_str() == "VALVE").count() == 2,
        "a second VALVE reference was placed: {placed:?}"
    );

    // A reference whose definition is not in the drawing is still refused.
    app.tabs[i].active_cmd = None;
    let orphan = app.tabs[i]
        .scene.session.document
        .add_entity(EntityType::Insert(Box::new(Insert::new("MISSING", Vector3::ZERO))))
        .unwrap();
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(orphan, true);
    let _ = app.run_command_line("ADDSELECTED");
    assert!(
        app.command_line
            .last_error
            .as_deref()
            .unwrap_or_default()
            .contains("not defined"),
        "{}",
        app.command_line.last_error.as_deref().unwrap_or_default()
    );
    assert!(app.tabs[i].active_cmd.is_none());
}
