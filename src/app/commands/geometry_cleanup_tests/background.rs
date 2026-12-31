//! Scans of large drawings, made off the UI thread.

use super::*;

/// Make every scan of `app` run as a background job.
fn in_background(app: &mut OpenCADStudio) {
    app.palettes.geometry_cleanup.background_always = true;
}

/// The message that the running scan job sends when it ends, worked out
/// here at once.
fn job_result(app: &OpenCADStudio) -> GeometryCleanupMsg {
    let job = app.palettes.geometry_cleanup.job.as_ref().expect("a scan job");
    let found = crate::app::commands::geometry_cleanup::scan_of(&job.input, &job.stop);
    GeometryCleanupMsg::Scanned(job.id, std::sync::Arc::new(found))
}

/// The ends of `objects`, the undo steps and the modified flag of the
/// drawing: what a scan must leave as it is.
fn drawing_state(app: &OpenCADStudio, objects: &[Handle]) -> (Vec<[[f64; 2]; 2]>, usize, bool) {
    let tab = &app.tabs[app.active_tab];
    (
        objects.iter().map(|&h| ends(app, h)).collect(),
        tab.history.undo_stack.len(),
        tab.dirty,
    )
}

#[test]
fn a_background_scan_lists_its_errors_when_it_ends() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    in_background(&mut app);
    open_and_scan(&mut app, &objects);
    assert!(app.palettes.geometry_cleanup.job.is_some());
    assert!(app.palettes.geometry_cleanup.scan.is_none(), "nothing is listed yet");
    let n = scans_in(&mut app, |app| {
        let done = job_result(app);
        cleanup_msg(app, done);
    });
    assert_eq!(n, 1, "the job's own scan");
    assert!(app.palettes.geometry_cleanup.job.is_none());
    assert_eq!(findings(&app).len(), 3);
}

#[test]
fn a_background_scan_does_not_list_the_old_errors_while_it_runs() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    assert!(!app.geometry_cleanup_markers(i).is_empty(), "in view");
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    assert!(app.palettes.geometry_cleanup.job.is_some());
    assert!(
        app.geometry_cleanup_markers(i).is_empty(),
        "no markers of the old list"
    );
}

#[test]
fn closing_the_palette_stops_the_scan_and_leaves_the_drawing_as_it_is() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let before = drawing_state(&app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    let job = app.palettes.geometry_cleanup.job.as_ref().unwrap();
    let (input, stop) = (
        std::sync::Arc::clone(&job.input),
        std::sync::Arc::clone(&job.stop),
    );
    let late = job_result(&app);
    let _ = app.dispatch_command("GEOMETRYCLEANUPCLOSE");
    assert!(
        stop.load(std::sync::atomic::Ordering::Relaxed),
        "the scan is told to stop"
    );
    assert!(
        crate::app::commands::geometry_cleanup::scan_of(&input, &stop).is_none(),
        "a stopped scan ends with nothing"
    );
    assert!(app.palettes.geometry_cleanup.job.is_none());
    assert!(app.palettes.geometry_cleanup.scan.is_none(), "the list is cleared");
    // The result of the stopped scan arrives after all.
    cleanup_msg(&mut app, late);
    assert!(
        app.palettes.geometry_cleanup.scan.is_none(),
        "a stopped scan lists nothing"
    );
    assert_eq!(drawing_state(&app, &objects), before);
}

#[test]
fn cancel_stops_the_scan_and_clears_the_list() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let before = drawing_state(&app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    let late = job_result(&app);
    cleanup_msg(&mut app, GeometryCleanupMsg::CancelScan);
    assert!(app.palettes.geometry_cleanup.job.is_none());
    assert!(app.palettes.geometry_cleanup.scan.is_none());
    assert!(app.palettes.geometry_cleanup.show, "the palette stays open");
    cleanup_msg(&mut app, late);
    assert!(app.palettes.geometry_cleanup.scan.is_none());
    assert_eq!(drawing_state(&app, &objects), before);
}

fn escape(app: &mut OpenCADStudio) {
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
}

fn is_selected(app: &OpenCADStudio, handle: Handle) -> bool {
    app.tabs[app.active_tab]
        .scene
        .session
        .selection_set
        .selected
        .contains(&handle)
}

#[test]
fn escape_stops_the_scan_as_cancel_does_and_keeps_the_selection() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let before = drawing_state(&app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    let late = job_result(&app);
    app.tabs[i].scene.select_entity(objects[0], true);
    escape(&mut app);
    assert!(app.palettes.geometry_cleanup.job.is_none(), "the scan is stopped");
    assert!(app.palettes.geometry_cleanup.scan.is_none(), "the list is cleared");
    assert!(app.palettes.geometry_cleanup.show, "the palette stays open");
    assert!(
        is_selected(&app, objects[0]),
        "this Escape only stops the scan"
    );
    cleanup_msg(&mut app, late);
    assert!(app.palettes.geometry_cleanup.scan.is_none());
    assert_eq!(drawing_state(&app, &objects), before);
    escape(&mut app);
    assert!(!is_selected(&app, objects[0]), "the next Escape deselects");
}

#[test]
fn escape_ends_a_running_command_first_and_the_scan_goes_on() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    let _ = app.run_command_line("LINE");
    assert!(app.tabs[i].active_cmd.is_some());
    escape(&mut app);
    assert!(app.tabs[i].active_cmd.is_none(), "the command ends");
    assert!(app.palettes.geometry_cleanup.job.is_some(), "the scan goes on");
}

#[test]
fn escape_clears_typed_text_first_and_the_scan_goes_on() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    app.command_line.input = "LIN".into();
    escape(&mut app);
    assert!(app.command_line.input.is_empty());
    assert!(app.palettes.geometry_cleanup.job.is_some(), "the scan goes on");
}

#[test]
fn escape_in_another_drawing_deselects_there_and_the_scan_goes_on() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    app.push_test_document();
    app.active_tab = app.tabs.len() - 1;
    let other = line(&mut app, [0.0, 0.0], [10.0, 0.0]);
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(other, true);
    escape(&mut app);
    assert!(
        !is_selected(&app, other),
        "Escape deselects in this drawing"
    );
    assert!(
        app.palettes.geometry_cleanup.job.is_some(),
        "the scan of the other drawing, not shown here, goes on"
    );
}

/// Close the palette with the X of its title bar.
fn close_by_x(app: &mut OpenCADStudio) {
    let _ = app.update(Message::Dock(crate::ui::dock::DockMsg::Close(
        PanelId::GeometryCleanup,
    )));
}

#[test]
fn the_x_of_the_palette_stops_the_scan_and_clears_the_list() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    let job = app.palettes.geometry_cleanup.job.as_ref().unwrap();
    let stop = std::sync::Arc::clone(&job.stop);
    let late = job_result(&app);
    close_by_x(&mut app);
    assert!(!app.palettes.geometry_cleanup.show, "the palette is closed");
    assert!(
        stop.load(std::sync::atomic::Ordering::Relaxed),
        "the scan is told to stop"
    );
    assert!(app.palettes.geometry_cleanup.job.is_none());
    cleanup_msg(&mut app, late);
    assert!(
        app.palettes.geometry_cleanup.scan.is_none(),
        "a stopped scan lists nothing"
    );
}

#[test]
fn the_x_of_the_palette_ends_review_mode() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let index = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    assert!(app.tabs[i].scene.highlights.count_display.is_some());
    close_by_x(&mut app);
    assert!(
        app.tabs[i].scene.highlights.count_display.is_none(),
        "the drawing is not faded any more"
    );
    assert!(!app.palettes.geometry_cleanup.review);
}

#[test]
fn escape_after_the_palette_is_closed_by_its_x_deselects() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    let _ = app.update(Message::Dock(crate::ui::dock::DockMsg::Close(
        PanelId::GeometryCleanup,
    )));
    assert!(!app.palettes.geometry_cleanup.show, "the palette is closed");
    app.tabs[i].scene.select_entity(objects[0], true);
    escape(&mut app);
    assert!(
        !is_selected(&app, objects[0]),
        "a scan the palette does not show does not take Escape"
    );
}

#[test]
fn escape_drops_a_selection_window_first() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    app.tabs[i].scene.selection.borrow_mut().gesture.box_anchor =
        Some(iced::Point::new(10.0, 10.0));
    escape(&mut app);
    assert!(
        app.tabs[i]
            .scene
            .selection
            .borrow()
            .gesture
            .box_anchor
            .is_none(),
        "the window is dropped"
    );
    assert!(app.palettes.geometry_cleanup.job.is_some(), "the scan goes on");
    escape(&mut app);
    assert!(
        app.palettes.geometry_cleanup.job.is_none(),
        "the next Escape stops it"
    );
}

#[test]
fn escape_with_no_scan_running_deselects_and_keeps_the_list() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    assert!(app.palettes.geometry_cleanup.job.is_none());
    let listed = findings(&app).len();
    app.tabs[i].scene.select_entity(objects[0], true);
    escape(&mut app);
    assert!(!is_selected(&app, objects[0]));
    assert_eq!(findings(&app).len(), listed, "the list stays");
}

#[test]
fn a_newer_scan_replaces_one_that_runs() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    in_background(&mut app);
    open_and_scan(&mut app, &objects);
    let first = job_result(&app);
    let first_stop = std::sync::Arc::clone(&app.palettes.geometry_cleanup.job.as_ref().unwrap().stop);
    // Only the wall and the overshooting line this time.
    scan(&mut app, &objects[..2]);
    assert!(first_stop.load(std::sync::atomic::Ordering::Relaxed));
    let second = job_result(&app);
    cleanup_msg(&mut app, first);
    assert!(
        app.palettes.geometry_cleanup.scan.is_none(),
        "the replaced scan lists nothing"
    );
    cleanup_msg(&mut app, second);
    let kinds: Vec<ErrorType> = findings(&app).iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [ErrorType::Overshoot]);
}

#[test]
fn a_scan_of_objects_that_changed_while_it_ran_is_made_again() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    in_background(&mut app);
    open_and_scan(&mut app, &objects);
    let done = job_result(&app);
    // The overshooting line moves off the wall while the scan runs.
    shift(&mut app, objects[1], -50.0);
    cleanup_msg(&mut app, done);
    assert!(app.palettes.geometry_cleanup.job.is_some(), "a new scan runs");
    let again = job_result(&app);
    cleanup_msg(&mut app, again);
    assert!(app.palettes.geometry_cleanup.job.is_none());
    assert!(findings(&app)
        .iter()
        .all(|f| f.kind != ErrorType::Overshoot));
}

#[test]
fn a_repair_or_a_keep_while_a_scan_runs_does_nothing() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let over = index_of(&app, ErrorType::Overshoot);
    let before = drawing_state(&app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    cleanup_msg(&mut app, GeometryCleanupMsg::Fix(over, Fix::Trim));
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(over));
    assert_eq!(drawing_state(&app, &objects), before);
    let id = &app.tabs[i].scene.session.document.header.fingerprint_guid;
    assert!(
        !app.palettes.geometry_cleanup.kept.contains_key(id),
        "nothing is kept"
    );
}

#[test]
fn the_next_error_is_picked_when_the_scan_after_a_repair_ends() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let rows = crate::ui::window::geometry_cleanup::rows(
        &app.palettes.geometry_cleanup,
        app.palettes.geometry_cleanup.scan.as_ref().unwrap(),
    );
    let (index, next) = (rows[0], findings(&app)[rows[1]]);
    let fix = findings(&app)[index].fixes()[0];
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Fix(index, fix));
    assert!(app.palettes.geometry_cleanup.job.is_some());
    assert!(
        !selected(&app).contains(&next.handle),
        "nothing is picked from the old list"
    );
    let done = job_result(&app);
    cleanup_msg(&mut app, done);
    let picked = picked(&app).expect("an error is picked");
    assert!(picked.same_error(&next));
    assert!(selected(&app).contains(&next.handle));
}

#[test]
fn a_failed_background_scan_clears_the_list() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    in_background(&mut app);
    open_and_scan(&mut app, &objects);
    let _ = app.update(Message::Background(BackgroundMsg::BackgroundTaskFailed {
        context: crate::app::commands::GEOMETRY_CLEANUP_SCAN_TASK.to_string(),
        detail: "worker panicked".to_string(),
    }));
    assert!(app.palettes.geometry_cleanup.job.is_none());
    assert!(app.palettes.geometry_cleanup.scan.is_none());
}

#[test]
fn a_scan_of_a_few_objects_is_made_at_once() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    assert!(app.palettes.geometry_cleanup.job.is_none());
    assert_eq!(findings(&app).len(), 3);
}

#[test]
fn a_running_scan_starts_once_and_is_not_made_again_by_each_message() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    in_background(&mut app);
    // The list is out of date while the scan runs.
    shift(&mut app, objects[1], -50.0);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    let job = app.palettes.geometry_cleanup.job.as_ref().expect("a scan job");
    assert!(job.started, "its thread starts after the message");
    let id = job.id;
    for _ in 0..3 {
        let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(300.0, 200.0))));
    }
    assert_eq!(
        app.palettes.geometry_cleanup.job.as_ref().map(|job| job.id),
        Some(id)
    );
}

#[test]
fn a_background_scan_with_no_saved_settings_proposes_the_tolerances_itself() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    in_background(&mut app);
    open_and_scan(&mut app, &objects);
    let job = app.palettes.geometry_cleanup.job.as_ref().expect("a scan job");
    match &job.input.tolerances {
        crate::ui::window::geometry_cleanup::ScanTolerances::Proposed(drawing) => {
            assert_eq!(
                drawing.len(),
                objects.len(),
                "the objects of the whole drawing"
            );
        }
        other => panic!("expected tolerances to propose, found {other:?}"),
    }
    let done = job_result(&app);
    cleanup_msg(&mut app, done);
    let gap = app.palettes.geometry_cleanup.scan.as_ref().unwrap().tolerances.gap;
    assert!(gap.is_some_and(|t| (t - 0.5198).abs() < 1e-9), "{gap:?}");
}

#[test]
fn a_scan_that_proposes_its_tolerances_reads_only_the_selected_objects() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    in_background(&mut app);
    open_and_scan(&mut app, &objects[..2]);
    let job = app.palettes.geometry_cleanup.job.as_ref().expect("a scan job");
    let read: Vec<Handle> = job.input.objects.curves().iter().map(|(h, _)| *h).collect();
    assert_eq!(read, objects[..2]);
}

#[test]
fn a_background_scan_reads_the_objects_as_they_were_when_it_started() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    in_background(&mut app);
    open_and_scan(&mut app, &objects);
    let input = std::sync::Arc::clone(&app.palettes.geometry_cleanup.job.as_ref().unwrap().input);
    let document = &mut app.tabs[i].scene.session.document;
    let shared = document.get_entity_arc(objects[0]).unwrap();
    assert!(
        std::sync::Arc::strong_count(&shared) > 2,
        "the scan shares the object and does not copy it"
    );
    drop(shared);
    let before = input.objects.curves();
    match document.get_entity_mut(objects[0]) {
        Some(EntityType::Line(wall)) => wall.start.x = 500.0,
        other => panic!("expected a line, found {other:?}"),
    }
    document.remove_entity(objects[1]);
    assert_eq!(
        format!("{:?}", input.objects.curves()),
        format!("{before:?}")
    );
    assert_eq!(before.len(), objects.len());
}

#[test]
fn a_background_scan_leaves_out_locked_and_frozen_layers_and_paper_space() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    let document = &mut app.tabs[i].scene.session.document;
    for (name, handle) in [("Locked", objects[0]), ("Frozen", objects[1])] {
        let mut layer = document::tables::Layer::new(name);
        if name == "Locked" {
            layer.lock();
        } else {
            layer.freeze();
        }
        document.layers.add(layer).unwrap();
        // The case of a layer name does not matter.
        document.get_entity_mut(handle).unwrap().common_mut().layer = name.to_uppercase();
    }
    let mut on_paper = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(9.0, 0.0, 0.0));
    on_paper.common.handle = Handle::NULL;
    let paper = document
        .add_paper_space_entity(EntityType::Line(on_paper))
        .unwrap();
    in_background(&mut app);
    let asked: Vec<Handle> = objects.iter().copied().chain([paper]).collect();
    open_and_scan(&mut app, &asked);
    let job = app
        .palettes
        .geometry_cleanup
        .job
        .as_ref()
        .expect("a scan job");
    let read: Vec<Handle> = job.input.objects.curves().iter().map(|(h, _)| *h).collect();
    assert_eq!(read, objects[2..]);
}

#[test]
fn the_model_space_list_has_each_type_that_is_read_and_no_other_object() {
    use document::entities::{Ellipse, Point, Polyline2D};
    let (mut app, i) = app();
    let read = [
        EntityType::Line(Line::new()),
        EntityType::Arc(Arc::new()),
        EntityType::LwPolyline(LwPolyline::new()),
        EntityType::Ellipse(Box::new(Ellipse::new())),
        EntityType::Polyline2D(Box::new(Polyline2D::new())),
    ]
    .map(|entity| add(&mut app, entity));
    add(&mut app, EntityType::Point(Point::new()));
    let document = &mut app.tabs[i].scene.session.document;
    document
        .add_paper_space_entity(EntityType::Line(Line::new()))
        .unwrap();
    let listed = crate::modules::manage::geometry_cleanup::model_space_objects(document);
    assert_eq!(listed, read);
}

/// `n` lines, each 10 long, far from each other.
fn many_lines(app: &mut OpenCADStudio, n: usize) -> Vec<Handle> {
    (0..n)
        .map(|k| {
            let y = k as f64 * 50.0;
            line(app, [0.0, y], [10.0, y])
        })
        .collect()
}

#[test]
fn a_scan_of_one_object_that_proposes_from_a_large_drawing_runs_in_the_background() {
    let (mut app, _) = app();
    let objects = many_lines(&mut app, 10_000);
    scan(&mut app, &objects[..1]);
    assert!(app.palettes.geometry_cleanup.job.is_some());
    // With saved settings it reads the one object only.
    app.palettes.geometry_cleanup.settings = Some(CleanupSettings::proposed(0.1));
    scan(&mut app, &objects[..1]);
    assert!(app.palettes.geometry_cleanup.job.is_none());
}

fn settings_dialog(
    app: &OpenCADStudio,
) -> &crate::ui::window::geometry_cleanup_settings::SettingsDialog {
    app.palettes
        .geometry_cleanup
        .dialog
        .as_ref()
        .expect("the dialog")
}

/// The tolerance `value` arrives for the dialog opened last.
fn propose(app: &mut OpenCADStudio, value: f64) {
    let id = app.palettes.geometry_cleanup.proposals;
    settings_msg(app, GeometryCleanupMsg::SettingsProposed(id, value));
}

#[test]
fn the_settings_open_before_the_tolerance_of_a_large_drawing_is_proposed() {
    let (mut app, _) = app();
    many_lines(&mut app, 10_000);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    assert_eq!(settings_dialog(&app).proposed, None);
    assert_eq!(shown_kinds(&app).len(), 3);
    assert!(
        settings_dialog(&app).parsed().is_none(),
        "Scan waits for the tolerance"
    );
    propose(&mut app, 0.1);
    assert_eq!(settings_dialog(&app).proposed, Some(0.1));
    assert_eq!(
        settings_dialog(&app).parsed(),
        Some(CleanupSettings::proposed(0.1))
    );
}

#[test]
fn the_dialog_shows_an_ellipsis_until_the_tolerance_is_proposed() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    in_background(&mut app);
    // Saved settings fill the boxes: only the proposed column waits.
    app.palettes.geometry_cleanup.settings = Some(CleanupSettings::proposed(0.4));
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    let shows = |app: &OpenCADStudio, text: &str| {
        let sizing = crate::ui::modal::ModalSizing::FILL;
        let dialog = settings_dialog(app);
        let view = crate::ui::window::geometry_cleanup_settings::view_window(dialog, false, sizing);
        iced_test::simulator(view).find(text).is_ok()
    };
    assert!(shows(&app, "…"));
    propose(&mut app, 0.5);
    assert!(shows(&app, "0.5"));
    assert!(!shows(&app, "…"));
}

#[test]
fn the_proposed_tolerance_fills_only_the_boxes_that_wait_for_it() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    in_background(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    for m in [
        // Typed in, then cleared: the user's box, also when it is empty.
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "2".into()),
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, String::new()),
        // Nothing to use yet.
        GeometryCleanupMsg::SettingsUseProposed(EndErrorKind::Gap),
        // Removed; the third type is removed and added back.
        GeometryCleanupMsg::SettingsRemove(EndErrorKind::Overshoot),
        GeometryCleanupMsg::SettingsRemove(EndErrorKind::Undershoot),
        GeometryCleanupMsg::SettingsAdd(EndErrorKind::Undershoot),
    ] {
        settings_msg(&mut app, m);
    }
    propose(&mut app, 0.5);
    assert_eq!(
        settings_dialog(&app).rows,
        [
            (EndErrorKind::Gap, String::new()),
            (EndErrorKind::Undershoot, "0.5".to_string())
        ]
    );
}

#[test]
fn saved_settings_show_at_once_and_keep_their_tolerances() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    in_background(&mut app);
    app.palettes.geometry_cleanup.settings = Some(CleanupSettings::proposed(0.4));
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    assert_eq!(
        settings_dialog(&app).parsed(),
        Some(CleanupSettings::proposed(0.4))
    );
    propose(&mut app, 0.5);
    assert_eq!(settings_dialog(&app).proposed, Some(0.5));
    assert_eq!(
        settings_dialog(&app).parsed(),
        Some(CleanupSettings::proposed(0.4))
    );
}

#[test]
fn a_tolerance_proposed_for_a_closed_dialog_is_dropped() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    in_background(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    let old = app.palettes.geometry_cleanup.proposals;
    settings_msg(&mut app, GeometryCleanupMsg::SettingsCancel);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsProposed(old, 7.0));
    assert!(app.palettes.geometry_cleanup.dialog.is_none());
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsProposed(old, 7.0));
    assert_eq!(settings_dialog(&app).proposed, None);
}

#[test]
fn only_the_tab_of_the_running_scan_shows_it() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    in_background(&mut app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    let chrome = crate::ui::dock::Chrome {
        auto_collapse: false,
        floating: false,
        title_hovered: false,
    };
    let tab = app.tabs[i].id;
    let view =
        |tab| crate::ui::window::geometry_cleanup::view(&app.palettes.geometry_cleanup, tab, 280.0, chrome);
    let mut here = iced_test::simulator(view(tab));
    assert!(here.find("Scanning 5 objects…").is_ok());
    assert!(
        here.find("Remaining Errors: 3").is_err(),
        "the old list is not shown"
    );
    let mut other = iced_test::simulator(view(tab + 1000));
    assert!(other.find("Scanning 5 objects…").is_err());
    assert!(
        other.find("Remaining Errors: 3").is_err(),
        "nor the list of another tab"
    );
}
