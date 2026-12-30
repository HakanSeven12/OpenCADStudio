//! Commands whose selection grows with every pick until Enter.

use crate::app::OpenCADStudio;
use document::entities::Dimension;
use document::{EntityType, Handle};

fn app(lines: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        run(&mut app, line);
    }
    run(&mut app, "ZOOM E");
    app
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

/// The model space objects in the order they were made.
fn objects(app: &OpenCADStudio) -> Vec<EntityType> {
    let mut all: Vec<_> = app.tabs[app.active_tab].scene.session.document.entities().cloned().collect();
    all.sort_by_key(|entity| entity.common().handle.value());
    all
}

fn linear(app: &OpenCADStudio) -> Vec<document::entities::DimensionLinear> {
    objects(app)
        .into_iter()
        .filter_map(|entity| match crate::entities::dimension::as_dimension(&entity) {
            Some(Dimension::Linear(d)) => Some(d.clone()),
            _ => None,
        })
        .collect()
}

const DIMENSIONS: [&str; 3] = [
    "DIMLINEAR 0,0 10,0 0,5",
    "DIMLINEAR 20,0 30,0 25,8",
    "DIMLINEAR 40,0 50,0 45,9",
];

#[test]
fn dimspace_spaces_every_dimension_picked_before_enter() {
    for (spacing, wanted) in [("0", [5.0, 5.0, 5.0]), ("7", [5.0, 12.0, 19.0])] {
        let mut app = app(&DIMENSIONS);
        run(&mut app, &format!("DIMSPACE 5,5 25,8 45,9 \"\" {spacing}"));
        let heights: Vec<f64> = linear(&app).iter().map(|d| d.definition_point.y).collect();
        assert_eq!(heights.len(), 3);
        for (height, wanted) in heights.iter().zip(wanted) {
            assert!((height - wanted).abs() < 1e-9, "spacing {spacing}: {heights:?}");
        }
    }
}

#[test]
fn dimedit_edits_every_dimension_picked_before_enter() {
    let mut app = app(&DIMENSIONS);
    run(&mut app, "DIMEDIT O 5,5 25,8 \"\" 60");
    let slants: Vec<f64> = linear(&app).iter().map(|d| d.ext_line_rotation.to_degrees()).collect();
    assert!((slants[0] - 60.0).abs() < 1e-6 && (slants[1] - 60.0).abs() < 1e-6, "{slants:?}");
    assert!(slants[2].abs() < 1e-9, "{slants:?}");
    run(&mut app, "DIMEDIT N Text 5,5 45,9 \"\"");
    let texts: Vec<bool> = linear(&app).iter().map(|d| d.base.user_text.as_deref() == Some("Text")).collect();
    assert_eq!(texts, [true, false, true]);
}

#[test]
fn overkill_compares_every_object_picked_before_enter() {
    let mut app = app(&["LINE 0,0 10,0 ", "LINE 20,0 30,0 ", "LINE 20,0 30,0 "]);
    let i = app.active_tab;
    let handles: Vec<Handle> = objects(&app).iter().map(|entity| entity.common().handle).collect();
    assert_eq!(handles.len(), 3);
    run(&mut app, "-OVERKILL");
    // One click after the other.
    for n in 1..=3 {
        app.tabs[i].scene.select_entity(handles[n - 1], false);
        let _ = app.feed_command(crate::command::StepInput::SelectionComplete(handles[..n].to_vec()));
    }
    let _ = app.feed_command(crate::command::StepInput::Enter);
    assert!(app.tabs[i].active_cmd.is_some(), "Enter ends the selection only");
    let _ = app.feed_command(crate::command::StepInput::Enter);
    assert_eq!(objects(&app).len(), 2, "the doubled line is gone");
}

#[test]
fn ungroup_waits_for_enter_and_takes_every_group() {
    let mut app = app(&[
        "LINE 0,0 10,0 ",
        "LINE 20,0 30,0 ",
        "-GROUP C A \"\" 5,0 \"\"",
        "-GROUP C B \"\" 25,0 \"\"",
    ]);
    let i = app.active_tab;
    let groups = |app: &OpenCADStudio| app.tabs[i].scene.session.groups().count();
    assert_eq!(groups(&app), 2);
    let handles: Vec<Handle> = objects(&app).iter().map(|entity| entity.common().handle).collect();
    app.tabs[i].scene.session.deselect_all();
    run(&mut app, "UNGROUP");
    for n in 1..=2 {
        app.tabs[i].scene.select_entity(handles[n - 1], false);
        let _ = app.feed_command(crate::command::StepInput::SelectionComplete(handles[..n].to_vec()));
        assert_eq!(groups(&app), 2, "nothing goes before Enter");
    }
    let _ = app.feed_command(crate::command::StepInput::Enter);
    assert_eq!(groups(&app), 0);
    assert!(app.tabs[i].active_cmd.is_none());
}

#[test]
fn enter_without_a_pick_still_ends_the_command() {
    for command in ["DIMEDIT H", "UNGROUP", "-OVERKILL", "XEDGES", "POWERDIM UPDATE", "HYPERLINK"] {
        let mut app = app(&["LINE 0,0 10,0 "]);
        let i = app.active_tab;
        for (n, word) in command.split(' ').enumerate() {
            if n == 0 {
                let _ = app.dispatch_command(word);
            } else {
                let _ = app.feed_command(crate::command::StepInput::Text(word.to_string()));
            }
        }
        assert!(app.tabs[i].active_cmd.is_some(), "{command}");
        let _ = app.feed_command(crate::command::StepInput::Enter);
        assert!(app.tabs[i].active_cmd.is_none(), "{command}");
    }
}
