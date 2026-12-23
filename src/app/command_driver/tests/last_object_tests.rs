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

/// The hatch and its values after HATCHEDIT got `line` on a rectangle filled
/// with ANSI31 at scale 3 and 30 degrees.
fn hatch_after(line: &str) -> (OpenCADStudio, document::entities::Hatch) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("RECTANG 0,0 10,10");
    let _ = app.run_command_line("-HATCH P ANSI31 3 30 5,5 \"\"");
    let _ = app.run_command_line(line);
    let hatch = app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .find_map(|e| match e {
            document::EntityType::Hatch(h) => Some((**h).clone()),
            _ => None,
        })
        .expect("a hatch");
    (app, hatch)
}

/// Editing one thing on a hatch picked by a typed answer leaves its pattern,
/// scale and angle alone.
#[test]
fn hatchedit_keeps_the_values_of_a_typed_pick() {
    for pick in ["L", "LAST"] {
        let (app, hatch) = hatch_after(&format!("HATCHEDIT {pick} S O"));
        let said = app.command_line.history_plain_text();
        assert_eq!(hatch.style, document::entities::HatchStyleType::Outer, "{said}");
        assert_eq!(hatch.pattern.name, "ANSI31", "{said}");
        assert!((hatch.pattern_scale - 3.0).abs() < 1e-6, "{said}");
        assert!((hatch.pattern_angle.to_degrees() - 30.0).abs() < 1e-3, "{said}");
    }
}

/// A typed point inside a solid fill, or on a stroke of a pattern, picks it.
#[test]
fn hatchedit_takes_a_typed_point_on_the_fill() {
    // A stroke of ANSI31 turned to 75 degrees runs through the origin.
    let on_stroke = 5.0 / 75.0_f64.to_radians().tan();
    let (app, hatch) = hatch_after(&format!("HATCHEDIT {on_stroke},5 CO 3"));
    let said = app.command_line.history_plain_text();
    assert_eq!(hatch.common.color, document::types::Color::Index(3), "{said}");

    let (app, hatch) = hatch_after("HATCHEDIT 20,20 CO 3");
    let said = app.command_line.history_plain_text();
    assert_eq!(hatch.common.color, document::types::Color::ByLayer, "{said}");
}

/// An option word before the hatch is picked is refused and changes nothing.
#[test]
fn hatchedit_takes_no_option_before_the_hatch() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let task = app.dispatch_command("HATCHEDIT");
    app.drive_headless_task(task).unwrap();
    let _ = app.feed_active_cmd("CO");
    let active = app.tabs[app.active_tab].active_cmd.as_ref().expect("HATCHEDIT");
    assert!(active.needs_entity_pick(), "{}", active.prompt());
}

/// The last object is not always a hatch.
#[test]
fn hatchedit_refuses_a_last_object_that_is_no_hatch() {
    let (mut app, _) = hatch_after("LINE 20,0 30,0 \"\"");
    let _ = app.run_command_line("HATCHEDIT L");
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    assert!(app.command_line.last_error.is_some());
}

/// Prompts for one object that do not care where it is picked take Last.
#[test]
fn last_answers_the_prompts_for_one_object() {
    let ran = |lines: &[&str]| {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for line in lines {
            let task = app.run_command_line(line);
            app.drive_headless_task(task).unwrap();
        }
        app
    };
    for (lines, objects) in [
        (["LINE 0,0 10,0 \"\"", "DIVIDE L 5"], 5),
        (["LINE 0,0 10,0 \"\"", "OFFSET 1 L 5,5 \"\""], 2),
    ] {
        let app = ran(&lines);
        let count = app.tabs[app.active_tab].scene.session.document.entities().count();
        assert_eq!(count, objects, "{lines:?}: {}", app.command_line.history_plain_text());
    }
    // Walls of 2 all round leave a box of 1000 with 1000 - 6 * 6 * 6.
    for lines in [
        ["BOX 0,0 10,10 10", "SHELL L \"\" 2"],
        ["BOX 0,0 10,10 10", "SOLIDEDIT B S L \"\" 2 X X"],
    ] {
        let mut app = ran(&lines);
        let i = app.active_tab;
        let handle = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .map(|entity| entity.common().handle)
            .next()
            .expect("the solid");
        app.tabs[i].scene.restore_solid_models(&[handle]);
        let volume = ocs_solid::model::volume(&app.tabs[i].scene.models.solid_models[&handle]).expect("a volume");
        assert!((volume - 784.0).abs() < 1.0e-6, "{volume}: {}", app.command_line.history_plain_text());
    }
}
