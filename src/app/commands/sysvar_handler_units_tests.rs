//! The variables with handlers of their own show their value in the drawing's
//! units: a length in LUNITS and LUPREC, a scale or other real with every
//! place of LUPREC. The lengths read a typed value with units.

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

/// The command line output written by the command `text`, without the
/// marks that a translated prompt puts around each value.
fn output_of(app: &mut OpenCADStudio, text: &str) -> String {
    let from = app.command_line.history.len();
    let _ = app.dispatch_command(text);
    app.command_line.history[from..]
        .iter()
        .filter(|entry| matches!(entry.kind, EntryKind::Output))
        .map(|entry| entry.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
        .replace(['\u{2068}', '\u{2069}'], "")
}

/// A value the drawing keeps as text, read as a number.
fn drawing_number(app: &OpenCADStudio, i: usize, name: &str) -> Option<f64> {
    crate::io::drawing_variable(&app.tabs[i].scene.session.document, name)
        .and_then(|value| value.trim().parse().ok())
}

#[test]
fn the_polyline_width_and_the_donut_diameters_show_in_the_drawing_units() {
    let (mut app, _) = architectural();
    let changed = output_of(&mut app, "SETVAR PLINEWID 1'6\"");
    assert!(changed.contains("PLINEWID = 1'-6\""), "{changed}");
    let prompt = output_of(&mut app, "SETVAR PLINEWID");
    assert!(prompt.contains("<1'-6\">"), "{prompt}");
    let changed = output_of(&mut app, "SETVAR DONUTID 2'");
    assert!(changed.contains("DONUTID = 2'-0\""), "{changed}");
    let prompt = output_of(&mut app, "SETVAR DONUTID");
    assert!(prompt.contains("<2'-0\">"), "{prompt}");
    let _ = output_of(&mut app, "SETVAR DONUTOD 3'");
    let prompt = output_of(&mut app, "SETVAR DONUTOD");
    assert!(prompt.contains("<3'-0\">"), "{prompt}");
}

#[test]
fn the_centre_line_extension_and_scale_show_in_the_drawing_units() {
    let (mut app, _) = architectural();
    let _ = output_of(&mut app, "SETVAR CENTEREXE 1'");
    let prompt = output_of(&mut app, "SETVAR CENTEREXE");
    assert!(prompt.contains("<1'-0\">"), "{prompt}");
    let _ = output_of(&mut app, "SETVAR CENTERLTSCALE 2");
    let prompt = output_of(&mut app, "SETVAR CENTERLTSCALE");
    assert!(prompt.contains("<2.0000>"), "{prompt}");
}

#[test]
fn the_revision_cloud_arc_length_reads_and_shows_units() {
    let (mut app, i) = architectural();
    let _ = output_of(&mut app, "SETVAR REVCLOUDAPPROXARCLEN 1'");
    let length = drawing_number(&app, i, crate::entities::revcloud::ARC_LENGTH_VARIABLE);
    assert_eq!(length, Some(12.0));
    let prompt = output_of(&mut app, "SETVAR REVCLOUDAPPROXARCLEN");
    assert!(prompt.contains("<1'-0\">"), "{prompt}");
    // A point still starts a length between two points; its comma is not
    // a decimal comma.
    let _ = output_of(&mut app, "SETVAR REVCLOUDAPPROXARCLEN 1,2");
    let pending = app.pending.pending_setvar.clone().unwrap_or_default();
    assert!(pending.starts_with("REVCLOUDAPPROXARCLEN@"), "{pending}");
}

#[test]
fn the_ole_scale_takes_arithmetic_and_shows_every_place() {
    let (mut app, i) = architectural();
    let _ = output_of(&mut app, "MSOLESCALE =1/2");
    assert_eq!(drawing_number(&app, i, "MSOLESCALE"), Some(0.5));
    let prompt = output_of(&mut app, "MSOLESCALE");
    assert!(prompt.contains("<0.5000>"), "{prompt}");
}

#[test]
fn a_user_real_shows_every_place() {
    let (mut app, _) = architectural();
    let _ = output_of(&mut app, "SETVAR USERR1 =1/4");
    let prompt = output_of(&mut app, "SETVAR USERR1");
    assert!(prompt.contains("<0.2500>"), "{prompt}");
}
