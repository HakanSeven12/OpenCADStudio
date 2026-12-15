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

/// The current dimension style of the drawing, to change in a test.
fn current_dim_style(app: &mut OpenCADStudio, i: usize) -> &mut document::tables::DimStyle {
    let document = &mut app.tabs[i].scene.session.document;
    let name = document.header.current_dimstyle_name.clone();
    document.dim_styles.get_mut(&name).expect("a current style")
}

/// The values set with SETVAR for the dimensions drawn next.
fn dim_overrides(app: &OpenCADStudio, i: usize) -> Vec<(i16, document::xdata::XDataValue)> {
    app.tabs[i]
        .scene
        .annotation_edits
        .dim_overrides
        .as_ref()
        .map(|(_, values)| values.clone())
        .unwrap_or_default()
}

#[test]
fn a_dimension_size_shows_in_the_drawing_units_and_a_factor_as_a_decimal() {
    let (mut app, i) = architectural();
    let style = current_dim_style(&mut app, i);
    style.dimasz = 18.0;
    style.dimscale = 2.0;
    let prompt = output_of(&mut app, "SETVAR DIMASZ");
    assert!(prompt.contains("DIMASZ <1'-6\">:"), "{prompt}");
    let prompt = output_of(&mut app, "SETVAR DIMSCALE");
    assert!(prompt.contains("DIMSCALE <2.0000>:"), "{prompt}");
    // A value set for the dimensions drawn next shows the same way.
    let _ = output_of(&mut app, "DIMASZ 2'");
    let prompt = output_of(&mut app, "DIMASZ");
    assert!(prompt.contains("DIMASZ <2'-0\">:"), "{prompt}");
}

#[test]
fn a_dimension_size_that_shows_like_the_style_value_is_still_set() {
    use crate::entities::dim_override::DIMASZ;
    use document::xdata::XDataValue;
    let (mut app, i) = architectural();
    // Each of them shows as 0 3/16", and the first two are 0.1800 to four
    // places.
    current_dim_style(&mut app, i).dimasz = 0.18004;
    for typed in [0.18, 0.1875] {
        let _ = output_of(&mut app, &format!("SETVAR DIMASZ {typed}"));
        assert_eq!(dim_overrides(&app, i), [(DIMASZ, XDataValue::Real(typed))]);
    }
    // The value of the style itself clears it.
    let _ = output_of(&mut app, "SETVAR DIMASZ 0.18004");
    assert_eq!(dim_overrides(&app, i), []);
}

#[test]
fn the_jog_angle_is_in_degrees() {
    use crate::entities::dim_override::DIMJOGANG;
    use document::xdata::XDataValue;
    let (mut app, i) = architectural();
    current_dim_style(&mut app, i).dimjogang = 45f64.to_radians();
    let prompt = output_of(&mut app, "SETVAR DIMJOGANG");
    assert!(prompt.contains("DIMJOGANG <45.0000>:"), "{prompt}");
    let _ = output_of(&mut app, "DIMJOGANG 30");
    // The style and its overrides hold radians.
    assert_eq!(
        dim_overrides(&app, i),
        [(DIMJOGANG, XDataValue::Real(30f64.to_radians()))]
    );
    let prompt = output_of(&mut app, "DIMJOGANG");
    assert!(prompt.contains("DIMJOGANG <30.0000>:"), "{prompt}");
    let _ = output_of(&mut app, "DIMJOGANG 45");
    assert_eq!(dim_overrides(&app, i), []);
}
