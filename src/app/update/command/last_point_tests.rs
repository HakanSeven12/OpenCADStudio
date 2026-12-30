use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use document::EntityType;
use glam::DVec3;

fn drawing(dyn_input: bool) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = dyn_input;
    app
}

/// Types `text` key by key, as the keyboard does, then Enter.
fn type_keys(app: &mut OpenCADStudio, text: &str) {
    for c in text.chars() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(c.to_string())));
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

/// Centres of the circles, oldest first.
fn centres(app: &OpenCADStudio) -> Vec<DVec3> {
    let mut circles: Vec<_> = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|e| match e {
            EntityType::Circle(c) => {
                Some((c.common.handle.value(), DVec3::new(c.center.x, c.center.y, c.center.z)))
            }
            _ => None,
        })
        .collect();
    circles.sort_by_key(|(handle, _)| *handle);
    circles.into_iter().map(|(_, centre)| centre).collect()
}

/// `@` at the first point of a command measures from the last point of the
/// command before it, and on its own is that point.
#[test]
fn a_first_point_is_relative_to_the_last_point_of_the_command_before() {
    for (typed, centre) in [
        ("@5,0", DVec3::new(15.0, 4.0, 0.0)),
        ("@5<90", DVec3::new(10.0, 9.0, 0.0)),
        ("@", DVec3::new(10.0, 4.0, 0.0)),
    ] {
        let mut app = drawing(false);
        let _ = app.run_command_line("LINE 0,0 10,4 \"\"");
        let _ = app.run_command_line(&format!("CIRCLE {typed} 3"));
        assert_eq!(centres(&app), [centre], "{typed} on one line");

        for dyn_input in [false, true] {
            let mut app = drawing(dyn_input);
            let _ = app.run_command_line("LINE 0,0 10,4 \"\"");
            let _ = app.dispatch_command("CIRCLE");
            app.sync_dyn_fields();
            // A typed angle takes the side the cursor is on: above the point.
            let i = app.active_tab;
            app.tabs[i].last_cursor_world = DVec3::new(12.0, 20.0, 0.0);
            type_keys(&mut app, typed);
            type_keys(&mut app, "3");
            let at = centres(&app);
            assert_eq!(at.len(), 1, "{typed}, dynamic input {dyn_input}");
            assert!((at[0] - centre).length() < 1e-9, "{typed}, dynamic input {dyn_input}: {at:?}");
        }
    }
}

/// Without `@` the first point stays absolute, and the last point of another
/// drawing or of another space is none here.
#[test]
fn a_last_point_belongs_to_its_drawing() {
    let mut app = drawing(false);
    let _ = app.run_command_line("LINE 0,0 10,4 \"\"");
    let _ = app.run_command_line("CIRCLE 5,0 3");
    assert_eq!(centres(&app), [DVec3::new(5.0, 0.0, 0.0)]);
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("CIRCLE @7,0 3");
    assert_eq!(centres(&app), [DVec3::new(7.0, 0.0, 0.0)]);
}

/// Enter after `@` was taken back ends the command, as it does with nothing
/// typed.
#[test]
fn backspace_takes_a_typed_at_back() {
    let mut app = drawing(true);
    let _ = app.run_command_line("LINE 0,0 10,4 \"\"");
    let _ = app.dispatch_command("CIRCLE");
    app.sync_dyn_fields();
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("@".into())));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Backspace));
    assert!(!app.dyn_ui.dyn_at_typed);
    let _ = app.try_dyn_commit();
    type_keys(&mut app, "3");
    assert!(centres(&app).is_empty());

    // The coordinates typed after it are the drawing's again.
    let mut app = drawing(true);
    let _ = app.run_command_line("LINE 0,0 10,4 \"\"");
    let _ = app.dispatch_command("CIRCLE");
    app.sync_dyn_fields();
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("@".into())));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Backspace));
    type_keys(&mut app, "5,1");
    type_keys(&mut app, "3");
    assert_eq!(centres(&app), [DVec3::new(5.0, 1.0, 0.0)]);
}
