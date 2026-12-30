//! Words and coordinates typed at a prompt that asks for an object reach the
//! object, also when the step's own text reader takes every word.

use super::super::*;
use crate::ui::command_line::CommandLineMsg;
use document::EntityType;

fn app(lines: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let _ = app.run_command_line(line);
        assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{line} is still open");
    }
    app
}

/// Types `text` on the command line and presses Enter.
fn enter(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn prompt(app: &OpenCADStudio) -> String {
    app.tabs[app.active_tab].active_cmd.as_ref().map_or(String::new(), |c| c.prompt())
}

fn lines(app: &OpenCADStudio) -> Vec<f64> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|e| match e {
            EntityType::Line(l) => Some((l.end.x - l.start.x).hypot(l.end.y - l.start.y)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_coordinate_picks_the_line_lengthen_asks_for() {
    // As a script line.
    let mut a = app(&["LINE 0,0 10,0 "]);
    let _ = a.run_command_line("LENGTHEN DE 5 9,0 ");
    assert_eq!(lines(&a), [15.0]);
    // Typed word by word on the command line.
    let mut b = app(&["LINE 0,0 10,0 "]);
    for word in ["LENGTHEN", "DE", "5", "9,0", ""] {
        enter(&mut b, word);
    }
    assert_eq!(lines(&b), [15.0]);
}

/// The height of a sloping line at the place meant is not known to whoever
/// types a coordinate in plan.
#[test]
fn a_coordinate_in_plan_picks_a_sloping_line() {
    let mut a = app(&["LINE 0,0,0 10,0,10 "]);
    let _ = a.run_command_line("DIVIDE 5,0 4 ");
    let points = |a: &OpenCADStudio| {
        a.tabs[a.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, EntityType::Point(_)))
            .count()
    };
    assert_eq!(points(&a), 3);
    // Beside it nothing is found.
    let mut a = app(&["LINE 0,0,0 10,0,10 "]);
    let _ = a.dispatch_command("DIVIDE");
    let asked = prompt(&a);
    let _ = a.feed_active_cmd("5,3");
    assert_eq!(prompt(&a), asked);
    // A line that stands upright is a point in plan.
    let mut a = app(&["LINE 2,2,5 2,2,15 "]);
    let _ = a.run_command_line("DIVIDE 2,2 2 ");
    assert_eq!(points(&a), 1);
}

#[test]
fn a_coordinate_picks_the_spline_and_the_polyline() {
    for (draw, command) in [
        ("SPLINE 0,0 5,5 10,0 ", "SPLINEDIT"),
        ("PLINE 0,0 10,0 10,10 ", "PEDIT"),
    ] {
        let mut a = app(&[draw]);
        let _ = a.dispatch_command(command);
        let asked = prompt(&a);
        assert!(!asked.is_empty());
        let _ = a.feed_active_cmd("0,0");
        assert_ne!(prompt(&a), asked, "{command} still asks for the object");
    }
}

#[test]
fn all_reaches_a_command_whose_reader_takes_every_word() {
    let mut a = app(&["LINE 0,0 10,0 ", "LINE 0,0 10,0 "]);
    let _ = a.dispatch_command("-OVERKILL");
    for word in ["ALL", "", ""] {
        let _ = a.feed_active_cmd(word);
    }
    assert_eq!(lines(&a), [10.0]);
}

/// Ctrl+A at "Select objects:" answers the command, which goes on (#6372).
#[test]
fn ctrl_a_adds_every_object_to_the_running_commands_selection() {
    use crate::ui::messages::SelectionEditMsg;
    let mut a = app(&["LINE 0,0 10,0 ", "LINE 0,5 20,5 "]);
    let _ = a.dispatch_command("ERASE");
    let _ = a.update(crate::app::Message::SelectionEdit(SelectionEditMsg::SelectAllShortcut));
    assert!(a.tabs[a.active_tab].active_cmd.is_some());
    assert_eq!(lines(&a).len(), 2);
    let _ = a.feed_active_cmd("");
    assert!(lines(&a).is_empty());
}

#[test]
fn a_coordinate_on_a_dimension_picks_it() {
    for at in ["2,3", "5,3"] {
        let mut a = app(&["DIMLINEAR 0,0 10,0 5,3"]);
        let _ = a.dispatch_command("DIMTEDIT");
        let asked = prompt(&a);
        let _ = a.feed_active_cmd(at);
        assert_ne!(prompt(&a), asked, "DIMTEDIT still asks at {at}");
    }
    // Beside it nothing is found.
    let mut a = app(&["DIMLINEAR 0,0 10,0 5,3"]);
    let _ = a.dispatch_command("DIMTEDIT");
    let asked = prompt(&a);
    let _ = a.feed_active_cmd("2,40");
    assert_eq!(prompt(&a), asked);
}

#[test]
fn a_point_sent_to_an_object_prompt_picks_the_object() {
    let mut a = app(&["LINE 0,0 10,0 "]);
    let mut reply = serde_json::Value::Null;
    for (id, mut request) in [
        serde_json::json!({"op":"start","cmd":"LENGTHEN"}),
        serde_json::json!({"op":"input","kind":"token","text":"DE"}),
        serde_json::json!({"op":"input","kind":"token","text":"5"}),
        serde_json::json!({"op":"input","kind":"point","point":[9.0,0.0,0.0]}),
    ]
    .into_iter()
    .enumerate()
    {
        let state = a.control_state();
        request["protocol"] = 1.into();
        request["client_id"] = "t".into();
        request["request_id"] = format!("r{id}").into();
        request["document_id"] = state["document_id"].clone();
        request["revision"] = state["revision"].clone();
        let (answer, task) = a.control_request(request);
        let _ = a.drive_headless_task(task);
        reply = answer;
    }
    assert_eq!(lines(&a), [15.0], "{reply}");
}

/// LAYMRG lists Name; on the command line N asked for a named selection set.
#[test]
fn a_steps_own_option_wins_over_a_selection_word() {
    let mut a = app(&["LINE 0,0 10,0 "]);
    let _ = a.dispatch_command("LAYMRG");
    enter(&mut a, "N");
    assert_eq!(prompt(&a), "Enter layer name:");
    assert!(!a.selection_ui.selection_named_set_pending);
}

/// The selection words a prompt lists as buttons still select.
#[test]
fn the_listed_selection_words_select() {
    for word in ["ALL", "L", "All", "Last"] {
        let mut a = app(&["LINE 0,0 10,0 "]);
        let _ = a.dispatch_command("ERASE");
        enter(&mut a, word);
        enter(&mut a, "");
        assert_eq!(lines(&a), [0.0; 0], "{word}");
    }
}

/// A word the prompt does not know is refused aloud, also in a script.
#[test]
fn an_unknown_word_at_an_object_prompt_is_refused() {
    let mut a = app(&["LINE 0,0 10,0 "]);
    let _ = a.dispatch_command("LENGTHEN");
    for word in ["XYZ", "FFFFF"] {
        let before = a.command_line.history.len();
        let _ = a.feed_active_cmd(word);
        assert!(a.command_line.history.len() > before, "{word}");
        assert!(a.tabs[a.active_tab].active_cmd.is_some(), "{word}");
    }
    assert_eq!(lines(&a), [10.0]);
}

/// In an upright UCS the lines of a corner lie above one another in plan: the
/// typed height tells which one is meant.
#[test]
fn the_typed_height_picks_between_lines_of_an_upright_ucs() {
    let mut a = app(&["UCS 100,50,0 ", "UCS X 90", "LINE 0,0 10,0 ", "LINE 10,0 10,10 "]);
    let _ = a.run_command_line("FILLET R 2 5,0 10,5");
    assert!(a.tabs[a.active_tab].active_cmd.is_none(), "{}", prompt(&a));
    let entities = a.tabs[a.active_tab].scene.session.document.entities().count();
    assert_eq!(entities, 3);
}

/// A circle that stands upright is found on its rim, not above or below it.
#[test]
fn a_coordinate_finds_an_upright_circle() {
    let setup = ["UCS 100,50,0 ", "UCS X 90", "CIRCLE 0,0 5"];
    let dimensions = |at: &str| {
        let mut a = app(&setup);
        let _ = a.run_command_line(&format!("DIMRADIUS {at} 8,8"));
        a.tabs[a.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, EntityType::Dimension(_)))
            .count()
    };
    assert_eq!(dimensions("0,5"), 1);
    assert_eq!(dimensions("0,3"), 0);
}

/// An ellipse that stands upright is found on its rim: a point on it does not
/// take the line that hangs below, nor does the ellipse answer for its inside.
#[test]
fn a_coordinate_finds_an_upright_ellipse() {
    let setup = ["UCS 100,50,0 ", "UCS X 90", "ELLIPSE C 0,0 20,0 10", "LINE -30,5 30,5 "];
    let left = |at: &str| {
        let mut a = app(&setup);
        let _ = a.run_command_line(&format!("ERASE {at} "));
        let mut left: Vec<&str> = a.tabs[a.active_tab]
            .scene
            .session
            .document
            .entities()
            .map(|e| if matches!(e, EntityType::Line(_)) { "line" } else { "ellipse" })
            .collect();
        left.sort_unstable();
        left
    };
    assert_eq!(left("0,10"), ["line"]);
    assert_eq!(left("20,0"), ["line"]);
    assert_eq!(left("0,5"), ["ellipse"]);
    assert_eq!(left("0,-5"), ["ellipse", "line"]);
}

/// On a layout sheet a typed point finds the sheet's own objects, and leaves
/// an object of model space at the same coordinates alone.
#[test]
fn a_typed_point_on_a_sheet_finds_the_object_of_the_sheet() {
    let mut a = app(&["LINE 0,0 10,0 ", "LAYOUT S Layout1", "LINE 0,0 10,0 "]);
    let line = |a: &OpenCADStudio, space: document::Handle| {
        a.tabs[a.active_tab]
            .scene
            .session
            .document
            .entities()
            .find_map(|entity| match entity {
                document::EntityType::Line(line) if line.common.owner_handle == space => {
                    Some(line.end.x)
                }
                _ => None,
            })
            .unwrap()
    };
    let sheet = a.tabs[a.active_tab].edited_space();
    let model = a.tabs[a.active_tab].scene.model_space_block_handle();
    assert_ne!(sheet, model);
    let _ = a.run_command_line("LENGTHEN DE 5 9,0 ");
    assert_eq!((line(&a, sheet), line(&a, model)), (15.0, 10.0));
}

/// At "Select objects" a coordinate selects the object there or opens the
/// selection window, also from a script and in a command whose text reader
/// takes every word.
#[test]
fn a_coordinate_selects_where_objects_are_gathered() {
    for command in ["AREA", "CHPROP", "3DMIRROR", "QDIM", "XDATA"] {
        for corners in [&["5,0"][..], &["-6,-6", "6,6"][..]] {
            let mut a = app(&["CIRCLE 0,0 5"]);
            let _ = a.run_command_line("ZOOM E");
            let task = a.dispatch_command(command);
            a.drive_headless_task(task).unwrap();
            if command == "AREA" {
                enter(&mut a, "O");
            }
            for corner in corners {
                let _ = a.feed_active_cmd(corner);
            }
            let selected = a.tabs[a.active_tab].scene.selected_entities().len();
            assert_eq!(selected, 1, "{command} {corners:?}: {}", prompt(&a));
        }
    }
}
