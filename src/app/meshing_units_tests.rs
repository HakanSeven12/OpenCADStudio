//! The mesh settings typed as system variables: the prompt shows a length in
//! the drawing's units and an angle as plain degrees.
//!
//! The settings are shared by the whole process, so these tests only set a
//! value that equals the default.

use crate::app::{Message, OpenCADStudio};
use crate::modules::mesh::var;
use crate::ui::command_line::EntryKind;

/// A new decimal drawing in metres to four places, with angles in grads.
fn metres() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.insertion_units = 6;
    header.linear_unit_format = 2;
    header.linear_unit_precision = 4;
    header.angular_unit_format = 2;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    app
}

/// The command line output written by the command `text`.
fn output_of(app: &mut OpenCADStudio, text: &str) -> String {
    let from = app.command_line.history.len();
    let _ = app.dispatch_command(text);
    app.command_line.history[from..]
        .iter()
        .filter(|entry| matches!(entry.kind, EntryKind::Output))
        .map(|entry| entry.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_faceting_limits_show_a_length_and_plain_degrees() {
    let mut app = metres();
    let prompt = output_of(&mut app, "FACETERDEVSURFACE");
    assert!(prompt.contains("<0.0010>"), "{prompt}");
    let prompt = output_of(&mut app, "SETVAR FACETERDEVNORMAL");
    assert!(prompt.contains("<40.0000>"), "{prompt}");
}

#[test]
fn the_faceting_limits_read_units_and_arithmetic() {
    let mut app = metres();
    // Accepted: nothing is asked again.
    assert_eq!(output_of(&mut app, "FACETERDEVSURFACE 1mm"), "");
    assert!((var("FACETERDEVSURFACE") - 0.001).abs() < 1e-12);
    assert_eq!(output_of(&mut app, "SETVAR FACETERDEVNORMAL =80/2"), "");
    assert_eq!(var("FACETERDEVNORMAL"), 40.0);
    // Refused: the prompt comes back with the value it keeps.
    let prompt = output_of(&mut app, "FACETERDEVNORMAL 1m");
    assert!(prompt.contains("<40.0000>"), "{prompt}");
}
