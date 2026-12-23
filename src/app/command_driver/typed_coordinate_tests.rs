//! What a typed coordinate stands for: a point at ELEVATION in the current
//! UCS, or a plain vector where the step asks for a displacement.

use super::super::*;
use document::EntityType;

fn app(lines: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        run(&mut app, line);
    }
    app
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
    assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{line} is still open");
}

/// Starts `command` and gives it the words one by one; an empty one is Enter.
fn steps(app: &mut OpenCADStudio, command: &str, words: &[&str]) {
    let _ = app.dispatch_command(command);
    for word in words {
        let _ = match *word {
            "" => app.feed_command(crate::command::StepInput::Enter),
            word => app.feed_active_cmd(word),
        };
    }
    assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{command} is still open");
}

/// Start points of the lines, rounded, in drawing order.
fn starts(app: &OpenCADStudio) -> Vec<[i64; 3]> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|e| match e {
            EntityType::Line(l) => Some([l.start.x, l.start.y, l.start.z]),
            _ => None,
        })
        .map(|p| p.map(|v| (v * 1000.0).round() as i64))
        .collect()
}

#[test]
fn a_typed_point_without_a_height_lands_at_the_elevation() {
    let mut a = app(&["ELEVATION 5"]);
    for line in ["LINE 1,2 9,9 ", "LINE 1,2,3 9,9 ", "LINE 2<0 9,9 ", "LINE 1,2,0 9,9 "] {
        run(&mut a, line);
    }
    assert_eq!(starts(&a), [[1000, 2000, 5000], [1000, 2000, 3000], [2000, 0, 5000], [1000, 2000, 0]]);
}

#[test]
fn a_relative_point_keeps_the_height_it_starts_from() {
    let mut a = app(&["ELEVATION 5", "LINE 0,0,1 @3,0 "]);
    run(&mut a, "ELEVATION 0");
    let ends: Vec<f64> = a.tabs[a.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|e| match e {
            EntityType::Line(l) => Some(l.end.z),
            _ => None,
        })
        .collect();
    assert_eq!(ends, [1.0]);
}

#[test]
fn the_elevation_is_a_height_above_the_current_ucs() {
    let mut a = app(&["UCS 0,0,20 ", "ELEVATION 5", "LINE 1,2 9,9 ", "LINE *1,2 9,9 "]);
    assert_eq!(starts(&a), [[1000, 2000, 25000], [1000, 2000, 0]]);
    run(&mut a, "UCS W");
}

#[test]
fn a_typed_displacement_does_not_add_the_ucs_origin_or_the_elevation() {
    let ucs = ["LINE 0,0 1,0 ", "UCS 100,0 ", "ELEVATION 7"];
    let mut a = app(&ucs);
    steps(&mut a, "MOVE", &["ALL", "", "D", "5,0"]);
    assert_eq!(starts(&a), [[5000, 0, 0]]);

    let mut a = app(&ucs);
    steps(&mut a, "COPY", &["ALL", "", "D", "5,0"]);
    assert_eq!(starts(&a), [[0, 0, 0], [5000, 0, 0]]);
}

#[test]
fn enter_at_the_second_point_reads_the_first_one_in_the_ucs() {
    let mut a = app(&["LINE 0,0 1,0 ", "UCS 100,0 ", "ELEVATION 7"]);
    steps(&mut a, "MOVE", &["ALL", "", "5,0", ""]);
    assert_eq!(starts(&a), [[5000, 0, 0]]);
    // A height that was typed counts.
    steps(&mut a, "MOVE", &["ALL", "", "0,0,3", ""]);
    assert_eq!(starts(&a), [[5000, 0, 3000]]);
}

#[test]
fn a_displacement_turns_with_the_ucs() {
    let mut a = app(&["LINE 0,0 1,0 ", "UCS Z 90"]);
    steps(&mut a, "MOVE", &["ALL", "", "D", "5,0"]);
    assert_eq!(starts(&a), [[0, 5000, 0]]);
    steps(&mut a, "MOVE", &["ALL", "", "5,0", ""]);
    assert_eq!(starts(&a), [[0, 10000, 0]]);
}

#[test]
fn without_a_ucs_the_first_point_is_the_displacement_as_before() {
    let mut a = app(&["LINE 0,0 1,0 "]);
    steps(&mut a, "MOVE", &["ALL", "", "5,2", ""]);
    assert_eq!(starts(&a), [[5000, 2000, 0]]);
    steps(&mut a, "MOVE", &["ALL", "", "D", "1,1"]);
    assert_eq!(starts(&a), [[6000, 3000, 0]]);
}
