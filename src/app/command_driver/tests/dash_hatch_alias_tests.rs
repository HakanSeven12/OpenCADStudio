use super::super::*;

/// -MTEXT reads its lines on the command line and saves the text without
/// opening the editor, as one undo step; MTEXT still opens the editor.
#[test]
fn dash_mtext_reads_the_text_on_the_command_line() {
    let texts = |app: &OpenCADStudio| -> Vec<(String, f64)> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::MText(text) => {
                    Some((text.value.clone(), text.rectangle_width))
                },
                _ => None,
            })
            .collect()
    };
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line(r#"-MTEXT 0,0 20,10 "Hello world" "second line" """#);
    assert_eq!(texts(&app), [("Hello world\\Psecond line".to_string(), 20.0)]);
    assert!(app.mtext_editor.is_none());
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    app.undo_active_tab();
    assert!(texts(&app).is_empty(), "one undo step");

    // No text: nothing is drawn.
    let _ = app.run_command_line(r#"-MTEXT 0,0 W 30 """#);
    assert!(texts(&app).is_empty());
    assert!(app.mtext_editor.is_none());

    let _ = app.run_command_line("MTEXT 0,0 20,10");
    assert!(app.mtext_editor.is_some());
}

#[test]
fn dash_hatch_starts_the_hatch_command() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let task = app.dispatch_command("-HATCH");
    app.drive_headless_task(task).unwrap();
    assert!(app.command_line.last_error.is_none(), "{:?}", app.command_line.last_error);
    let command = app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .expect("HATCH is active");
    assert!(
        command.prompt().contains("HATCH"),
        "{}",
        command.prompt()
    );
}

/// Without a closed boundary a script or a headless session gets the
/// message, not a window nobody is there to close.
#[test]
fn a_missed_boundary_opens_no_window_when_nobody_can_close_it() {
    for (headless, script) in [(true, false), (false, true), (false, false)] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.lifecycle.headless = headless;
        app.scripts.script_running = script;
        app.hatch_boundary_missed(String::new());
        let window = Some(crate::app::ModalKind::HatchBoundaryWarning);
        let attended = !headless && !script;
        assert_eq!(app.active_modal == window, attended, "{headless} {script}");
        assert_eq!(
            app.command_line
                .history_plain_text()
                .contains(&crate::tr!("hatch-cmd", "no-valid-boundary")),
            !attended,
        );
    }
}

/// A 100 x 50 room of four lines with a gap of 0.4 in its left wall and
/// one of 1 in its floor, and HATCH after a pick at `pick`.
fn hatch_in_an_open_room(warning_off: bool, pick: [f64; 2]) -> OpenCADStudio {
    let walls = [
        [[0.0, 0.0], [99.0, 0.0]],
        [[100.0, 0.0], [100.0, 50.0]],
        [[100.0, 50.0], [0.0, 50.0]],
        [[0.0, 50.0], [0.0, 0.4]],
    ];
    hatch_in(&walls, warning_off, pick)
}

fn hatch_in(walls: &[[[f64; 2]; 2]], warning_off: bool, pick: [f64; 2]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.lifecycle.headless = false;
    app.prefs.hatch_boundary_warning_off = warning_off;
    let i = app.active_tab;
    for &[a, b] in walls {
        let point = |p: [f64; 2]| document::types::Vector3::new(p[0], p[1], 0.0);
        let line = document::entities::Line::from_points(point(a), point(b));
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(line));
    }
    app.tabs[i].scene.zoom_to_window(
        glam::DVec3::new(-10.0, -10.0, 0.0),
        glam::DVec3::new(110.0, 60.0, 0.0),
    );
    let task = app.dispatch_command("HATCH");
    app.drive_headless_task(task).unwrap();
    feed(
        &mut app,
        StepInput::Point(glam::DVec3::new(pick[0], pick[1], 0.0)),
    );
    app
}

fn feed(app: &mut OpenCADStudio, input: StepInput) {
    let task = app.feed_command(input);
    app.drive_headless_task(task).unwrap();
}

fn marks(app: &OpenCADStudio) -> Vec<([f64; 2], bool)> {
    app.hatch_gap_marks(app.active_tab)
        .into_iter()
        .map(|(at, shown)| ([at.x, at.y], shown))
        .collect()
}

fn view_is_at(app: &OpenCADStudio, [x, y]: [f64; 2]) -> bool {
    let target = app.tabs[app.active_tab]
        .scene
        .view_state
        .camera
        .borrow()
        .target;
    (target.x - x).hypot(target.y - y) < 1e-3
}

const LEFT: [f64; 2] = [0.0, 0.2];
const FLOOR: [f64; 2] = [99.5, 0.0];

fn gaps_marked() -> String {
    crate::tr!(
        "hatch-warning",
        "gaps-marked",
        count = "2",
        size = crate::entities::prompt_values::length(1.0)
    )
}

#[test]
fn the_boundary_warning_marks_the_gaps_and_zooms_to_the_nearest() {
    let mut app = hatch_in_an_open_room(false, [10.0, 10.0]);
    let window = Some(crate::app::ModalKind::HatchBoundaryWarning);
    assert_eq!(app.active_modal, window);
    let state = app.hatch_ui.hatch_boundary_warning.as_ref().unwrap();
    assert_eq!(state.gaps_marked, Some(gaps_marked()));
    assert_eq!(marks(&app), [(LEFT, false), (FLOOR, false)]);

    let zoom = crate::ui::window::hatch_dialogs::HatchDialogMsg::WarningZoom;
    let task = app.update(Message::HatchDialog(zoom));
    app.drive_headless_task(task).unwrap();
    assert_eq!(app.active_modal, None);
    assert!(view_is_at(&app, LEFT));
    assert_eq!(marks(&app), [(LEFT, true), (FLOOR, false)]);
    assert!(
        app.tabs[app.active_tab].active_cmd.is_some(),
        "HATCH goes on"
    );
}

/// With the window turned off, the message says the same, and the option
/// goes from gap to gap and round to the first.
#[test]
fn the_prompt_zooms_from_gap_to_gap_with_the_warning_off() {
    let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
    assert_eq!(app.active_modal, None);
    assert!(app
        .command_line
        .history_plain_text()
        .contains(&gaps_marked()));
    let offered = |app: &OpenCADStudio| {
        app.command_line
            .step_options()
            .iter()
            .any(|o| o.keyword == "Z")
    };
    assert!(offered(&app));
    for at in [LEFT, FLOOR, LEFT] {
        feed(&mut app, StepInput::Text("Z".into()));
        assert!(view_is_at(&app, at), "{at:?}");
    }
}

/// The marks belong to the last pick: they go with the next one, with a
/// new gap tolerance, and with the command.
#[test]
fn the_gap_marks_go_when_they_no_longer_apply() {
    let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
    feed(
        &mut app,
        StepInput::Point(glam::DVec3::new(-500.0, 10.0, 0.0)),
    );
    assert_eq!(marks(&app), []);

    let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
    let i = app.active_tab;
    let panel = app.tabs[i]
        .active_cmd
        .as_mut()
        .unwrap()
        .hatch_panel_mut()
        .unwrap();
    let mut settings = panel.hatch_settings().unwrap();
    panel.set_hatch_settings(settings.clone());
    assert_eq!(panel.hatch_gaps().len(), 2, "no change");
    settings.gap_tolerance = 0.5;
    panel.set_hatch_settings(settings);
    assert_eq!(marks(&app), []);
    feed(
        &mut app,
        StepInput::Point(glam::DVec3::new(10.0, 10.0, 0.0)),
    );
    assert_eq!(
        marks(&app),
        [(FLOOR, false)],
        "the tolerance closes the other"
    );

    feed(&mut app, StepInput::Escape);
    assert_eq!(marks(&app), []);
}

/// Objects selected instead of a point.
#[test]
fn a_selection_that_closes_no_area_marks_its_gaps() {
    let mut app = hatch_in_an_open_room(true, [-500.0, 10.0]);
    assert_eq!(marks(&app), []);
    let i = app.active_tab;
    let handles = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .map(|e| e.common().handle)
        .collect();
    feed(&mut app, StepInput::Text("S".into()));
    feed(&mut app, StepInput::SelectionComplete(handles));
    assert_eq!(marks(&app), [(LEFT, false), (FLOOR, false)]);
}

/// The start and the end of each line, in the order they were drawn.
fn walls(app: &OpenCADStudio) -> Vec<[[f64; 2]; 2]> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Line(line) => {
                Some([[line.start.x, line.start.y], [line.end.x, line.end.y]])
            }
            _ => None,
        })
        .collect()
}

fn hatches(app: &OpenCADStudio) -> usize {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document
        .entities()
        .filter(|entity| matches!(entity, document::EntityType::Hatch(_)))
        .count()
}

fn offers_close(app: &OpenCADStudio) -> bool {
    let options = app.command_line.step_options();
    options.iter().any(|option| option.keyword == "CL")
}

fn key(app: &mut OpenCADStudio, text: &str) {
    feed(app, StepInput::Text(text.into()));
}

const CLOSED: [[[f64; 2]; 2]; 4] = [
    [[0.0, 0.0], [100.0, 0.0]],
    [[100.0, 0.0], [100.0, 50.0]],
    [[100.0, 50.0], [0.0, 50.0]],
    [[0.0, 50.0], [0.0, 0.0]],
];

/// Each repair goes on to the next gap, and the last one fills the area
/// that was picked. UNDO after the command takes it all back at once.
#[test]
fn close_gap_repairs_each_gap_and_then_fills_the_area() {
    let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
    let open = walls(&app);
    assert!(!offers_close(&app), "no gap is on screen yet");
    key(&mut app, "CL");
    assert_eq!(walls(&app), open);

    key(&mut app, "Z");
    assert!(offers_close(&app));
    key(&mut app, "CL");
    assert_eq!(marks(&app), [(FLOOR, true)]);
    assert!(view_is_at(&app, FLOOR));
    assert_eq!(walls(&app)[3], CLOSED[3]);
    assert_eq!(walls(&app)[0], open[0]);

    key(&mut app, "CL");
    assert_eq!(walls(&app), CLOSED);
    assert_eq!(marks(&app), []);
    assert!(!offers_close(&app));
    assert!(view_is_at(&app, [50.0, 25.0]), "the area is shown");
    let previews = &app.tabs[app.active_tab].scene.previews;
    assert!(!previews.preview_hatches.is_empty(), "and filled");

    feed(&mut app, StepInput::Enter);
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    assert_eq!(hatches(&app), 1);
    app.undo_active_tab();
    assert_eq!(hatches(&app), 0);
    assert_eq!(walls(&app), open);
}

/// With a gap skipped, a repair goes on to the gap after it, and then
/// round to the one that was skipped.
#[test]
fn close_gap_comes_back_to_a_gap_that_was_skipped() {
    let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
    key(&mut app, "Z");
    key(&mut app, "Z");
    key(&mut app, "CL");
    assert_eq!(marks(&app), [(LEFT, true)]);
    assert!(view_is_at(&app, LEFT));
}

/// Three gaps, the middle one closed first: the next is the third, and
/// Undo goes back to the one that it opens again.
#[test]
fn close_gap_goes_on_from_the_gap_it_closed() {
    let walls = [
        [[0.0, 0.0], [99.0, 0.0]],
        [[100.0, 0.0], [100.0, 49.0]],
        [[100.0, 50.0], [0.0, 50.0]],
        [[0.0, 50.0], [0.0, 0.4]],
    ];
    const RIGHT: [f64; 2] = [100.0, 49.5];
    let mut app = hatch_in(&walls, true, [10.0, 10.0]);
    key(&mut app, "Z");
    key(&mut app, "Z");
    key(&mut app, "CL");
    assert_eq!(marks(&app), [(LEFT, false), (RIGHT, true)]);
    key(&mut app, "Z");
    assert_eq!(marks(&app), [(LEFT, true), (RIGHT, false)]);
    key(&mut app, "U");
    assert_eq!(marks(&app), [(LEFT, false), (FLOOR, true), (RIGHT, false)]);
}

/// Undo during the command takes back the area, then one repair at a time,
/// and HATCH goes on; an area picked after a repair goes first.
#[test]
fn undo_in_hatch_opens_the_closed_gaps_again() {
    for typed in [true, false] {
        let undo = |app: &mut OpenCADStudio| {
            if typed {
                key(app, "U");
            } else {
                let message = Message::History(crate::ui::messages::HistoryMsg::Undo);
                let task = app.update(message);
                app.drive_headless_task(task).unwrap();
            }
            assert!(app.tabs[app.active_tab].active_cmd.is_some());
        };
        let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
        let open = walls(&app);
        key(&mut app, "Z");
        key(&mut app, "CL");
        key(&mut app, "CL");
        undo(&mut app);
        assert_eq!(walls(&app), CLOSED, "the area only");
        undo(&mut app);
        assert_eq!(marks(&app), [(FLOOR, true)]);
        assert!(view_is_at(&app, FLOOR));
        undo(&mut app);
        assert_eq!(walls(&app), open);
        assert_eq!(marks(&app), [(LEFT, true), (FLOOR, false)]);
        // And the repair can be made again.
        key(&mut app, "CL");
        key(&mut app, "CL");
        assert_eq!(walls(&app), CLOSED);
        feed(&mut app, StepInput::Enter);
        assert_eq!(hatches(&app), 1);
    }
}

/// What Escape leaves is one step for UNDO.
#[test]
fn a_closed_gap_stays_when_hatch_is_cancelled() {
    let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
    let open = walls(&app);
    key(&mut app, "Z");
    key(&mut app, "CL");
    feed(&mut app, StepInput::Escape);
    assert_eq!(walls(&app)[3], CLOSED[3]);
    app.undo_active_tab();
    assert_eq!(walls(&app), open);
}

#[test]
fn close_gap_refuses_a_locked_layer_and_goes_on() {
    let mut app = hatch_in_an_open_room(true, [10.0, 10.0]);
    let open = walls(&app);
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    document.layers.get_mut("0").unwrap().lock();
    key(&mut app, "Z");
    key(&mut app, "CL");
    assert_eq!(walls(&app), open);
    assert!(app
        .command_line
        .history_plain_text()
        .contains("locked layer"));
    assert_eq!(marks(&app), [(LEFT, true), (FLOOR, false)]);
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(offers_close(&app));
}

/// HATCH after a pick at (5, 5) in a 10 x 10 room whose right side is
/// `side`, which its floor and ceiling stop 0.5 and 0 short of.
fn hatch_beside(side: document::EntityType) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.lifecycle.headless = false;
    app.prefs.hatch_boundary_warning_off = true;
    let i = app.active_tab;
    let point = |x: f64, y: f64| document::types::Vector3::new(x, y, 0.0);
    for (a, b) in [
        (point(0.0, 0.0), point(9.5, 0.0)),
        (point(0.0, 10.0), point(10.0, 10.0)),
        (point(0.0, 0.0), point(0.0, 10.0)),
    ] {
        let line = document::entities::Line::from_points(a, b);
        app.tabs[i]
            .scene
            .add_entity(document::EntityType::Line(line));
    }
    app.tabs[i].scene.add_entity(side);
    app.tabs[i].scene.zoom_to_window(
        glam::DVec3::new(-5.0, -5.0, 0.0),
        glam::DVec3::new(20.0, 15.0, 0.0),
    );
    let task = app.dispatch_command("HATCH");
    app.drive_headless_task(task).unwrap();
    feed(&mut app, StepInput::Point(glam::DVec3::new(5.0, 5.0, 0.0)));
    app
}

/// The floor runs on to an arc that goes past it, and stops on the arc.
#[test]
fn close_gap_extends_a_line_to_an_arc() {
    // Through (10, 10) and (10, 0), and on past both.
    let arc = document::entities::Arc::from_center_radius_angles(
        document::types::Vector3::new(5.0, 5.0, 0.0),
        50f64.sqrt(),
        -1.0,
        1.0,
    );
    let mut app = hatch_beside(document::EntityType::Arc(arc));
    assert_eq!(marks(&app).len(), 1, "{:?}", marks(&app));
    key(&mut app, "Z");
    key(&mut app, "CL");
    let [_, [x, y]] = walls(&app)[0];
    assert!((x - 10.0).abs() < 1e-9 && y == 0.0, "{x}, {y}");
    assert_eq!(marks(&app), []);
    feed(&mut app, StepInput::Enter);
    assert_eq!(hatches(&app), 1);
}

#[test]
fn close_gap_refuses_what_it_cannot_move_and_goes_on() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.lifecycle.headless = false;
    app.prefs.hatch_boundary_warning_off = true;
    // Geometry Cleanup, whose repairs these are, does not read a 3D
    // polyline.
    let corners = [
        [1.0, 0.0],
        [10.0, 0.0],
        [10.0, 10.0],
        [0.0, 10.0],
        [0.0, 1.0],
    ];
    let outline = document::entities::Polyline3D::from_points(
        corners
            .map(|[x, y]| document::types::Vector3::new(x, y, 0.0))
            .to_vec(),
    );
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_entity(document::EntityType::Polyline3D(Box::new(outline)));
    app.tabs[i].scene.zoom_to_window(
        glam::DVec3::new(-5.0, -5.0, 0.0),
        glam::DVec3::new(20.0, 15.0, 0.0),
    );
    let task = app.dispatch_command("HATCH");
    app.drive_headless_task(task).unwrap();
    feed(&mut app, StepInput::Point(glam::DVec3::new(5.0, 5.0, 0.0)));
    assert_eq!(marks(&app).len(), 1);
    let before = app.tabs[i].history.undo_stack.len();
    key(&mut app, "Z");
    key(&mut app, "CL");
    let refusal = crate::tr!("hatch-warning", "gap-not-closed");
    assert!(app.command_line.history_plain_text().contains(&refusal));
    assert_eq!(app.tabs[i].history.undo_stack.len(), before);
    assert!(app.tabs[i].active_cmd.is_some() && offers_close(&app));
}

/// The gaps of a selection are closed in the same way.
#[test]
fn close_gap_repairs_a_selection() {
    let mut app = hatch_in_an_open_room(true, [-500.0, 10.0]);
    let handles = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .map(|e| e.common().handle)
        .collect();
    key(&mut app, "S");
    feed(&mut app, StepInput::SelectionComplete(handles));
    key(&mut app, "Z");
    key(&mut app, "CL");
    assert_eq!(marks(&app), [(FLOOR, true)]);
    key(&mut app, "U");
    assert_eq!(marks(&app), [(LEFT, true), (FLOOR, false)]);
    key(&mut app, "CL");
    key(&mut app, "CL");
    assert_eq!(walls(&app), CLOSED);
    assert!(view_is_at(&app, [50.0, 25.0]));
    feed(&mut app, StepInput::Enter);
    assert_eq!(hatches(&app), 1);
}
