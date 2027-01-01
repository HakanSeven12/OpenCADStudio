use super::*;
use document::types::{Color, LineWeight};

/// Run `command` on two red, heavy lines of layer SOURCE while the current
/// properties are ByLayer on layer OTHER, and check the object it adds.
fn new_object_looks_like_the_lines(command: &str, options: &[&str]) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in ["-LAYER Make SOURCE \"\"", "LINE 0,0 40,0", "LINE 50,10 50,60"] {
        let _ = app.run_command_line(line);
    }
    let i = app.active_tab;
    let handles: Vec<Handle> = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .map(|entity| entity.common().handle)
        .collect();
    assert_eq!(handles.len(), 2);
    for &handle in &handles {
        let entity = app.tabs[i]
            .scene
            .session
            .document
            .get_entity_mut(handle)
            .unwrap();
        entity.common_mut().color = Color::Index(1);
        entity.common_mut().line_weight = LineWeight::from_value(50);
    }
    let _ = app.run_command_line("-LAYER Make OTHER \"\"");

    let task = app.dispatch_command(command);
    app.drive_headless_task(task).unwrap();
    for option in options {
        let _ = app.feed_active_cmd(option);
    }
    for (handle, point) in [
        (handles[0], glam::DVec3::new(35.0, 0.0, 0.0)),
        (handles[1], glam::DVec3::new(50.0, 15.0, 0.0)),
    ] {
        let _ = app.feed_command(crate::command::StepInput::EntityPick(handle, point));
    }

    let added: Vec<_> = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter(|entity| !handles.contains(&entity.common().handle))
        .map(|entity| {
            let common = entity.common();
            (common.layer.clone(), common.color, common.line_weight)
        })
        .collect();
    assert_eq!(
        added,
        [(
            "SOURCE".to_string(),
            Color::Index(1),
            LineWeight::from_value(50)
        )],
        "{command}"
    );
}

#[test]
fn a_no_trim_fillet_arc_looks_like_its_line() {
    new_object_looks_like_the_lines("FILLET", &["R", "5", "T", "N"]);
}

#[test]
fn a_no_trim_chamfer_line_looks_like_its_line() {
    new_object_looks_like_the_lines("CHAMFER", &["D", "5", "5", "T", "N"]);
}

#[test]
fn a_blend_spline_looks_like_its_first_curve() {
    new_object_looks_like_the_lines("BLEND", &[]);
}
