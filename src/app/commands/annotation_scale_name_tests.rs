//! ANNOSCALE and CANNOSCALE take a scale by its name, also an architectural
//! one with spaces in it, and a ratio takes the listed scale of that size. A
//! second scale of the same size would hide the annotation that has the first.

use crate::app::OpenCADStudio;

const HALF_INCH: &str = "1/2\" = 1'-0\"";

/// A new drawing in `units` (INSUNITS) with the scale list of these units.
fn drawing(units: i16) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.session.document.header.insertion_units = units;
    let imperial = units == 1;
    scene.reset_scale_list_to(&[], !imperial, imperial);
    app
}

fn current(app: &OpenCADStudio) -> String {
    app.tabs[app.active_tab].scene.working_annotation_scale().0
}

fn listed(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].scene.scale_list().len()
}

/// Run `line` and expect the scale `name`, with no new scale in the list.
fn takes_listed(units: i16, line: &str, name: &str) {
    let mut app = drawing(units);
    let before = listed(&app);
    let _ = app.run_command_line(line);
    let error = app.command_line.last_error.clone();
    assert_eq!(current(&app), name, "{line}: {error:?}");
    assert_eq!(listed(&app), before, "{line} adds no scale");
}

#[test]
fn annoscale_takes_an_architectural_scale_by_its_name() {
    takes_listed(1, "ANNOSCALE 1/2\" = 1'-0\"", HALF_INCH);
}

#[test]
fn cannoscale_takes_an_architectural_scale_by_its_name() {
    takes_listed(1, "CANNOSCALE 1/2\" = 1'-0\"", HALF_INCH);
    takes_listed(1, "SETVAR CANNOSCALE 1/2\" = 1'-0\"", HALF_INCH);
}

#[test]
fn spaces_in_the_name_of_a_scale_do_not_matter() {
    for command in ["ANNOSCALE", "CANNOSCALE"] {
        takes_listed(1, &format!("{command} 1 1/2\"=1'-0\""), "1-1/2\" = 1'-0\"");
        takes_listed(1, &format!("{command} 1/2\"=1'-0\""), HALF_INCH);
        takes_listed(1, &format!("{command} 1-1/2\"=1'-0\""), "1-1/2\" = 1'-0\"");
    }
}

#[test]
fn a_ratio_takes_the_listed_scale_of_the_same_size() {
    takes_listed(1, "ANNOSCALE 1:24", HALF_INCH);
    takes_listed(1, "CANNOSCALE 1:24", HALF_INCH);
}

#[test]
fn a_metric_scale_is_still_found_by_its_name() {
    takes_listed(4, "ANNOSCALE 1:50", "1:50");
    takes_listed(6, "CANNOSCALE 1:50", "1:50");
}

/// A scale that the list lacks joins it, as before.
#[test]
fn a_new_scale_joins_the_list() {
    for (units, text, factor) in [
        (4, "1:33", 1.0 / 33.0),
        (1, "1:33", 1.0 / 33.0),
        (1, "5/8\" = 1'-0\"", 0.625 / 12.0),
    ] {
        let mut app = drawing(units);
        let before = listed(&app);
        let _ = app.run_command_line(&format!("ANNOSCALE {text}"));
        let (name, value) = app.tabs[app.active_tab].scene.working_annotation_scale();
        assert_eq!(name, text);
        assert!((value - factor).abs() < 1.0e-9, "{text}: {value}");
        assert_eq!(listed(&app), before + 1, "{text}");
    }
}

#[test]
fn text_that_is_no_scale_is_refused() {
    let mut app = drawing(1);
    let before = current(&app);
    let _ = app.run_command_line("ANNOSCALE half an inch");
    assert!(app.command_line.last_error.is_some());
    assert_eq!(current(&app), before);
}

/// Type `command`, then answer its prompt with `answer`.
fn answer_prompt(app: &mut OpenCADStudio, command: &str, answer: &str) {
    for line in [command, answer] {
        app.command_line.input = line.into();
        let _ = app.on_command_submit();
    }
}

#[test]
fn the_prompts_take_a_name_with_spaces() {
    for command in ["ANNOSCALE", "CANNOSCALE"] {
        let mut app = drawing(1);
        answer_prompt(&mut app, command, HALF_INCH);
        let error = app.command_line.last_error.clone();
        assert_eq!(current(&app), HALF_INCH, "{command}: {error:?}");
    }
}

/// CANNOSCALE takes one value, as any variable does. What follows it on the
/// line is the next command.
#[test]
fn the_words_after_the_value_of_cannoscale_are_the_next_command() {
    let mut app = drawing(4);
    let _ = app.run_command_line("CANNOSCALE 1:50 LTSCALE 3");
    assert_eq!(current(&app), "1:50");
    let header = &app.tabs[app.active_tab].scene.session.document.header;
    assert_eq!(header.linetype_scale, 3.0);
}

/// In a centimetre drawing a 1:7 of the user has the size that a sheet scale
/// of 1:70 has there. It is still another scale. (The list has neither.)
#[test]
fn a_ratio_does_not_take_a_scale_of_another_ratio() {
    let mut app = drawing(5);
    let _ = app.run_command_line("ANNOSCALE 1:7");
    assert_eq!(current(&app), "1:7");
    let _ = app.run_command_line("ANNOSCALE 1:70");
    assert_eq!(current(&app), "1:70");
}
