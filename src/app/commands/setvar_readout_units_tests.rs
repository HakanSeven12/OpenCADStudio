//! SETVAR shows a real in the drawing's units: a length in LUNITS and LUPREC,
//! any other real with every place of LUPREC. The prompt for a new value and
//! the line written after a change both do.

use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::EntryKind;

/// A new drawing in architectural units to 1/16" (LUNITS 4, LUPREC 4), with
/// this thread's unit context read from it.
fn architectural() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.linear_unit_format = 4;
    header.linear_unit_precision = 4;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    (app, i)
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
fn a_length_in_the_header_shows_in_the_drawing_units() {
    let (mut app, i) = architectural();
    app.tabs[i].scene.session.document.header.text_height = 18.0;
    let prompt = output_of(&mut app, "SETVAR TEXTSIZE");
    assert!(
        prompt.contains("Enter new value for TEXTSIZE <1'-6\">:"),
        "{prompt}"
    );
    let changed = output_of(&mut app, "SETVAR TEXTSIZE 2'");
    assert!(changed.contains("TEXTSIZE = 2'-0\""), "{changed}");
    assert_eq!(app.tabs[i].scene.session.document.header.text_height, 24.0);
}

#[test]
fn a_real_in_the_header_that_is_not_a_length_shows_every_place() {
    let (mut app, _) = architectural();
    let prompt = output_of(&mut app, "SETVAR LTSCALE");
    assert!(
        prompt.contains("Enter new value for LTSCALE <1.0000>:"),
        "{prompt}"
    );
    let changed = output_of(&mut app, "SETVAR LTSCALE 1.5");
    assert!(changed.contains("LTSCALE = 1.5000"), "{changed}");
}

#[test]
fn the_lengths_kept_outside_the_header_read_and_show_units() {
    let (mut app, i) = architectural();
    let changed = output_of(&mut app, "SETVAR SKETCHINC 1'");
    assert!(changed.contains("SKETCHINC = 1'-0\""), "{changed}");
    assert_eq!(
        app.tabs[i].scene.session.document.header.sketch_increment,
        12.0
    );
    let changed = output_of(&mut app, "SETVAR COMPARETOLERANCE 1/2\"");
    assert!(changed.contains("COMPARETOLERANCE = 0 1/2\""), "{changed}");
    assert_eq!(app.theme.model_space.compare_tolerance, 0.5);
    app.prefs.hatch_gap_tolerance = 18.0;
    let prompt = output_of(&mut app, "SETVAR HPGAPTOL");
    assert!(
        prompt.contains("Enter new value for HPGAPTOL <1'-6\">:"),
        "{prompt}"
    );
}

#[test]
fn the_factors_kept_outside_the_header_show_every_place() {
    let (mut app, _) = architectural();
    let changed = output_of(&mut app, "SETVAR CMLSCALE 2");
    assert!(changed.contains("CMLSCALE = 2.0000"), "{changed}");
    let changed = output_of(&mut app, "SETVAR SKTOLERANCE 0.25");
    assert!(changed.contains("SKTOLERANCE = 0.2500"), "{changed}");
}
