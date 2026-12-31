use super::super::*;

fn drawing(setup: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in setup {
        let _ = app.run_command_line(line);
    }
    app
}

fn count(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].scene.session.document.entities().count()
}

/// A size no object can have is refused with a message. The rest of the
/// line does not run, so the closing Enter draws no default either.
#[test]
fn a_refused_value_ends_the_line_and_draws_nothing() {
    for line in [
        "CIRCLE 0,0 0",
        "CIRCLE 0,0 -3",
        "CIRCLE 0,0 abc",
        "CIRCLE 0,0 D 0",
        "POLYGON 2 0,0 I 5",
        "POLYGON 2000 0,0 I 5",
        "POLYGON 6 0,0 I 0",
        "POLYGON 6 0,0 I -5",
        "DONUT -1 5 0,0",
        "PLINE 0,0 W -1",
        "OFFSET 0",
        "OFFSET -3",
        "BOX 0,0 C 0",
        "BOX 0,0 L 0",
        "BOX 0,0 5,5 0",
        "SPHERE 0,0 0",
        "SPHERE 0,0 -3",
        "SPHERE 0,0 D 0",
        "CYLINDER 0,0 0",
        "CYLINDER 0,0 -3",
        "CYLINDER 0,0 3 0",
        "CONE 0,0 0",
        "CONE 0,0 -3",
        "TORUS 0,0 0",
        "TORUS 0,0 5 -1",
        "PYRAMID 0,0 0",
        "PYRAMID S 2",
        "DIMLINEAR 0,0 10,0 R abc",
        "DIMLINEAR 0,0 10,0 A abc",
    ] {
        let mut app = drawing(&[]);
        let before = count(&app);
        let errors = app.command_line.error_revision;
        let _ = app.run_command_line(line);
        assert_ne!(app.command_line.error_revision, errors, "{line} says why");
        assert_eq!(count(&app), before, "{line} draws nothing");
        assert!(
            app.tabs[app.active_tab].active_cmd.is_none(),
            "{line} leaves no command open"
        );
    }
}

/// What a line drew before the refused value stays.
#[test]
fn a_refused_arc_angle_keeps_the_segments_before_it() {
    let mut app = drawing(&[]);
    let errors = app.command_line.error_revision;
    let _ = app.run_command_line("PLINE 0,0 10,0 A A 0");
    assert_ne!(app.command_line.error_revision, errors);
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    let drawn: Vec<_> = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::LwPolyline(pline) => Some(pline.vertices.len()),
            _ => None,
        })
        .collect();
    assert_eq!(drawn, [2]);
}

/// A radius or chord that joins nothing ends ARC without an arc.
#[test]
fn arc_refuses_values_that_give_no_arc() {
    for line in [
        "ARC 0,0 E 10,0 R 1",
        "ARC 0,0 E 10,0 R 0",
        "ARC C 0,0 5,0 L 100",
        "ARC C 0,0 5,0 L 0",
    ] {
        let mut app = drawing(&[]);
        let before = count(&app);
        let _ = app.run_command_line(line);
        assert_eq!(count(&app), before, "{line} draws nothing");
        assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{line}");
    }
}

/// Typed step by step, the prompt stays and takes a good value next.
#[test]
fn the_prompt_stays_after_a_refused_value() {
    let mut app = drawing(&[]);
    let before = count(&app);
    let task = app.dispatch_command("CIRCLE");
    app.drive_headless_task(task).unwrap();
    for word in ["0,0", "-3", "abc", "0"] {
        let _ = app.feed_active_cmd(word);
        assert!(app.tabs[app.active_tab].active_cmd.is_some(), "{word}");
        assert_eq!(count(&app), before, "{word}");
    }
    let _ = app.feed_active_cmd("3");
    assert_eq!(count(&app), before + 1);
}

/// The same for commands that work on an object.
#[test]
fn divide_and_measure_refuse_impossible_answers() {
    for (command, value) in [("DIVIDE", "1"), ("DIVIDE", "0"), ("MEASURE", "0"), ("MEASURE", "-2")] {
        let mut app = drawing(&["LINE 0,0 10,0"]);
        let line = app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .next()
            .unwrap()
            .common()
            .handle;
        let line = &format!("{command} 0x{:X} {value}", line.value());
        let before = count(&app);
        let errors = app.command_line.error_revision;
        let _ = app.run_command_line(line);
        assert_ne!(app.command_line.error_revision, errors, "{line} says why");
        assert_eq!(count(&app), before, "{line} adds nothing");
    }
}

/// SCALE by nothing or less leaves the object as it was.
#[test]
fn scale_refuses_impossible_factors() {
    for value in ["0", "-3", "R 0", "R -3", "R 2 0"] {
        let mut app = drawing(&["CIRCLE 0,0 2"]);
        let circle = |app: &OpenCADStudio| {
            app.tabs[app.active_tab]
                .scene
                .session
                .document
                .entities()
                .find_map(|e| match e {
                    document::EntityType::Circle(c) => Some((c.common.handle, c.radius)),
                    _ => None,
                })
                .unwrap()
        };
        let (handle, _) = circle(&app);
        let errors = app.command_line.error_revision;
        let line = format!("SCALE 0x{:X} \"\" 0,0 {value}", handle.value());
        let _ = app.run_command_line(&line);
        assert_ne!(app.command_line.error_revision, errors, "{line} says why");
        assert_eq!(circle(&app).1, 2.0, "{line}");
    }
}

/// A point more than the command asks for does not undo the rest.
#[test]
fn a_surplus_point_stops_nothing() {
    let mut app = drawing(&[]);
    let before = count(&app);
    let _ = app.run_command_line("CIRCLE 0,0 D 4 9,9");
    assert_eq!(count(&app), before + 1);
}

/// Good values still work on one line.
#[test]
fn possible_values_still_draw() {
    for line in [
        "CIRCLE 0,0 3",
        "CIRCLE 0,0 D 4",
        "POLYGON 6 0,0 I 5",
        "DONUT 0 5 0,0",
        "PLINE 0,0 W 1 2 10,0",
        "RECTANG 0,0 10,5",
    ] {
        let mut app = drawing(&[]);
        let before = count(&app);
        let _ = app.run_command_line(line);
        assert_eq!(count(&app), before + 1, "{line}: {}", app.command_line.history_plain_text());
    }
}
