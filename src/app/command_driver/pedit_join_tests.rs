//! PEDIT Join adds to the polyline being edited and returns to the options.

use super::super::*;
use crate::command::StepInput;
use document::EntityType;

/// Starts PEDIT on the polyline at 5,0 and gives it the words one by one; an
/// empty one is Enter.
fn pedit(lines: &[&str], words: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let _ = app.run_command_line(line);
    }
    let target = app.tabs[0].scene.session.document.entities().next().unwrap().common().handle;
    let _ = app.dispatch_command("PEDIT");
    let _ = app.feed_command(StepInput::EntityPick(target, glam::DVec3::new(5.0, 0.0, 0.0)));
    for word in words {
        let _ = match *word {
            "" => app.feed_command(StepInput::Enter),
            word => app.feed_active_cmd(word),
        };
    }
    app
}

fn prompt(app: &OpenCADStudio) -> String {
    app.tabs[0].active_cmd.as_ref().map_or(String::new(), |c| c.prompt())
}

/// Handle, layer, closed and vertex count of every polyline; other objects
/// count as `None`.
fn shapes(app: &OpenCADStudio) -> Vec<Option<(document::Handle, String, bool, usize)>> {
    app.tabs[0]
        .scene
        .session
        .document
        .entities()
        .map(|e| match e {
            EntityType::LwPolyline(p) => {
                Some((p.common.handle, p.common.layer.clone(), p.is_closed, p.vertices.len()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn join_keeps_the_polyline_and_stays_in_the_command() {
    let drawing = ["PLINE 0,0 10,0 ", "LINE 10,0 10,10 ", "LINE 0,0 0,10 ", "LINE 50,0 60,0 "];
    let mut app = pedit(&drawing, &["J", "ALL", ""]);
    assert!(prompt(&app).starts_with("PEDIT"), "{}", prompt(&app));
    let joined = shapes(&app);
    assert_eq!(joined.len(), 2, "the line that meets nothing stays: {joined:?}");
    let (handle, _, closed, vertices) = joined[0].clone().expect("a polyline");
    assert_eq!((closed, vertices), (false, 4));

    // The next option works on the joined polyline.
    let _ = app.feed_active_cmd("C");
    assert_eq!(shapes(&app)[0].as_ref().map(|p| (p.0, p.2)), Some((handle, true)));

    // Undo inside the command takes the steps back one by one.
    let _ = app.feed_active_cmd("U");
    let _ = app.feed_active_cmd("U");
    assert_eq!(shapes(&app).len(), 4);
    assert!(prompt(&app).starts_with("PEDIT"));
}

#[test]
fn join_without_a_neighbour_says_so_and_stays() {
    let app = pedit(&["PLINE 0,0 10,0 ", "LINE 50,0 60,0 "], &["J", "ALL", ""]);
    assert!(prompt(&app).starts_with("PEDIT"));
    assert_eq!(shapes(&app).len(), 2);
    assert!(app.command_line.history.iter().any(|entry| entry.text.contains("0 segments added")));
}
