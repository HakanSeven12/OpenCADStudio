//! `L` / `LAST` where a command asks for one object.

use super::super::*;

/// A command that edits one object takes the last one drawn at its
/// object prompt, and the step after it is the command's options.
#[test]
fn a_single_object_prompt_takes_the_last_object() {
    for (draw, command, next) in [
        ("PLINE 0,0 10,0 10,10 ", "PEDIT", "Width"),
        ("SPLINE 0,0 5,5 10,0 ", "SPLINEDIT", "Refine"),
        ("DIMLINEAR 0,0 10,0 0,5", "DIMTEDIT", "Home"),
    ] {
        for word in ["L", "last"] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            let _ = app.run_command_line("LINE 0,20 10,20 ");
            let _ = app.run_command_line(draw);
            let task = app.dispatch_command(command);
            app.drive_headless_task(task).unwrap();
            let _ = app.feed_active_cmd(word);
            assert!(app.command_line.last_error.is_none(), "{command}: {:?}", app.command_line.last_error);
            let active = app.tabs[app.active_tab].active_cmd.as_ref().expect(command);
            assert!(!active.needs_entity_pick(), "{command} still asks for the object");
            assert!(
                active.options().iter().any(|option| option.label.contains(next)),
                "{command}: {}",
                active.prompt()
            );
        }
    }
}

/// GCSYMMETRIC's symmetry line and the curve of GCCOINCIDENT's Object option
/// take a typed point as a click there.
#[test]
fn constraint_object_prompts_take_a_typed_point() {
    use crate::scene::parametric_constraints::{ConstraintKind, ParametricScope};
    for (draw, command, kind) in [
        (
            ["LINE 5,0 10,0 ", "LINE -12,3 -20,3 ", "LINE 0,20 0,30 "].as_slice(),
            "GCSYMMETRIC 2P 10,0 -12,3 0,22",
            ConstraintKind::Symmetric,
        ),
        (
            ["CIRCLE 0,0 3", "LINE 10,0 20,0 "].as_slice(),
            "GCCOINCIDENT O 3,0 10,0",
            ConstraintKind::PointOnCurve,
        ),
    ] {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in draw {
            let _ = app.run_command_line(line);
        }
        let task = app.run_command_line(command);
        app.drive_headless_task(task).unwrap();
        assert!(app.command_line.last_error.is_none(), "{command}: {:?}", app.command_line.last_error);
        let set = app.tabs[app.active_tab]
            .scene
            .parametric_constraint_set(ParametricScope::ModelSpace)
            .unwrap_or_else(|| panic!("{command} adds no constraint"));
        let kinds: Vec<_> = set.constraints.iter().map(|constraint| constraint.kind).collect();
        assert_eq!(kinds, [kind], "{command}");
    }
}

/// The last object can be a hatch, which is drawn without a wire.
#[test]
fn hatchedit_takes_the_last_hatch() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("CIRCLE 0,0 5");
    let _ = app.run_command_line("-HATCH P SOLID 0,0 ");
    let task = app.dispatch_command("HATCHEDIT");
    app.drive_headless_task(task).unwrap();
    let _ = app.feed_active_cmd("L");
    let active = app.tabs[app.active_tab].active_cmd.as_ref().expect("HATCHEDIT");
    assert!(!active.needs_entity_pick(), "{}", active.prompt());
}

/// MVIEW's Object option takes the circle just drawn on the sheet.
#[test]
fn mview_object_takes_the_last_object() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("TILEMODE 0");
    let _ = app.run_command_line("CIRCLE 50,50 20");
    let viewports = |app: &OpenCADStudio| {
        let entities = app.tabs[app.active_tab].scene.session.document.entities();
        entities.filter(|e| matches!(e, document::EntityType::Viewport(_))).count()
    };
    let before = viewports(&app);
    let task = app.dispatch_command("MVIEW");
    app.drive_headless_task(task).unwrap();
    let _ = app.feed_active_cmd("O");
    let _ = app.feed_active_cmd("L");
    assert!(app.command_line.last_error.is_none(), "{:?}", app.command_line.last_error);
    assert_eq!(viewports(&app), before + 1);
}
