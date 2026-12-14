//! MOCORO through the app: each step changes the drawing while the command
//! stays at its prompt, the command's Undo takes back one step, and one UNDO
//! after the command takes back all of it.

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::{HistoryMsg, ScriptMsg};
use document::entities::Line;
use document::types::Vector3;
use document::{EntityType, Handle};

fn script(app: &mut OpenCADStudio, line: &str) {
    let _ = app.update_root(Message::Script(ScriptMsg::Line(line.to_string())));
}

fn app_with_line() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    let line = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(5.0, 5.0, 0.0));
    let handle = app.tabs[tab].scene.add_entity(EntityType::Line(line));
    (app, handle)
}

fn ends(app: &OpenCADStudio, handle: Handle) -> [(f64, f64); 2] {
    match app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(handle)
    {
        Some(EntityType::Line(line)) => [(line.start.x, line.start.y), (line.end.x, line.end.y)],
        _ => panic!("the line exists"),
    }
}

fn near(a: [(f64, f64); 2], b: [(f64, f64); 2]) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(p, q)| (p.0 - q.0).abs() < 1e-9 && (p.1 - q.1).abs() < 1e-9)
}

fn running(app: &OpenCADStudio) -> bool {
    app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .is_some_and(|command| command.name() == "MOCORO")
}

fn entities(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .count()
}

#[test]
fn mocoro_moves_turns_and_copies_and_one_undo_takes_the_command_back() {
    let (mut app, line) = app_with_line();
    script(&mut app, "MOCORO ALL  ");
    script(&mut app, "0,0 ");
    script(&mut app, "10,0 ");
    assert!(
        running(&app),
        "the command stays at its prompt after a move"
    );
    assert!(
        near(ends(&app, line), [(10.0, 0.0), (15.0, 5.0)]),
        "{:?}",
        ends(&app, line)
    );

    // A quarter turn about the base point, which followed the move to 10,0.
    script(&mut app, "R ");
    script(&mut app, "90 ");
    assert!(running(&app));
    assert!(
        near(ends(&app, line), [(10.0, 0.0), (5.0, 5.0)]),
        "{:?}",
        ends(&app, line)
    );

    // The command's Undo takes back the turn only.
    script(&mut app, "U ");
    assert!(running(&app));
    assert!(
        near(ends(&app, line), [(10.0, 0.0), (15.0, 5.0)]),
        "{:?}",
        ends(&app, line)
    );

    script(&mut app, "C ");
    script(&mut app, "10,20 ");
    assert_eq!(entities(&app), 2, "Copy leaves a copy");
    assert!(
        near(ends(&app, line), [(10.0, 0.0), (15.0, 5.0)]),
        "the selection stays"
    );

    script(&mut app, " ");
    assert!(!running(&app), "Enter ends the command");

    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(entities(&app), 1, "one UNDO takes the copy back");
    assert!(
        near(ends(&app, line), [(0.0, 0.0), (5.0, 5.0)]),
        "and the move, in the same step: {:?}",
        ends(&app, line)
    );
}
