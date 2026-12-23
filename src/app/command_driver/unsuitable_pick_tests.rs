//! A command that asks for one kind of object says why another one is refused.

use super::super::*;
use document::EntityType;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("POINT 5,0");
    let i = app.active_tab;
    if app.tabs[i].active_cmd.is_some() {
        let _ = app.feed_command(StepInput::Escape);
    }
    app
}

#[test]
fn an_unsuitable_object_is_refused_with_a_reason() {
    let mut silent = Vec::new();
    for words in [
        "PEDIT",
        "SPLINEDIT",
        "LENGTHEN",
        "LENGTHEN DE 5",
        "LENGTHEN DY",
        "DIVIDE",
        "MEASURE",
        "FILLET",
        "FILLET P",
        "BLEND",
        "EXTRIM",
        "DIMRADIUS",
        "DIMDIAMETER",
        "DIMJOGGED",
        "DIMARC",
        "DIMBASELINE",
        "DIMCONTINUE",
        "DIMANGULAR",
        "OFFSET 2",
        "BREAK",
        "BREAKATPOINT",
        "TRIM",
        "EXTEND",
        "SHELL",
        "DDEDIT",
    ] {
        let mut app = app();
        let i = app.active_tab;
        let point = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find(|e| matches!(e, EntityType::Point(_)))
            .map(|e| e.common().handle)
            .expect("the point");
        let mut words = words.split(' ');
        let command = words.next().unwrap();
        let task = app.dispatch_command(command);
        app.drive_headless_task(task).unwrap();
        for word in words {
            let _ = app.feed_active_cmd(word);
        }
        let prompt = |app: &OpenCADStudio| {
            app.tabs[i].active_cmd.as_ref().map(|c| c.prompt()).unwrap_or_default()
        };
        let before = (prompt(&app), app.command_line.error_revision);
        assert!(!before.0.is_empty(), "{command} is not open");
        let _ = app.feed_command(StepInput::EntityPick(point, glam::DVec3::new(5.0, 0.0, 0.0)));
        assert_eq!(prompt(&app), before.0, "{command} asks again");
        if app.command_line.error_revision == before.1 {
            silent.push(before.0);
        }
    }
    assert!(silent.is_empty(), "nothing said by {silent:#?}");
}

/// Draws `lines`, starts `command` with the first `preselected` objects
/// selected, feeds `words` and picks the objects `picks`: what was said.
fn refusal(lines: &[&str], preselected: usize, command: &str, words: &[&str], picks: &[usize]) -> String {
    let mut app = app();
    let i = app.active_tab;
    for line in lines {
        let task = app.run_command_line(line);
        app.drive_headless_task(task).unwrap();
    }
    let drawn: Vec<_> = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter(|e| !matches!(e, EntityType::Point(_)))
        .map(|e| e.common().handle)
        .collect();
    app.tabs[i].scene.session.deselect_all();
    for handle in &drawn[..preselected] {
        app.tabs[i].scene.select_entity(*handle, false);
    }
    let task = app.dispatch_command(command);
    app.drive_headless_task(task).unwrap();
    for word in words {
        let _ = app.feed_active_cmd(word);
    }
    for pick in picks {
        let at = glam::DVec3::new(3.0, 0.0, 0.0);
        let _ = app.feed_command(StepInput::EntityPick(drawn[*pick], at));
    }
    assert!(app.tabs[i].active_cmd.is_some(), "{command} stays open");
    app.command_line.history_plain_text()
}

#[test]
fn a_pick_that_leads_nowhere_says_why() {
    let line = "LINE 0,0 10,0 \"\"";
    let other = "LINE 0,20 10,20 \"\"";
    let circle = "CIRCLE 3,0 2";
    let far = "CIRCLE 30,0 2";
    for (history, reason) in [
        (refusal(&[line, other], 0, "EXTEND", &[], &[0]), "The object meets nothing to extend to."),
        (refusal(&[circle, far], 0, "TRIM", &[], &[0]), "Nothing crosses the object there."),
        (refusal(&[line, other], 0, "DIMANGULAR", &[], &[0, 1]), "The two lines are parallel."),
        (refusal(&[circle, far], 1, "REVOLVE", &["O"], &[1]), "Select a line, a ray or a construction line."),
    ] {
        assert!(history.contains(reason), "{reason}: {history}");
    }
}

/// A pick refused only after the last prompt loses the answers given since.
#[test]
fn a_pick_the_command_cannot_use_is_refused_at_the_pick() {
    let line = "LINE 0,0 10,0 \"\"";
    let circle = "CIRCLE 3,0 2";
    let text = "-TEXT 3,0 1 0 A";
    let boxes = ["BOX 0,0 10,10 5", "BOX 20,0 30,10 5"];
    let curve = "The object is not a curve that can define a mesh.";
    let edge = "Select a 3D solid or surface edge.";
    let surface = "Select a surface or a 3D solid.";
    for (history, reason) in [
        (refusal(&[text], 0, "REVSURF", &[], &[0]), curve),
        (refusal(&[line, circle], 0, "REVSURF", &[], &[0, 1]), "The axis must be a line or an open polyline."),
        (refusal(&[text], 0, "RULESURF", &[], &[0]), curve),
        (refusal(&[line, circle], 0, "TABSURF", &[], &[0, 1]), "The direction vector must be a line or an open polyline."),
        (refusal(&[circle], 0, "EDGESURF", &[], &[0]), "Each edge must be an open curve."),
        (refusal(&[line], 0, "SURFBLEND", &[], &[0]), edge),
        (refusal(&[line], 0, "SURFEXTEND", &[], &[0]), edge),
        (refusal(&[line], 0, "SURFFILLET", &[], &[0]), surface),
        (refusal(&[line], 0, "CVADD", &[], &[0]), surface),
        (refusal(&[line], 0, "OFFSETEDGE", &[], &[0]), surface),
        (refusal(&[line], 0, "IMPRINT", &[], &[0]), "Select a 3D solid."),
        (refusal(&[line], 0, "SOLIDEDIT", &["F", "D"], &[0]), "Select a 3D solid."),
        (refusal(&boxes, 0, "SOLIDEDIT", &["F", "D"], &[0, 1]), "Select a face of the same solid."),
        (refusal(&[line], 0, "FILLETEDGE", &[], &[0]), edge),
        (refusal(&boxes, 0, "FILLETEDGE", &[], &[0, 1]), "Select an edge of the same solid."),
        (refusal(&[line], 0, "DIMCENTER", &[], &[0]), "Select an arc or a circle."),
        (refusal(&[circle], 0, "ARRAYEDIT", &[], &[0]), "the selected object is not an associative array."),
    ] {
        assert!(history.contains(reason), "{reason}: {history}");
    }
}

/// The objects these steps are for are still taken.
#[test]
fn a_pick_the_command_can_use_is_taken() {
    let curves = ["LINE 0,0 10,0 \"\"", "LINE 0,20 10,20 \"\""];
    let boxes = ["BOX 0,0 10,10 5", "BOX 20,0 30,10 5"];
    for history in [
        refusal(&curves, 0, "REVSURF", &[], &[0, 1]),
        refusal(&curves, 0, "TABSURF", &[], &[0]),
        refusal(&boxes, 0, "SURFFILLET", &[], &[0, 1]),
        refusal(&boxes, 0, "OFFSETEDGE", &[], &[0]),
        refusal(&boxes, 0, "FILLETEDGE", &[], &[0]),
        refusal(&boxes, 0, "SOLIDEDIT", &["F", "D"], &[0]),
    ] {
        for refused in ["The object is not", "must be", "Select a surface or", "Select a 3D solid.", "Select a 3D solid or", "of the same solid."] {
            assert!(!history.contains(refused), "{refused}: {history}");
        }
    }
}
